// SPDX-License-Identifier: Apache-2.0

//! Dev-only deterministic benchmark for the P1-11 B-spline core (A1-A4,
//! decision D-020).
//!
//! Usage:
//!
//! ```text
//! cargo run --release -p tpms-fit --example bspline_bench
//! ```
//!
//! Includes `src/bspline.rs` directly so the benchmark can time the internal
//! const-generic kernels (`find_span_core`, `basis_funs_const`) without
//! widening the public API; [`sanity_check`] exercises every public item so
//! the included copy is compiled in the same shape as the library. Baselines
//! are independent recursive, linear-scan, heap-allocated or finite-difference
//! implementations timed on the same seeded inputs, best of three runs.

#[path = "../src/bspline.rs"]
mod bspline;

use std::error::Error;
use std::hint::black_box;
use std::time::Instant;

const SEED: u64 = 20_261_214;
const A1_LOOKUPS: usize = 1_000_000;
const A2_CALLS: usize = 200_000;
const A3_CALLS: usize = 50_000;
const A4_POINT_CALLS: usize = 200_000;
const A4_DERIV_CALLS: usize = 50_000;
const DERIV_STEP: f64 = 1e-6;
const MAX_GRID: usize = 16;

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

    fn point(&mut self, half_extent: f64) -> [f64; 3] {
        [
            self.range(-half_extent, half_extent),
            self.range(-half_extent, half_extent),
            self.range(-half_extent, half_extent),
        ]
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

fn deriv_sum(point: [f64; 3], du: [f64; 3], dv: [f64; 3]) -> f64 {
    point_sum(point) + point_sum(du) + point_sum(dv)
}

fn clamped_knots(degree: usize, n_ctrl: usize) -> Vec<f64> {
    let interior = n_ctrl - degree - 1;
    let mut knots = vec![0.0; degree + 1];
    for index in 1..=interior {
        knots.push(small_f64(index) / small_f64(interior + 1));
    }
    knots.extend(std::iter::repeat_n(1.0, degree + 1));
    knots
}

fn repeated_knots(degree: usize, n_ctrl: usize) -> Vec<f64> {
    let mut knots = clamped_knots(degree, n_ctrl);
    let interior = n_ctrl - degree - 1;
    if interior >= 2
        && let (Some(first), Some(slot)) =
            (knots.get(degree + 1).copied(), knots.get_mut(degree + 2))
    {
        *slot = first;
    }
    knots
}

fn uneven_knots(degree: usize, n_ctrl: usize) -> Vec<f64> {
    let interior = n_ctrl - degree - 1;
    let mut knots = vec![0.0; degree + 1];
    for index in 1..=interior {
        let ratio = small_f64(index) / small_f64(interior + 1);
        knots.push(ratio * ratio * ratio * ratio);
    }
    knots.extend(std::iter::repeat_n(1.0, degree + 1));
    knots
}

fn linear_span(knots: &[f64], degree: usize, last: usize, u: f64) -> usize {
    let high = knots.get(last + 1).copied().unwrap_or(u);
    if u >= high {
        return last;
    }
    let mut span = degree;
    while span < last {
        let upper = knots.get(span + 1).copied().unwrap_or(u);
        if u < upper {
            break;
        }
        span += 1;
    }
    span
}

fn bench_a1() {
    let degree = 3_usize;
    let mut rng = SplitMix64::new(SEED ^ 0xA1);
    for n_ctrl in [degree + 1, degree + 4, degree + 12, 64, 256] {
        let last = n_ctrl - 1;
        let variants = [
            ("clamped", clamped_knots(degree, n_ctrl)),
            ("repeated", repeated_knots(degree, n_ctrl)),
            ("uneven", uneven_knots(degree, n_ctrl)),
        ];
        for (label, knots) in variants {
            let params: Vec<f64> = (0..A1_LOOKUPS).map(|_| rng.unit()).collect();
            let binary_ns = best_ns_per_call(A1_LOOKUPS, || {
                let mut checksum = 0_usize;
                for &u in &params {
                    let span = bspline::find_span_core(&knots, degree, last, u);
                    checksum = checksum.wrapping_add(span);
                }
                checksum
            });
            let linear_ns = best_ns_per_call(A1_LOOKUPS, || {
                let mut checksum = 0_usize;
                for &u in &params {
                    let span = linear_span(&knots, degree, last, u);
                    checksum = checksum.wrapping_add(span);
                }
                checksum
            });
            let speedup = linear_ns / binary_ns;
            println!(
                "A1 degree={degree} n_ctrl={n_ctrl} knots={label} binary_ns={binary_ns:.3} linear_ns={linear_ns:.3} speedup={speedup:.2}"
            );
        }
    }
}

fn kernel_basis(degree: usize, span: usize, u: f64, knots: &[f64]) -> [f64; bspline::MAX_BASIS] {
    match degree {
        1 => bspline::basis_funs_const::<1>(span, u, knots),
        2 => bspline::basis_funs_const::<2>(span, u, knots),
        3 => bspline::basis_funs_const::<3>(span, u, knots),
        4 => bspline::basis_funs_const::<4>(span, u, knots),
        5 => bspline::basis_funs_const::<5>(span, u, knots),
        _ => [0.0; bspline::MAX_BASIS],
    }
}

fn recursive_basis(i: usize, degree: usize, u: f64, knots: &[f64], n_ctrl: usize) -> f64 {
    if i >= n_ctrl {
        return 0.0;
    }
    if degree == 0 {
        if i + 1 == n_ctrl && u >= knots[n_ctrl] {
            return 1.0;
        }
        if knots[i] <= u && u < knots[i + 1] {
            return 1.0;
        }
        return 0.0;
    }
    let mut sum = 0.0;
    let d1 = knots[i + degree] - knots[i];
    if d1 != 0.0 {
        sum += (u - knots[i]) / d1 * recursive_basis(i, degree - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + degree + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum +=
            (knots[i + degree + 1] - u) / d2 * recursive_basis(i + 1, degree - 1, u, knots, n_ctrl);
    }
    sum
}

fn recursive_basis_window(
    span: usize,
    degree: usize,
    u: f64,
    knots: &[f64],
    n_ctrl: usize,
) -> [f64; bspline::MAX_BASIS] {
    let start = span.saturating_sub(degree);
    let mut out = [0.0; bspline::MAX_BASIS];
    for r in 0..=degree {
        if let Some(slot) = out.get_mut(r) {
            *slot = recursive_basis(start + r, degree, u, knots, n_ctrl);
        }
    }
    out
}

fn runtime_basis(span: usize, u: f64, degree: usize, knots: &[f64]) -> Vec<f64> {
    let mut values = vec![0.0; degree + 1];
    if values.is_empty() {
        return values;
    }
    values[0] = 1.0;
    let mut left = vec![0.0; degree + 1];
    let mut right = vec![0.0; degree + 1];
    for j in 1..=degree {
        right[j] = knots[span + j] - u;
        left[j] = u - knots[span + 1 - j];
        let mut saved = 0.0;
        for r in 0..j {
            let denom = right[r + 1] + left[j - r];
            let temp = if denom == 0.0 { 0.0 } else { values[r] / denom };
            values[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        values[j] = saved;
    }
    values
}

fn bench_a2() {
    let mut rng = SplitMix64::new(SEED ^ 0xA2);
    for degree in [1_usize, 3, 5] {
        for n_ctrl in [degree + 1, degree + 4, degree + 12, 64] {
            let knots = clamped_knots(degree, n_ctrl);
            let last = n_ctrl - 1;
            let samples: Vec<(f64, usize)> = (0..A2_CALLS)
                .map(|_| {
                    let u = rng.unit();
                    (u, bspline::find_span_core(&knots, degree, last, u))
                })
                .collect();
            let production_ns = best_ns_per_call(A2_CALLS, || {
                let mut acc = 0.0;
                for &(u, span) in &samples {
                    let values = kernel_basis(degree, span, u, &knots);
                    acc += values.iter().take(degree + 1).sum::<f64>();
                }
                acc
            });
            let recursive_ns = best_ns_per_call(A2_CALLS, || {
                let mut acc = 0.0;
                for &(u, span) in &samples {
                    let values = recursive_basis_window(span, degree, u, &knots, n_ctrl);
                    acc += values.iter().take(degree + 1).sum::<f64>();
                }
                acc
            });
            let heap_ns = best_ns_per_call(A2_CALLS, || {
                let mut acc = 0.0;
                for &(u, span) in &samples {
                    let values = runtime_basis(span, u, degree, &knots);
                    acc += values.iter().sum::<f64>();
                }
                acc
            });
            let speedup_recursive = recursive_ns / production_ns;
            let speedup_heap = heap_ns / production_ns;
            println!(
                "A2 degree={degree} n_ctrl={n_ctrl} a2_ns={production_ns:.3} recursive_ns={recursive_ns:.3} heap_runtime_ns={heap_ns:.3} speedup_vs_recursive={speedup_recursive:.2} speedup_vs_heap={speedup_heap:.2}"
            );
        }
    }
}

fn recursive_basis_deriv(
    i: usize,
    degree: usize,
    order: usize,
    u: f64,
    knots: &[f64],
    n_ctrl: usize,
) -> f64 {
    if i >= n_ctrl || order > degree {
        return 0.0;
    }
    if order == 0 {
        return recursive_basis(i, degree, u, knots, n_ctrl);
    }
    if degree == 0 {
        return 0.0;
    }
    let factor = small_f64(degree);
    let mut sum = 0.0;
    let d1 = knots[i + degree] - knots[i];
    if d1 != 0.0 {
        sum += factor / d1 * recursive_basis_deriv(i, degree - 1, order - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + degree + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum -= factor / d2 * recursive_basis_deriv(i + 1, degree - 1, order - 1, u, knots, n_ctrl);
    }
    sum
}

fn recursive_deriv_window(
    span: usize,
    degree: usize,
    order: usize,
    u: f64,
    knots: &[f64],
    n_ctrl: usize,
) -> [f64; bspline::MAX_BASIS] {
    let start = span.saturating_sub(degree);
    let mut out = [0.0; bspline::MAX_BASIS];
    for r in 0..=degree {
        if let Some(slot) = out.get_mut(r) {
            *slot = recursive_basis_deriv(start + r, degree, order, u, knots, n_ctrl);
        }
    }
    out
}

fn recursive_curve_deriv(
    ctrl: &[[f64; 3]],
    degree: usize,
    knots: &[f64],
    u: f64,
    order: usize,
) -> [f64; 3] {
    let n_ctrl = ctrl.len();
    if n_ctrl == 0 {
        return [0.0; 3];
    }
    let last = n_ctrl - 1;
    let span = bspline::find_span_core(knots, degree, last, u);
    let start = span.saturating_sub(degree);
    let mut out = [0.0; 3];
    for r in 0..=degree {
        let index = start + r;
        let weight = recursive_basis_deriv(index, degree, order, u, knots, n_ctrl);
        if let Some(&cp) = ctrl.get(index) {
            for (slot, &coord) in out.iter_mut().zip(cp.iter()) {
                *slot += weight * coord;
            }
        }
    }
    out
}

fn finite_difference_curve(curve: &bspline::BSplineCurve, u: f64, order: usize) -> [f64; 3] {
    let h = DERIV_STEP;
    let (plus, minus) = if order == 1 {
        (
            bspline::eval_curve(curve, u + h).unwrap_or([0.0; 3]),
            bspline::eval_curve(curve, u - h).unwrap_or([0.0; 3]),
        )
    } else {
        (
            bspline::eval_curve_derivs(curve, u + h, 1).map_or([0.0; 3], |d| d.ders[1]),
            bspline::eval_curve_derivs(curve, u - h, 1).map_or([0.0; 3], |d| d.ders[1]),
        )
    };
    let mut out = [0.0; 3];
    for ((slot, &p), &m) in out.iter_mut().zip(plus.iter()).zip(minus.iter()) {
        *slot = (p - m) / (2.0 * h);
    }
    out
}

fn curve_case(
    degree: usize,
    n_ctrl: usize,
    rng: &mut SplitMix64,
) -> Result<bspline::BSplineCurve, Box<dyn Error>> {
    let knots = clamped_knots(degree, n_ctrl);
    let ctrl: Vec<[f64; 3]> = (0..n_ctrl).map(|_| rng.point(2.0)).collect();
    Ok(bspline::BSplineCurve::new(degree, knots, ctrl)?)
}

fn bench_a3_curves() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED ^ 0xA3);
    let margin = 2.0 * DERIV_STEP;
    for degree in [1_usize, 3, 5] {
        for n_ctrl in [degree + 1, degree + 4, degree + 12] {
            let curve = curve_case(degree, n_ctrl, &mut rng)?;
            let params: Vec<f64> = (0..A3_CALLS)
                .map(|_| rng.range(margin, 1.0 - margin))
                .collect();
            for order in [1_usize, 2] {
                let production_ns = best_ns_per_call(A3_CALLS, || {
                    let mut acc = 0.0;
                    for &u in &params {
                        let value = bspline::eval_curve_derivs(&curve, u, order)
                            .map_or([0.0; 3], |d| d.ders[order]);
                        acc += point_sum(value);
                    }
                    acc
                });
                let recursive_ns = best_ns_per_call(A3_CALLS, || {
                    let mut acc = 0.0;
                    for &u in &params {
                        let value =
                            recursive_curve_deriv(curve.ctrl(), degree, curve.knots(), u, order);
                        acc += point_sum(value);
                    }
                    acc
                });
                let finite_ns = best_ns_per_call(A3_CALLS, || {
                    let mut acc = 0.0;
                    for &u in &params {
                        acc += point_sum(finite_difference_curve(&curve, u, order));
                    }
                    acc
                });
                let speedup_recursive = recursive_ns / production_ns;
                let speedup_finite = finite_ns / production_ns;
                println!(
                    "A3 curve degree={degree} n_ctrl={n_ctrl} order={order} a3_ns={production_ns:.3} recursive_ns={recursive_ns:.3} fd_ns={finite_ns:.3} speedup_vs_recursive={speedup_recursive:.2} speedup_vs_fd={speedup_finite:.2}"
                );
            }
        }
    }
    Ok(())
}

fn spike_patch(rng: &mut SplitMix64) -> Result<bspline::BSplineSurface, Box<dyn Error>> {
    let knots_u = vec![0.0, 0.0, 0.0, 0.0, 0.3, 0.3, 0.7, 1.0, 1.0, 1.0, 1.0];
    let knots_v = vec![0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.75, 1.0, 1.0, 1.0, 1.0];
    let ctrl: Vec<[f64; 3]> = (0..49).map(|_| rng.point(2.0)).collect();
    let grid = bspline::ControlGrid::new(7, 7, ctrl)?;
    Ok(bspline::BSplineSurface::new(3, 3, knots_u, knots_v, grid)?)
}

fn recursive_surface_point(surface: &bspline::BSplineSurface, u: f64, v: f64) -> [f64; 3] {
    let deg_u = surface.deg_u();
    let deg_v = surface.deg_v();
    let knots_u = surface.knots_u();
    let knots_v = surface.knots_v();
    let rows = surface.ctrl().rows();
    let cols = surface.ctrl().cols();
    let points = surface.ctrl().points();
    let span_u = bspline::find_span_core(knots_u, deg_u, rows - 1, u);
    let span_v = bspline::find_span_core(knots_v, deg_v, cols - 1, v);
    let start_u = span_u.saturating_sub(deg_u);
    let start_v = span_v.saturating_sub(deg_v);
    let basis_u = recursive_basis_window(span_u, deg_u, u, knots_u, rows);
    let basis_v = recursive_basis_window(span_v, deg_v, v, knots_v, cols);
    let mut out = [0.0; 3];
    for r in 0..=deg_u {
        let u_weight = basis_u.get(r).copied().unwrap_or(0.0);
        for s in 0..=deg_v {
            let v_weight = basis_v.get(s).copied().unwrap_or(0.0);
            let index = (start_u + r) * cols + start_v + s;
            if let Some(&cp) = points.get(index) {
                let weight = u_weight * v_weight;
                for (slot, &coord) in out.iter_mut().zip(cp.iter()) {
                    *slot += weight * coord;
                }
            }
        }
    }
    out
}

fn recursive_surface_derivs(
    surface: &bspline::BSplineSurface,
    u: f64,
    v: f64,
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let deg_u = surface.deg_u();
    let deg_v = surface.deg_v();
    let knots_u = surface.knots_u();
    let knots_v = surface.knots_v();
    let rows = surface.ctrl().rows();
    let cols = surface.ctrl().cols();
    let points = surface.ctrl().points();
    let span_u = bspline::find_span_core(knots_u, deg_u, rows - 1, u);
    let span_v = bspline::find_span_core(knots_v, deg_v, cols - 1, v);
    let start_u = span_u.saturating_sub(deg_u);
    let start_v = span_v.saturating_sub(deg_v);
    let u0 = recursive_deriv_window(span_u, deg_u, 0, u, knots_u, rows);
    let u1 = recursive_deriv_window(span_u, deg_u, 1, u, knots_u, rows);
    let v0 = recursive_deriv_window(span_v, deg_v, 0, v, knots_v, cols);
    let v1 = recursive_deriv_window(span_v, deg_v, 1, v, knots_v, cols);
    let mut point = [0.0; 3];
    let mut du = [0.0; 3];
    let mut dv = [0.0; 3];
    for r in 0..=deg_u {
        let bu0 = u0.get(r).copied().unwrap_or(0.0);
        let bu1 = u1.get(r).copied().unwrap_or(0.0);
        for s in 0..=deg_v {
            let bv0 = v0.get(s).copied().unwrap_or(0.0);
            let bv1 = v1.get(s).copied().unwrap_or(0.0);
            let index = (start_u + r) * cols + start_v + s;
            if let Some(&cp) = points.get(index) {
                let blend = bu0 * bv0;
                let du_term = bu1 * bv0;
                let dv_scale = bu0 * bv1;
                for (slot, &coord) in point.iter_mut().zip(cp.iter()) {
                    *slot += blend * coord;
                }
                for (slot, &coord) in du.iter_mut().zip(cp.iter()) {
                    *slot += du_term * coord;
                }
                for (slot, &coord) in dv.iter_mut().zip(cp.iter()) {
                    *slot += dv_scale * coord;
                }
            }
        }
    }
    (point, du, dv)
}

fn finite_difference_surface(
    surface: &bspline::BSplineSurface,
    u: f64,
    v: f64,
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let h = DERIV_STEP;
    let point = bspline::eval_surface(surface, u, v).unwrap_or([0.0; 3]);
    let u_plus = bspline::eval_surface(surface, u + h, v).unwrap_or([0.0; 3]);
    let u_minus = bspline::eval_surface(surface, u - h, v).unwrap_or([0.0; 3]);
    let v_plus = bspline::eval_surface(surface, u, v + h).unwrap_or([0.0; 3]);
    let v_minus = bspline::eval_surface(surface, u, v - h).unwrap_or([0.0; 3]);
    let mut du = [0.0; 3];
    let mut dv = [0.0; 3];
    for axis in 0..3 {
        du[axis] = (u_plus[axis] - u_minus[axis]) / (2.0 * h);
        dv[axis] = (v_plus[axis] - v_minus[axis]) / (2.0 * h);
    }
    (point, du, dv)
}

fn bench_a3_patch() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED ^ 0xB3);
    let surface = spike_patch(&mut rng)?;
    let margin = 2.0 * DERIV_STEP;
    let params: Vec<(f64, f64)> = (0..A3_CALLS)
        .map(|_| {
            (
                rng.range(margin, 1.0 - margin),
                rng.range(margin, 1.0 - margin),
            )
        })
        .collect();
    let production_ns = best_ns_per_call(A3_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &params {
            let value = bspline::eval_surface_first_derivs(&surface, u, v)
                .map_or(0.0, |d| deriv_sum(d.point, d.du, d.dv));
            acc += value;
        }
        acc
    });
    let recursive_ns = best_ns_per_call(A3_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &params {
            let (point, du, dv) = recursive_surface_derivs(&surface, u, v);
            acc += deriv_sum(point, du, dv);
        }
        acc
    });
    let finite_ns = best_ns_per_call(A3_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &params {
            let (point, du, dv) = finite_difference_surface(&surface, u, v);
            acc += deriv_sum(point, du, dv);
        }
        acc
    });
    let speedup_recursive = recursive_ns / production_ns;
    let speedup_finite = finite_ns / production_ns;
    println!(
        "A3 patch7x7 degree=3 order=1 a3_ns={production_ns:.3} recursive_ns={recursive_ns:.3} fd_ns={finite_ns:.3} speedup_vs_recursive={speedup_recursive:.2} speedup_vs_fd={speedup_finite:.2}"
    );
    Ok(())
}

