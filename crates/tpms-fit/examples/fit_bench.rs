// SPDX-License-Identifier: Apache-2.0

//! Dev-only deterministic benchmark for the P1-12 curve fit (A7-A10,
//! decision D-021).
//!
//! Usage:
//!
//! ```text
//! cargo run --release -p tpms-fit --example fit_bench
//! ```
//!
//! Includes `src/bspline.rs` and `src/fit.rs` directly so the benchmark can
//! time internal kernels (`parameterize`, `placement_knots`,
//! `banded_cholesky_factor`, `solve_least_squares`) without widening the
//! public API. [`sanity_check`] exercises every public item so the included
//! copies compile in the same shape as the library. Baselines are independent
//! naive, unscaled or dense implementations timed on the same seeded inputs,
//! best of three runs.

#[path = "../src/bspline.rs"]
mod bspline;
#[path = "../src/fit.rs"]
mod fit;

use std::array;
use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

use tpms_trace::{BoundaryCurve, Polyline};

const SEED: u64 = 20_261_222;
const A7_CALLS: usize = 10_000;
const A8_CALLS: usize = 10_000;
const A9_CALLS: usize = 2_000;
const A10_CALLS: usize = 10_000;
const FIT_CALLS: usize = 1_000;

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

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn best_ns_per_call<T, F: FnMut() -> T>(calls: usize, mut work: F) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let start = Instant::now();
        let result = work();
        let elapsed = start.elapsed().as_secs_f64();
        black_box(result);
        if elapsed < best {
            best = elapsed;
        }
    }
    best * 1e9 / small_f64(calls)
}

fn point_sum(point: [f64; 3]) -> f64 {
    point[0] + point[1] + point[2]
}

fn curve_points(count: usize) -> Vec<[f64; 3]> {
    (0..count)
        .map(|index| {
            let t = small_f64(index) / small_f64(count.saturating_sub(1).max(1));
            let angle = 0.2 + 6.0 * t;
            [
                1.2 * angle.cos(),
                0.8 * angle.sin() + 0.15 * (3.0 * angle).sin(),
                0.9 * t + 0.25 * (2.0 * angle).cos(),
            ]
        })
        .collect()
}

fn make_polyline(points: Vec<[f64; 3]>) -> Polyline {
    // Deliberately leave the cached arc lengths inconsistent: A7 must ignore them.
    let len = points.len();
    Polyline {
        points,
        arc_lengths: vec![0.0; len],
        closed: false,
    }
}

fn seeded_parameters(count: usize) -> Vec<f64> {
    let mut rng = SplitMix64::new(SEED);
    let mut values: Vec<f64> = (0..count).map(|_| rng.range(0.0, 1.0)).collect();
    values.sort_by(f64::total_cmp);
    if let Some(first) = values.first_mut() {
        *first = 0.0;
    }
    if let Some(last) = values.last_mut() {
        *last = 1.0;
    }
    values
}

fn naive_parameterize(points: &[[f64; 3]], kind: fit::Parameterization) -> Vec<f64> {
    let mut parameters = Vec::with_capacity(points.len());
    parameters.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        let dx = pair[1][0] - pair[0][0];
        let dy = pair[1][1] - pair[0][1];
        let dz = pair[1][2] - pair[0][2];
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        let weight = match kind {
            fit::Parameterization::ChordLength => distance,
            fit::Parameterization::Centripetal => distance.powf(0.5),
        };
        total += weight;
        parameters.push(total);
    }
    let last_index = parameters.len().saturating_sub(1);
    for value in parameters.iter_mut().take(last_index).skip(1) {
        *value /= total;
    }
    if let Some(last) = parameters.last_mut() {
        *last = 1.0;
    }
    parameters
}

