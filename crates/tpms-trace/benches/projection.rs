// SPDX-License-Identifier: Apache-2.0

//! P1-27 criterion benchmarks for field evaluation and Newton projection.
//!
//! Run with:
//!
//! ```text
//! cargo bench --locked -p tpms-trace --bench projection
//! ```
//!
//! The projection cases use deterministic perturbed starts around an exact
//! point of each preset's level set. Starts that do not converge under
//! [`ProjectOpts::default`] are filtered out once at setup so the timed loop
//! only measures successful Newton projections.

use std::error::Error;
use std::f64::consts::PI;
use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use tpms_field::{Arena, Field, Preset};
use tpms_trace::{ProjectOpts, SurfaceSpec, project};

const SEED: u64 = 0x5eed_0027;
const STARTS: usize = 64;
const FIELD_POINTS: usize = 64;
const LEVEL: f64 = 0.5;
const TOL: f64 = 1e-10;

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        let high = u32::try_from(bits >> 21).unwrap_or(0);
        let low = u32::try_from(bits & 0x001f_ffff).unwrap_or(0);
        (f64::from(high) * 2_097_152.0 + f64::from(low)) / 9_007_199_254_740_992.0
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
}

fn count_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn preset_field(preset: Preset) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

/// Exact level-0.5 points `(t, t, t)` for the gyroid and Schwarz P presets.
fn anchor(preset: Preset) -> Result<[f64; 3], Box<dyn Error>> {
    let t = match preset {
        Preset::Gyroid => (1.0_f64 / 3.0).asin() / 2.0,
        Preset::SchwarzP => (1.0_f64 / 6.0).acos(),
        other => return Err(format!("no anchor for {other}").into()),
    };
    Ok([t, t, t])
}

fn converged_starts(
    field: &Field,
    preset: Preset,
    target: usize,
) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    let spec = SurfaceSpec {
        field,
        level: LEVEL,
        tol: TOL,
    };
    let opts = ProjectOpts::default();
    let center = anchor(preset)?;
    let mut rng = SplitMix64::new(SEED);
    let mut starts = Vec::with_capacity(target);
    for _ in 0..target.saturating_mul(64) {
        if starts.len() >= target {
            break;
        }
        let mut candidate = [0.0; 3];
        for axis in 0..3 {
            candidate[axis] = center[axis] + rng.range(-0.35, 0.35);
        }
        if project(&spec, candidate, &opts).is_ok() {
            starts.push(candidate);
        }
    }
    if starts.is_empty() {
        return Err(format!("no converging starts found for {preset}").into());
    }
    Ok(starts)
}

fn bench_projection(c: &mut Criterion) {
    let mut rng = SplitMix64::new(SEED ^ 0x00ff);
    let mut points = Vec::with_capacity(FIELD_POINTS);
    for _ in 0..FIELD_POINTS {
        points.push([rng.range(-PI, PI), rng.range(-PI, PI), rng.range(-PI, PI)]);
    }

    let field = match preset_field(Preset::Gyroid) {
        Ok(field) => Some(field),
        Err(error) => {
            eprintln!("skipping projection_field benchmarks: {error}");
            None
        }
    };
    if let Some(field) = field.as_ref() {
        let mut group = c.benchmark_group("projection_field");
        group.throughput(Throughput::Elements(count_u64(points.len())));
        group.bench_function("eval_gyroid_64pts", |b| {
            b.iter(|| {
                let mut sum = 0.0;
                for &point in &points {
                    if let Ok(value) = field.eval(black_box(point)) {
                        sum += value;
                    }
                }
                black_box(sum)
            });
        });
        group.bench_function("grad_gyroid_64pts", |b| {
            b.iter(|| {
                let mut sum = 0.0;
                for &point in &points {
                    if let Ok(gradient) = field.grad(black_box(point)) {
                        sum += gradient[0] + gradient[1] + gradient[2];
                    }
                }
                black_box(sum)
            });
        });
        group.finish();
    }

    for preset in [Preset::Gyroid, Preset::SchwarzP] {
        let label = match preset {
            Preset::Gyroid => "gyroid",
            Preset::SchwarzP => "schwarz_p",
            _ => "other",
        };
        let field = match preset_field(preset) {
            Ok(field) => field,
            Err(error) => {
                eprintln!("skipping projection benchmark for {label}: {error}");
                continue;
            }
        };
        let starts = match converged_starts(&field, preset, STARTS) {
            Ok(starts) => starts,
            Err(error) => {
                eprintln!("skipping projection benchmark for {label}: {error}");
                continue;
            }
        };
        let spec = SurfaceSpec {
            field: &field,
            level: LEVEL,
            tol: TOL,
        };
        let opts = ProjectOpts::default();
        let mut group = c.benchmark_group("projection");
        group.throughput(Throughput::Elements(count_u64(starts.len())));
        group.bench_function(format!("project_{label}_level0.5_tol1e-10"), |b| {
            b.iter(|| {
                let mut converged = 0_usize;
                for &start in &starts {
                    if let Ok(projected) = project(&spec, black_box(start), &opts) {
                        converged += 1;
                        black_box(projected.residual);
                    }
                }
                black_box(converged)
            });
        });
        group.finish();
    }
}

criterion_group!(benches, bench_projection);
criterion_main!(benches);