fn de_boor_curve(ctrl: &[[f64; 3]], degree: usize, knots: &[f64], u: f64) -> [f64; 3] {
    let n_ctrl = ctrl.len();
    if n_ctrl == 0 {
        return [0.0; 3];
    }
    let last = n_ctrl - 1;
    let span = bspline::find_span_core(knots, degree, last, u);
    let start = span.saturating_sub(degree);
    let mut d = [[0.0; 3]; bspline::MAX_BASIS];
    for (j, slot) in d.iter_mut().enumerate().take(degree + 1) {
        *slot = ctrl.get(start + j).copied().unwrap_or([0.0; 3]);
    }
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let denom = knots[span + 1 + j - r] - knots[span - degree + j];
            let alpha = if denom == 0.0 {
                0.0
            } else {
                (u - knots[span - degree + j]) / denom
            };
            let left = d[j - 1];
            let right = d[j];
            let mut next = [0.0; 3];
            for ((slot, &l), &next_coord) in next.iter_mut().zip(left.iter()).zip(right.iter()) {
                *slot = (1.0 - alpha) * l + alpha * next_coord;
            }
            d[j] = next;
        }
    }
    d[degree]
}

fn recursive_curve_point(ctrl: &[[f64; 3]], degree: usize, knots: &[f64], u: f64) -> [f64; 3] {
    let n_ctrl = ctrl.len();
    if n_ctrl == 0 {
        return [0.0; 3];
    }
    let last = n_ctrl - 1;
    let span = bspline::find_span_core(knots, degree, last, u);
    let start = span.saturating_sub(degree);
    let basis = recursive_basis_window(span, degree, u, knots, n_ctrl);
    let mut out = [0.0; 3];
    for r in 0..=degree {
        let weight = basis.get(r).copied().unwrap_or(0.0);
        if let Some(&cp) = ctrl.get(start + r) {
            for (slot, &coord) in out.iter_mut().zip(cp.iter()) {
                *slot += weight * coord;
            }
        }
    }
    out
}

