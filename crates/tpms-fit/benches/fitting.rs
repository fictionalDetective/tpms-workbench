// SPDX-License-Identifier: Apache-2.0

//! P1-27 criterion benchmarks for B-spline curve fitting, fixed-boundary patch
//! fitting and dense-grid refinement.
//!
//! Run with:
//!
//! ```text
//! cargo bench --locked -p tpms-fit --bench fitting
//! ```
//!
//! Two workloads are measured: fitting the first closed gyroid cross-section
//! loop from `trace_section`, and fitting the smooth product-bump patch
//! `z = 0.5 + 0.05 sin(pi x) sin(pi y)` used by the P1-15 estimator tests. All
//! setup runs once before the timed closures.

use std::error::Error;
use std::f64::consts::PI;
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tpms_field::{Arena, Axis, Field, Preset};
use tpms_fit::{
    BSplineCurve, FitOpts, Parameterization, PatchEdges, estimate_patch_error, fit_curve,
    fit_patch, fit_patch_refined, refine_patch_edges,
};
use tpms_trace::{Plane, Polyline, Rect2, SampleGrid, SurfaceSpec, TraceOpts, trace_section};

const BUMP_NODES: usize = 21;
const BUMP_AMPLITUDE: f64 = 0.05;
const BUMP_TOLERANCE: f64 = 3e-3;
const ESTIMATE_RESOLUTION: (usize, usize) = (81, 81);

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn preset_field(preset: Preset) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn product_bump_field(amplitude: f64) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let pi = arena.constant(PI);
    let px = arena.mul(pi, x);
    let py = arena.mul(pi, y);
    let sx = arena.sin(px);
    let sy = arena.sin(py);
    let product = arena.mul(sx, sy);
    let amp = arena.constant(amplitude);
    let bump = arena.mul(amp, product);
    let half = arena.constant(0.5);
    let base = arena.add(half, bump);
    let neg_base = arena.neg(base);
    let root = arena.add(z, neg_base);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn uniform_params(count: usize) -> Vec<f64> {
    let last = count.saturating_sub(1).max(1);
    (0..count)
        .map(|index| small_f64(index) / small_f64(last))
        .collect()
}

fn clamped_uniform_knots(degree: usize, n_ctrl: usize) -> Vec<f64> {
    let mut knots = vec![0.0; degree + 1];
    let interior = n_ctrl.saturating_sub(degree + 1);
    for k in 1..=interior {
        knots.push(small_f64(k) / small_f64(interior + 1));
    }
    knots.resize(n_ctrl + degree + 1, 1.0);
    knots
}

fn curve(
    degree: usize,
    knots: &[f64],
    controls: &[[f64; 3]],
) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(
        degree,
        knots.to_vec(),
        controls.to_vec(),
    )?)
}

/// Degree-3 cubic boundary curves along the planar square `z = 0.5`.
fn bump_edges() -> Result<PatchEdges, Box<dyn Error>> {
    let degree = 3;
    let n_u = 4;
    let n_v = 4;
    let knots_u = clamped_uniform_knots(degree, n_u);
    let knots_v = clamped_uniform_knots(degree, n_v);
    let mut c0_ctrl = Vec::with_capacity(n_u);
    let mut c1_ctrl = Vec::with_capacity(n_u);
    for i in 0..n_u {
        let t = small_f64(i) / small_f64(n_u - 1);
        c0_ctrl.push([t, 0.0, 0.5]);
        c1_ctrl.push([t, 1.0, 0.5]);
    }
    let mut d0_ctrl = Vec::with_capacity(n_v);
    let mut d1_ctrl = Vec::with_capacity(n_v);
    for j in 0..n_v {
        let s = small_f64(j) / small_f64(n_v - 1);
        d0_ctrl.push([0.0, s, 0.5]);
        d1_ctrl.push([1.0, s, 0.5]);
    }
    Ok(PatchEdges {
        c0: curve(degree, &knots_u, &c0_ctrl)?,
        c1: curve(degree, &knots_u, &c1_ctrl)?,
        d0: curve(degree, &knots_v, &d0_ctrl)?,
        d1: curve(degree, &knots_v, &d1_ctrl)?,
    })
}