fn bench_a7() -> Result<(), Box<dyn Error>> {
    for count in [17_usize, 65, 257, 1_025] {
        let points = curve_points(count);
        for kind in [
            fit::Parameterization::ChordLength,
            fit::Parameterization::Centripetal,
        ] {
            let label = match kind {
                fit::Parameterization::ChordLength => "chord",
                fit::Parameterization::Centripetal => "centripetal",
            };
            let expected = naive_parameterize(&points, kind);
            let actual = fit::parameterize(&points, kind)?;
            for (index, (&a, &e)) in actual.iter().zip(&expected).enumerate() {
                assert!(
                    (a - e).abs() <= 1e-12,
                    "A7 mismatch points={count} rule={label} index={index}: {a} vs {e}"
                );
            }
            let optimized_ns = best_ns_per_call(A7_CALLS, || {
                let mut acc = 0.0;
                for _ in 0..A7_CALLS {
                    let result = fit::parameterize(&points, kind);
                    acc += result.map_or(0.0, |values| values.last().copied().unwrap_or(0.0));
                }
                acc
            });
            let naive_ns = best_ns_per_call(A7_CALLS, || {
                let mut acc = 0.0;
                for _ in 0..A7_CALLS {
                    let values = naive_parameterize(&points, kind);
                    acc += values.last().copied().unwrap_or(0.0);
                }
                acc
            });
            println!(
                "A7 points={count} rule={label} optimized_ns={optimized_ns:.3} naive_ns={naive_ns:.3} speedup={:.2}",
                naive_ns / optimized_ns
            );
        }
    }
    Ok(())
}

/// Exact IEEE-754 binary64 floor-to-`usize` conversion without a float cast
/// (used only by the dev benchmark's floating-point A8 baseline).
fn floor_to_usize(value: f64) -> Option<usize> {
    if !value.is_finite() || value < 0.0 || value >= 9_007_199_254_740_992.0 {
        return None;
    }
    let bits = value.to_bits();
    let exponent_bits = i32::try_from((bits >> 52) & 0x7ff).ok()?;
    let exponent = exponent_bits - 1023;
    if exponent < 0 {
        return Some(0);
    }
    let significand = (bits & 0x000f_ffff_ffff_ffff) | 0x0010_0000_0000_0000;
    let shift = u32::try_from(52 - exponent).ok()?;
    let raw = if shift >= 64 { 0 } else { significand >> shift };
    usize::try_from(raw).ok()
}

fn naive_placement_knots(
    degree: usize,
    control_points: usize,
    parameters: &[f64],
) -> Result<Vec<f64>, &'static str> {
    let count = parameters.len();
    let spans = control_points.saturating_sub(degree);
    if spans == 0 || control_points < degree + 1 || count < control_points {
        return Err("invalid shape");
    }
    let mut knots = vec![0.0; control_points + degree + 1];
    for knot in knots.iter_mut().skip(control_points) {
        *knot = 1.0;
    }
    for j in 1..spans {
        let index = (small_f64(j) * (small_f64(count) / small_f64(spans))).floor();
        let Some(&value) = parameters.get(floor_to_usize(index).ok_or("index out of range")?)
        else {
            return Err("index out of range");
        };
        knots[degree + j] = value;
    }
    Ok(knots)
}

fn bench_a8() -> Result<(), Box<dyn Error>> {
    for count in [17_usize, 65, 257, 1_025] {
        let parameters = seeded_parameters(count);
        for degree in [3_usize, 5] {
            for control_points in [degree + 1, 7, 15, 31] {
                if control_points > count || control_points <= degree {
                    continue;
                }
                let expected = naive_placement_knots(degree, control_points, &parameters)
                    .map_err(|message| format!("naive A8 failed: {message}"))?;
                let actual = fit::placement_knots(degree, control_points, &parameters)?;
                assert_eq!(
                    actual, expected,
                    "A8 mismatch count={count} degree={degree}"
                );
                let optimized_ns = best_ns_per_call(A8_CALLS, || {
                    let mut acc = 0.0;
                    for _ in 0..A8_CALLS {
                        let result = fit::placement_knots(degree, control_points, &parameters);
                        acc += result.map_or(0.0, |knots| knots.last().copied().unwrap_or(0.0));
                    }
                    acc
                });
                let naive_ns = best_ns_per_call(A8_CALLS, || {
                    let mut acc = 0.0;
                    for _ in 0..A8_CALLS {
                        let result = naive_placement_knots(degree, control_points, &parameters);
                        acc += result.map_or(0.0, |knots| knots.last().copied().unwrap_or(0.0));
                    }
                    acc
                });
                println!(
                    "A8 params={count} degree={degree} n_ctrl={control_points} optimized_ns={optimized_ns:.3} naive_ns={naive_ns:.3} speedup={:.2}",
                    naive_ns / optimized_ns
                );
            }
        }
    }
    Ok(())
}