fn bench_a4_curves() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED ^ 0xA4);
    for degree in [1_usize, 3, 5] {
        for n_ctrl in [degree + 1, degree + 4, degree + 12] {
            let curve = curve_case(degree, n_ctrl, &mut rng)?;
            let params: Vec<f64> = (0..A4_POINT_CALLS).map(|_| rng.unit()).collect();
            let production_ns = best_ns_per_call(A4_POINT_CALLS, || {
                let mut acc = 0.0;
                for &u in &params {
                    acc += point_sum(bspline::eval_curve(&curve, u).unwrap_or([0.0; 3]));
                }
                acc
            });
            let deboor_ns = best_ns_per_call(A4_POINT_CALLS, || {
                let mut acc = 0.0;
                for &u in &params {
                    acc += point_sum(de_boor_curve(curve.ctrl(), degree, curve.knots(), u));
                }
                acc
            });
            let recursive_ns = best_ns_per_call(A4_POINT_CALLS, || {
                let mut acc = 0.0;
                for &u in &params {
                    acc += point_sum(recursive_curve_point(
                        curve.ctrl(),
                        degree,
                        curve.knots(),
                        u,
                    ));
                }
                acc
            });
            let speedup_deboor = deboor_ns / production_ns;
            let speedup_recursive = recursive_ns / production_ns;
            println!(
                "A4 curve degree={degree} n_ctrl={n_ctrl} a4_ns={production_ns:.3} deboor_ns={deboor_ns:.3} recursive_ns={recursive_ns:.3} speedup_vs_deboor={speedup_deboor:.2} speedup_vs_recursive={speedup_recursive:.2}"
            );
        }
    }
    Ok(())
}