fn bump_grid(nu: usize, nv: usize, amplitude: f64) -> SampleGrid {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu.saturating_mul(nv));
    for &u in &us {
        for &v in &vs {
            let z = 0.5 + amplitude * (PI * u).sin() * (PI * v).sin();
            points.push([u, v, z]);
        }
    }
    SampleGrid {
        nu,
        nv,
        points,
        min_quality: 1.0,
        min_quality_cell: (0, 0),
        max_projection_residual: 0.0,
        orientation: 1.0,
        area: 1.0,
    }
}

fn bump_opts(tolerance: f64, max_control_points: usize) -> FitOpts {
    FitOpts {
        degree: 3,
        parameterization: Parameterization::ChordLength,
        tolerance,
        min_control_points: 4,
        max_control_points,
    }
}

fn gyroid_section_curve() -> Result<Option<Polyline>, Box<dyn Error>> {
    let field = preset_field(Preset::Gyroid)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.25,
        tol: 1e-10,
    };
    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-PI, -PI],
        max: [PI, PI],
    };
    let opts = TraceOpts {
        close_tolerance: 2.0 * PI * 1e-3,
        ..TraceOpts::default()
    };
    let polylines = trace_section(&spec, plane, rect, &opts)?;
    Ok(polylines
        .into_iter()
        .max_by(|left, right| left.points.len().cmp(&right.points.len())))
}

fn bench_fitting(c: &mut Criterion) {
    let mut group = c.benchmark_group("fitting");

    match gyroid_section_curve() {
        Ok(Some(curve)) => {
            let opts = FitOpts::default();
            match fit_curve(&curve, &opts) {
                Ok(_) => {
                    group.bench_function("fit_curve_gyroid_x0_curve", |b| {
                        b.iter(|| black_box(fit_curve(black_box(&curve), &opts)));
                    });
                }
                Err(error) => eprintln!(
                    "skipping gyroid curve fit ({} points): {error}",
                    curve.points.len()
                ),
            }
        }
        Ok(None) => eprintln!("skipping gyroid curve fit: no section curve found"),
        Err(error) => eprintln!("skipping gyroid curve fit: {error}"),
    }

    let Ok(field) = product_bump_field(BUMP_AMPLITUDE) else {
        group.finish();
        return;
    };
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let grid = bump_grid(BUMP_NODES, BUMP_NODES, BUMP_AMPLITUDE);
    let Ok(edges) = bump_edges() else {
        group.finish();
        return;
    };

    let single_opts = bump_opts(1.0, 4);
    if fit_patch(&grid, &edges, &spec, &single_opts).is_ok() {
        group.bench_function("fit_patch_bump_21x21_4x4", |b| {
            b.iter(|| black_box(fit_patch(&grid, &edges, &spec, &single_opts)));
        });
    }

    let refined_opts = bump_opts(BUMP_TOLERANCE, 12);
    match fit_patch_refined(&grid, &edges, &spec, &refined_opts) {
        Ok((surface, _)) => {
            group.bench_function("fit_patch_refined_bump_21x21", |b| {
                b.iter(|| black_box(fit_patch_refined(&grid, &edges, &spec, &refined_opts)));
            });
            if estimate_patch_error(&surface, &spec, ESTIMATE_RESOLUTION).is_ok() {
                group.bench_function("estimate_patch_error_bump_81x81", |b| {
                    b.iter(|| {
                        black_box(estimate_patch_error(&surface, &spec, ESTIMATE_RESOLUTION))
                    });
                });
            }
        }
        Err(error) => {
            eprintln!("skipping refined bump benchmark: {error}");
        }
    }

    if refine_patch_edges(&edges).is_ok() {
        group.bench_function("refine_patch_edges_bump_4x4", |b| {
            b.iter(|| black_box(refine_patch_edges(&edges)));
        });
    }

    group.finish();
}

criterion_group!(benches, bench_fitting);
criterion_main!(benches);