fn banded_spd(rng: &mut SplitMix64, n: usize, half_bw: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
    let stride = half_bw + 1;
    let mut factor = vec![0.0; n * stride];
    for (row, slot_row) in factor.chunks_mut(stride).enumerate() {
        for (delta, slot) in slot_row.iter_mut().enumerate().take(half_bw.min(row) + 1) {
            *slot = if delta == 0 {
                2.0 + rng.range(0.0, 1.0)
            } else {
                rng.range(-0.3, 0.3)
            };
        }
    }
    let mut lower = vec![0.0; n * stride];
    for i in 0..n {
        for delta in 0..=half_bw.min(i) {
            let j = i - delta;
            let mut sum = 0.0;
            for k in i.saturating_sub(half_bw)..=j {
                let left = factor[i * stride + (i - k)];
                let right = factor[j * stride + (j - k)];
                sum += left * right;
            }
            lower[i * stride + delta] = sum;
        }
    }
    let mut dense = vec![vec![0.0; n]; n];
    for i in 0..n {
        for delta in 0..=half_bw.min(i) {
            let j = i - delta;
            let value = lower[i * stride + delta];
            dense[i][j] = value;
            dense[j][i] = value;
        }
    }
    (lower, dense)
}

fn bench_band_index(row: usize, offset: usize, stride: usize) -> Option<usize> {
    row.checked_mul(stride)?.checked_add(offset)
}

fn bench_band_get(data: &[f64], row: usize, offset: usize, stride: usize) -> Option<f64> {
    let index = bench_band_index(row, offset, stride)?;
    data.get(index).copied()
}

fn bench_band_set(data: &mut [f64], row: usize, offset: usize, stride: usize, value: f64) -> bool {
    let Some(index) = bench_band_index(row, offset, stride) else {
        return false;
    };
    let Some(slot) = data.get_mut(index) else {
        return false;
    };
    *slot = value;
    true
}

/// A10 factor-only baseline: identical checked band access, finiteness and
/// pivot validation as `fit::banded_cholesky_factor`, without the trailing
/// min/max pivot scan or ratio guard.
fn factor_only(n: usize, half_bw: usize, lower_band: &[f64]) -> bool {
    if n == 0 || half_bw >= n {
        return false;
    }
    let Some(stride) = half_bw.checked_add(1) else {
        return false;
    };
    let Some(expected) = n.checked_mul(stride) else {
        return false;
    };
    if lower_band.len() != expected {
        return false;
    }
    let mut lower = vec![0.0; expected];
    for i in 0..n {
        let j_start = i.saturating_sub(half_bw);
        for j in j_start..=i {
            let delta = i.saturating_sub(j);
            let Some(matrix_entry) = bench_band_get(lower_band, i, delta, stride) else {
                return false;
            };
            if !matrix_entry.is_finite() {
                return false;
            }
            let mut sum = matrix_entry;
            for k in j_start..j {
                let Some(left) = bench_band_get(&lower, i, i.saturating_sub(k), stride) else {
                    return false;
                };
                let Some(right) = bench_band_get(&lower, j, j.saturating_sub(k), stride) else {
                    return false;
                };
                sum -= left * right;
            }
            if i == j {
                if !sum.is_finite() || sum <= 0.0 {
                    return false;
                }
                let diagonal = sum.sqrt();
                if !diagonal.is_finite() || diagonal <= 0.0 {
                    return false;
                }
                if !bench_band_set(&mut lower, i, 0, stride, diagonal) {
                    return false;
                }
            } else {
                let Some(diagonal) = bench_band_get(&lower, j, 0, stride) else {
                    return false;
                };
                if !diagonal.is_finite() || diagonal <= 0.0 {
                    return false;
                }
                let value = sum / diagonal;
                if !value.is_finite() {
                    return false;
                }
                if !bench_band_set(&mut lower, i, delta, stride, value) {
                    return false;
                }
            }
        }
    }
    true
}

fn bench_a10() {
    let mut rng = SplitMix64::new(SEED);
    for n in [15_usize, 31, 63, 127] {
        for half_bw in [3_usize, 5] {
            let (lower, _) = banded_spd(&mut rng, n, half_bw);
            let guarded_ns = best_ns_per_call(A10_CALLS, || {
                let mut acc = 0;
                for _ in 0..A10_CALLS {
                    let result = fit::banded_cholesky_factor(n, half_bw, &lower);
                    if result.is_ok() {
                        acc += 1;
                    }
                }
                acc
            });
            let factor_only_ns = best_ns_per_call(A10_CALLS, || {
                let mut acc = 0;
                for _ in 0..A10_CALLS {
                    if factor_only(n, half_bw, &lower) {
                        acc += 1;
                    }
                }
                acc
            });
            let overhead = (guarded_ns - factor_only_ns) / factor_only_ns * 100.0;
            println!(
                "A10 n={n} half_bw={half_bw} guarded_ns={guarded_ns:.3} factor_only_ns={factor_only_ns:.3} overhead_pct={overhead:.2}"
            );
        }
    }
}