fn de_boor_surface(surface: &bspline::BSplineSurface, u: f64, v: f64) -> [f64; 3] {
    let deg_u = surface.deg_u();
    let deg_v = surface.deg_v();
    let knots_u = surface.knots_u();
    let knots_v = surface.knots_v();
    let rows = surface.ctrl().rows();
    let cols = surface.ctrl().cols();
    let points = surface.ctrl().points();
    let mut row_points = [[0.0; 3]; MAX_GRID];
    for (row_index, slot) in row_points.iter_mut().enumerate().take(rows.min(MAX_GRID)) {
        let row_start = row_index * cols;
        if let Some(row) = points.get(row_start..row_start + cols) {
            *slot = de_boor_curve(row, deg_v, knots_v, v);
        }
    }
    let count = rows.min(MAX_GRID);
    de_boor_curve(&row_points[..count], deg_u, knots_u, u)
}

fn surface_case(
    deg_u: usize,
    deg_v: usize,
    nu: usize,
    nv: usize,
    rng: &mut SplitMix64,
) -> Result<bspline::BSplineSurface, Box<dyn Error>> {
    let knots_u = clamped_knots(deg_u, nu);
    let knots_v = clamped_knots(deg_v, nv);
    let ctrl: Vec<[f64; 3]> = (0..nu * nv).map(|_| rng.point(2.0)).collect();
    let grid = bspline::ControlGrid::new(nu, nv, ctrl)?;
    Ok(bspline::BSplineSurface::new(
        deg_u, deg_v, knots_u, knots_v, grid,
    )?)
}