fn dense_cholesky_factor(matrix: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = matrix.len();
    let mut lower = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = matrix[i][j];
            for k in 0..j {
                sum -= lower[i][k] * lower[j][k];
            }
            if i == j {
                lower[i][j] = sum.sqrt();
            } else {
                lower[i][j] = sum / lower[j][j];
            }
        }
    }
    lower
}

fn dense_cholesky_solve(lower: &[Vec<f64>], rhs: &[f64]) -> Vec<f64> {
    let n = rhs.len();
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut sum = rhs[i];
        for k in 0..i {
            sum -= lower[i][k] * y[k];
        }
        y[i] = sum / lower[i][i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut sum = y[i];
        for k in i + 1..n {
            sum -= lower[k][i] * x[k];
        }
        x[i] = sum / lower[i][i];
    }
    x
}

fn bench_a9_factor_solve() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED);
    for n in [5_usize, 13, 29, 61] {
        for half_bw in [3_usize, 5.min(n - 1)] {
            if half_bw >= n {
                continue;
            }
            let (lower, dense) = banded_spd(&mut rng, n, half_bw);
            let rhs: [Vec<f64>; 3] =
                array::from_fn(|_| (0..n).map(|_| rng.range(-1.0, 1.0)).collect());
            let dense_factor = dense_cholesky_factor(&dense);
            let expected = dense_cholesky_solve(&dense_factor, &rhs[0]);
            let factor = fit::banded_cholesky_factor(n, half_bw, &lower)?;
            let mut actual = rhs[0].clone();
            factor.solve(&mut actual)?;
            for (index, (&a, &e)) in actual.iter().zip(&expected).enumerate() {
                assert!(
                    (a - e).abs() <= 1e-10 * e.abs().max(1.0),
                    "A9 mismatch n={n} half_bw={half_bw} index={index}: {a} vs {e}"
                );
            }
            let banded_ns = best_ns_per_call(A9_CALLS, || {
                let mut acc = 0.0;
                for _ in 0..A9_CALLS {
                    if let Ok(factor) = fit::banded_cholesky_factor(n, half_bw, &lower) {
                        for rhs_column in &rhs {
                            let mut work = rhs_column.clone();
                            if factor.solve(&mut work).is_ok() {
                                acc += work.first().copied().unwrap_or(0.0);
                            }
                        }
                    }
                }
                acc
            });
            let dense_ns = best_ns_per_call(A9_CALLS, || {
                let mut acc = 0.0;
                for _ in 0..A9_CALLS {
                    let factor = dense_cholesky_factor(&dense);
                    for rhs_column in &rhs {
                        let solved = dense_cholesky_solve(&factor, rhs_column);
                        acc += solved.first().copied().unwrap_or(0.0);
                    }
                }
                acc
            });
            println!(
                "A9factor n={n} half_bw={half_bw} banded_ns={banded_ns:.3} dense_ns={dense_ns:.3} speedup={:.2}",
                dense_ns / banded_ns
            );
        }
    }
    Ok(())
}

fn dense_fit_baseline(
    degree: usize,
    knots: &[f64],
    parameters: &[f64],
    points: &[[f64; 3]],
) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    let control_points = knots
        .len()
        .checked_sub(degree + 1)
        .ok_or("bad knot count")?;
    let last_control = control_points - 1;
    let interior = control_points - 2;
    let first = points[0];
    let last = points[points.len() - 1];
    let mut matrix = vec![vec![0.0; interior]; interior];
    let mut rhs = vec![[0.0; 3]; interior];
    for i in 1..points.len() - 1 {
        let u = parameters[i];
        let span = bspline::find_span(degree, knots, u)?;
        let basis = bspline::basis_funs(span, u, degree, knots)?;
        let active_start = span.checked_sub(degree).ok_or("invalid span")?;
        let mut target = points[i];
        for (r, &weight) in basis.iter().take(degree + 1).enumerate() {
            let global = active_start + r;
            if global == 0 {
                for coordinate in 0..3 {
                    target[coordinate] -= weight * first[coordinate];
                }
            } else if global == last_control {
                for coordinate in 0..3 {
                    target[coordinate] -= weight * last[coordinate];
                }
            }
        }
        for (r, &row_weight) in basis.iter().take(degree + 1).enumerate() {
            let row_global = active_start + r;
            if row_global == 0 || row_global >= last_control {
                continue;
            }
            let row = row_global - 1;
            for coordinate in 0..3 {
                rhs[row][coordinate] += row_weight * target[coordinate];
            }
            for (s, &column_weight) in basis.iter().take(degree + 1).enumerate() {
                let column_global = active_start + s;
                if column_global == 0 || column_global >= last_control {
                    continue;
                }
                let column = column_global - 1;
                matrix[row][column] += row_weight * column_weight;
            }
        }
    }
    let factor = dense_cholesky_factor(&matrix);
    let mut ctrl = vec![[0.0; 3]; control_points];
    ctrl[0] = first;
    ctrl[last_control] = last;
    for coordinate in 0..3 {
        let column: Vec<f64> = rhs.iter().map(|row| row[coordinate]).collect();
        let solution = dense_cholesky_solve(&factor, &column);
        for index in 0..interior {
            ctrl[index + 1][coordinate] = solution[index];
        }
    }
    Ok(ctrl)
}

/// End-to-end dense baseline: A7/A8, curve construction and sample-error
/// evaluation are the same as `fit_curve`; only the least-squares assembly and
/// solve use dense normal-equation Cholesky (and the public B-spline
/// evaluator).
fn dense_fit_curve(
    input: &Polyline,
    degree: usize,
    control_points: usize,
) -> Result<f64, Box<dyn Error>> {
    let points = &input.points;
    let parameters = fit::parameterize(points, fit::Parameterization::ChordLength)?;
    let knots = fit::placement_knots(degree, control_points, &parameters)?;
    let ctrl = dense_fit_baseline(degree, &knots, &parameters, points)?;
    let curve = bspline::BSplineCurve::new(degree, knots, ctrl)?;
    let mut max_error: f64 = 0.0;
    for (point, &parameter) in points.iter().zip(&parameters) {
        let fitted = bspline::eval_curve(&curve, parameter)?;
        let dx = fitted[0] - point[0];
        let dy = fitted[1] - point[1];
        let dz = fitted[2] - point[2];
        let error = (dx * dx + dy * dy + dz * dz).sqrt();
        if error > max_error {
            max_error = error;
        }
    }
    Ok(max_error)
}

fn fit_case(
    points: &[[f64; 3]],
    degree: usize,
    control_points: usize,
) -> Result<usize, Box<dyn Error>> {
    let input = make_polyline(points.to_vec());
    let opts = fit::FitOpts {
        degree,
        parameterization: fit::Parameterization::ChordLength,
        tolerance: 1e9,
        min_control_points: control_points,
        max_control_points: control_points,
    };
    let (curve, report) = fit::fit_curve(&input, &opts)?;
    if report.iterations != 1 || curve.ctrl().len() != control_points {
        return Err("unexpected fit report".into());
    }
    let parameters = fit::parameterize(points, fit::Parameterization::ChordLength)?;
    let knots = fit::placement_knots(degree, control_points, &parameters)?;
    let baseline = dense_fit_baseline(degree, &knots, &parameters, points)?;
    for (index, (&actual, &expected)) in curve.ctrl().iter().zip(&baseline).enumerate() {
        for axis in 0..3 {
            assert!(
                (actual[axis] - expected[axis]).abs() <= 1e-10 * expected[axis].abs().max(1.0),
                "end-to-end control mismatch degree={degree} n_ctrl={control_points} index={index} axis={axis}"
            );
        }
    }
    Ok(control_points)
}