fn bench_surface_case(
    surface: &bspline::BSplineSurface,
    nu: usize,
    nv: usize,
    rng: &mut SplitMix64,
) {
    let deg_u = surface.deg_u();
    let deg_v = surface.deg_v();
    let point_params: Vec<(f64, f64)> = (0..A4_POINT_CALLS)
        .map(|_| (rng.unit(), rng.unit()))
        .collect();
    let margin = 2.0 * DERIV_STEP;
    let deriv_params: Vec<(f64, f64)> = (0..A4_DERIV_CALLS)
        .map(|_| {
            (
                rng.range(margin, 1.0 - margin),
                rng.range(margin, 1.0 - margin),
            )
        })
        .collect();
    let production_point_ns = best_ns_per_call(A4_POINT_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &point_params {
            acc += point_sum(bspline::eval_surface(surface, u, v).unwrap_or([0.0; 3]));
        }
        acc
    });
    let deboor_point_ns = best_ns_per_call(A4_POINT_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &point_params {
            acc += point_sum(de_boor_surface(surface, u, v));
        }
        acc
    });
    let recursive_point_ns = best_ns_per_call(A4_POINT_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &point_params {
            acc += point_sum(recursive_surface_point(surface, u, v));
        }
        acc
    });
    let production_deriv_ns = best_ns_per_call(A4_DERIV_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &deriv_params {
            let value = bspline::eval_surface_first_derivs(surface, u, v)
                .map_or(0.0, |d| deriv_sum(d.point, d.du, d.dv));
            acc += value;
        }
        acc
    });
    let recursive_deriv_ns = best_ns_per_call(A4_DERIV_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &deriv_params {
            let (point, du, dv) = recursive_surface_derivs(surface, u, v);
            acc += deriv_sum(point, du, dv);
        }
        acc
    });
    let finite_deriv_ns = best_ns_per_call(A4_DERIV_CALLS, || {
        let mut acc = 0.0;
        for &(u, v) in &deriv_params {
            let (point, du, dv) = finite_difference_surface(surface, u, v);
            acc += deriv_sum(point, du, dv);
        }
        acc
    });
    let speedup_deboor = deboor_point_ns / production_point_ns;
    let speedup_point_recursive = recursive_point_ns / production_point_ns;
    let speedup_deriv_recursive = recursive_deriv_ns / production_deriv_ns;
    let speedup_deriv_finite = finite_deriv_ns / production_deriv_ns;
    println!(
        "A4 surface deg_u={deg_u} deg_v={deg_v} grid={nu}x{nv} point_a4_ns={production_point_ns:.3} point_deboor_ns={deboor_point_ns:.3} point_recursive_ns={recursive_point_ns:.3} deriv_a4_ns={production_deriv_ns:.3} deriv_recursive_ns={recursive_deriv_ns:.3} deriv_fd_ns={finite_deriv_ns:.3} speedup_deboor={speedup_deboor:.2} speedup_point_recursive={speedup_point_recursive:.2} speedup_deriv_recursive={speedup_deriv_recursive:.2} speedup_deriv_fd={speedup_deriv_finite:.2}"
    );
}

fn bench_a4_surfaces() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED ^ 0xB4);
    for (deg_u, deg_v) in [(1_usize, 1_usize), (3, 3), (5, 5)] {
        for (nu, nv) in [(deg_u + 1, deg_v + 1), (7, 7), (MAX_GRID, MAX_GRID)] {
            let surface = surface_case(deg_u, deg_v, nu, nv, &mut rng)?;
            bench_surface_case(&surface, nu, nv, &mut rng);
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
    let errors = [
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
    for error in errors {
        let _ = format!("{error}");
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    sanity_check()?;
    bench_a1();
    bench_a2();
    bench_a3_curves()?;
    bench_a3_patch()?;
    bench_a4_curves()?;
    bench_a4_surfaces()?;
    Ok(())
}