fn bench_a9_end_to_end() -> Result<(), Box<dyn Error>> {
    for samples in [65_usize, 257, 1_025] {
        let points = curve_points(samples);
        for degree in [3_usize, 5] {
            for control_points in [7_usize, 15, 31, 63] {
                if control_points <= degree || control_points > samples {
                    continue;
                }
                let input = make_polyline(points.clone());
                let opts = fit::FitOpts {
                    degree,
                    parameterization: fit::Parameterization::ChordLength,
                    tolerance: 1e9,
                    min_control_points: control_points,
                    max_control_points: control_points,
                };
                let check = fit_case(&points, degree, control_points)?;
                assert_eq!(check, control_points);
                let dense_check = dense_fit_curve(&input, degree, control_points)?;
                assert!(dense_check.is_finite(), "dense baseline produced no report");
                let fit_ns = best_ns_per_call(FIT_CALLS, || {
                    let mut acc = 0.0;
                    for _ in 0..FIT_CALLS {
                        let result = fit::fit_curve(&input, &opts);
                        if let Ok((curve, _)) = result {
                            acc += curve.ctrl().first().map_or(0.0, |point| point_sum(*point));
                        }
                    }
                    acc
                });
                let dense_ns = best_ns_per_call(FIT_CALLS, || {
                    let mut acc = 0.0;
                    for _ in 0..FIT_CALLS {
                        let result = dense_fit_curve(&input, degree, control_points);
                        if let Ok(max_error) = result {
                            acc += max_error;
                        }
                    }
                    acc
                });
                println!(
                    "A9fit samples={samples} degree={degree} n_ctrl={control_points} banded_ns={fit_ns:.3} dense_ns={dense_ns:.3} speedup={:.2}",
                    dense_ns / fit_ns
                );
            }
        }
    }
    Ok(())
}

fn sanity_check() -> Result<(), Box<dyn Error>> {
    let knots = vec![0.0, 0.0, 1.0, 1.0];
    let grid = bspline::ControlGrid::new(
        2,
        2,
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
    )?;
    let _ = (
        grid.rows(),
        grid.cols(),
        grid.points().len(),
        grid.get(0, 1),
    );
    let curve = bspline::BSplineCurve::new(1, knots.clone(), vec![[0.0; 3], [1.0; 3]])?;
    let _ = (curve.degree(), curve.knots(), curve.ctrl(), curve.domain());
    let surface = bspline::BSplineSurface::new(1, 1, knots.clone(), knots.clone(), grid)?;
    let _ = (
        surface.deg_u(),
        surface.deg_v(),
        surface.knots_u(),
        surface.knots_v(),
        surface.ctrl().rows(),
        surface.ctrl().cols(),
        surface.domain_u(),
        surface.domain_v(),
    );
    let span = bspline::find_span(1, &knots, 0.5)?;
    let _ = bspline::basis_funs(span, 0.5, 1, &knots)?;
    let _ = bspline::basis_derivatives(span, 0.5, 1, 1, &knots)?;
    let _ = bspline::eval_curve(&curve, 0.5)?;
    let curve_derivs = bspline::eval_curve_derivs(&curve, 0.5, 1)?;
    let _ = curve_derivs.ders[0];
    let _ = bspline::eval_surface(&surface, 0.5, 0.5)?;
    let surface_derivs = bspline::eval_surface_first_derivs(&surface, 0.5, 0.5)?;
    let _ = (surface_derivs.point, surface_derivs.du, surface_derivs.dv);
    let _ = (
        bspline::MAX_DEGREE,
        bspline::MAX_BASIS,
        bspline::MAX_DERIV_ORDER,
        bspline::MAX_DERIV_ROWS,
    );
    let spline_errors = [
        bspline::SplineError::UnsupportedDegree { degree: 0 },
        bspline::SplineError::TooFewControlPoints {
            degree: 1,
            available: 1,
        },
        bspline::SplineError::KnotCount {
            expected: 4,
            actual: 3,
        },
        bspline::SplineError::NonFiniteKnot { index: 0 },
        bspline::SplineError::DecreasingKnot { index: 1 },
        bspline::SplineError::KnotMultiplicity {
            index: 1,
            multiplicity: 2,
        },
        bspline::SplineError::EmptyEndSpan { start: true },
        bspline::SplineError::NonFiniteControlPoint { index: 0 },
        bspline::SplineError::InvalidControlGrid {
            rows: 0,
            cols: 0,
            len: 0,
        },
        bspline::SplineError::NonFiniteParameter,
        bspline::SplineError::ParameterOutsideDomain,
        bspline::SplineError::InvalidSpan { span: 0 },
        bspline::SplineError::UnsupportedOrder { order: 7, max: 6 },
    ];
    for error in spline_errors {
        let _ = format!("{error}");
    }
    Ok(())
}

fn sanity_check_fit() -> Result<(), Box<dyn Error>> {
    let defaults = fit::FitOpts::default();
    let _ = (
        defaults.degree,
        defaults.parameterization,
        defaults.tolerance,
        defaults.min_control_points,
        defaults.max_control_points,
        fit::DEFAULT_FIT_DEGREE,
        fit::DEFAULT_FIT_TOLERANCE,
        fit::DEFAULT_FIT_MIN_CONTROL_POINTS,
        fit::DEFAULT_FIT_MAX_CONTROL_POINTS,
    );
    let input = make_polyline(curve_points(9));
    let (fitted, report) = fit::fit_curve(&input, &defaults)?;
    let (fixed, fixed_report) = fit::fit_curve_fixed_knots(
        &input,
        1,
        &[0.0, 0.0, 1.0, 1.0],
        fit::Parameterization::ChordLength,
    )?;
    let _ = (
        fitted.degree(),
        fitted.knots().len(),
        fitted.ctrl().len(),
        fixed.ctrl().len(),
        fixed_report.iterations,
        report.max_error,
        report.mean_error,
        report.control_points,
        report.iterations,
        report.worst_parameter,
        report.worst_parameter_v,
    );
    for error in fit_error_variants(report) {
        let _ = format!("{error}");
        let _ = error.source();
    }
    Ok(())
}

fn fit_error_variants(report: fit::FitReport) -> Vec<fit::FitError> {
    vec![
        fit::FitError::TooFewPoints {
            needed: 2,
            available: 1,
        },
        fit::FitError::NonFinitePoint { index: 0 },
        fit::FitError::DuplicatePoint { index: 1 },
        fit::FitError::NonFiniteDistance { index: 1 },
        fit::FitError::NonIncreasingParameter { index: 1 },
        fit::FitError::UnsupportedDegree { degree: 0 },
        fit::FitError::InvalidTolerance { tolerance: 0.0 },
        fit::FitError::InvalidControlPointBounds { min: 2, max: 1 },
        fit::FitError::IndexOverflow,
        fit::FitError::NonFiniteParameter { index: 0 },
        fit::FitError::InvalidParameterDomain { index: 0 },
        fit::FitError::InvalidParameterCount {
            expected: 2,
            actual: 1,
        },
        fit::FitError::Spline(bspline::SplineError::NonFiniteParameter),
        fit::FitError::InvalidBandwidth { n: 0, half_bw: 0 },
        fit::FitError::InvalidBandedLength {
            expected: 1,
            actual: 0,
        },
        fit::FitError::NonFiniteMatrix { row: 0, col: 0 },
        fit::FitError::NotPositiveDefinite { index: 0 },
        fit::FitError::IllConditioned { pivot_ratio: 0.0 },
        fit::FitError::InvalidRhsLength {
            expected: 1,
            actual: 0,
        },
        fit::FitError::NonFiniteRhs { index: 0 },
        fit::FitError::NonFiniteSolution { index: 0 },
        fit::FitError::InvalidSampleGrid {
            nu: 1,
            nv: 1,
            len: 1,
        },
        fit::FitError::EdgeDegreeMismatch {
            edge: BoundaryCurve::C0,
            expected: 3,
            actual: 2,
        },
        fit::FitError::EdgeControlCountMismatch {
            edge: BoundaryCurve::C1,
            expected: 4,
            actual: 3,
        },
        fit::FitError::EdgeKnotMismatch {
            edge: BoundaryCurve::D1,
            index: 0,
        },
        fit::FitError::EdgeNotClamped {
            edge: BoundaryCurve::D0,
        },
        fit::FitError::CornerMismatch {
            corner: 0,
            expected: [0.0; 3],
            actual: [1.0; 3],
        },
        fit::FitError::NonFiniteError { sample: 0 },
        fit::FitError::InvalidLevel { level: f64::NAN },
        fit::FitError::InvalidEstimateResolution { nu: 1, nv: 4 },
        fit::FitError::FieldEvaluation { sample: 0 },
        fit::FitError::NonFiniteField { sample: 0 },
        fit::FitError::DegenerateGradient {
            sample: 0,
            gradient_norm: 0.0,
        },
        fit::FitError::InitialControlPointsOverBudget { u: 4, v: 4, max: 3 },
        fit::FitError::ToleranceNotMet { report },
    ]
}

fn main() -> Result<(), Box<dyn Error>> {
    sanity_check()?;
    sanity_check_fit()?;
    bench_a7()?;
    bench_a8()?;
    bench_a10();
    bench_a9_factor_solve()?;
    bench_a9_end_to_end()?;
    Ok(())
}
