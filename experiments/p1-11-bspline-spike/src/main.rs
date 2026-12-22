// SPDX-License-Identifier: Apache-2.0
//! D-020 feasibility spike: custom B-spline core versus curvo and truck-geometry.
//!
//! Standalone, dev-only experiment. It is not a workspace member and is never
//! shipped. It fits one clamped bicubic tensor-product patch with repeated
//! interior knots, then evaluates the same fitted patch with:
//!   * the custom prototype (A1 span search, A2 basis, A3 derivatives, A4 eval),
//!   * curvo 0.4.0 `NurbsSurface3D` (feature `curvo-dep`),
//!   * truck-geometry 0.5.0 `BSplineSurface<Point3>` (feature `truck-dep`),
//! and compares positions and first derivatives against an independent slow
//! recursive Cox-de Boor / de Boor oracle.
//!
//! Build variants (used for the clean release build-time evidence):
//!   cargo run --release --no-default-features
//!   cargo run --release --no-default-features --features curvo-dep
//!   cargo run --release --no-default-features --features truck-dep
//!   cargo run --release

use std::f64::consts::PI;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

#[cfg(feature = "curvo-dep")]
use curvo::prelude::*;
#[cfg(feature = "curvo-dep")]
use nalgebra::Point4;
#[cfg(feature = "truck-dep")]
use truck_geometry::prelude::{
    BSplineSurface, KnotVec, ParametricSurface, Point3 as TruckPoint3,
};

const MAX_DEG: usize = 5;
const MAX_N: usize = MAX_DEG + 1;
type P3 = [f64; 3];

const SEED: u64 = 20261214;

// ---------------------------------------------------------------------------
// Small vector helpers
// ---------------------------------------------------------------------------

fn add3(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale3(a: P3, s: f64) -> P3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn norm3(a: P3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn max_abs_diff3(a: P3, b: P3) -> f64 {
    let d = sub3(a, b);
    d[0].abs().max(d[1].abs()).max(d[2].abs())
}

// ---------------------------------------------------------------------------
// Seeded SplitMix64 generator (no external dependency)
// ---------------------------------------------------------------------------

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

    /// Uniform in [0, 1).
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }
}

// ---------------------------------------------------------------------------
// Custom prototype core: A1 span search, A2 BasisFuns, A3 DersBasisFuns, A4 eval
// ---------------------------------------------------------------------------

/// Algorithm A2.1: find the knot span index for parameter `u`.
/// `n` is the last control-point index (`n_ctrl - 1`), `knots.len() == n + p + 2`.
fn find_span(n: usize, p: usize, u: f64, knots: &[f64]) -> usize {
    if u >= knots[n + 1] {
        return n;
    }
    if u <= knots[p] {
        return p;
    }
    let mut low = p;
    let mut high = n + 1;
    let mut mid = (low + high) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
    }
    mid
}

/// Algorithm A2.2: the `p + 1` nonzero degree-`p` basis functions at `u`
/// in `span`, returned in indices `0..=p` corresponding to control points
/// `span - p ..= span`.
fn basis_funs(span: usize, u: f64, p: usize, knots: &[f64]) -> [f64; MAX_N] {
    let mut n = [0.0f64; MAX_N];
    let mut left = [0.0f64; MAX_N];
    let mut right = [0.0f64; MAX_N];
    n[0] = 1.0;
    for j in 1..=p {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let denom = right[r + 1] + left[j - r];
            let temp = if denom != 0.0 { n[r] / denom } else { 0.0 };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

/// Algorithm A2.3: basis functions and derivatives up to order `n_deriv`
/// (`n_deriv <= p`) at `u` in `span`. Row `k` holds the `k`-th derivative
/// for the `p + 1` basis functions.
fn ders_basis_funs(
    span: usize,
    u: f64,
    p: usize,
    n_deriv: usize,
    knots: &[f64],
) -> [[f64; MAX_N]; MAX_N] {
    let mut ndu = [[0.0f64; MAX_N]; MAX_N];
    let mut left = [0.0f64; MAX_N];
    let mut right = [0.0f64; MAX_N];
    let mut ders = [[0.0f64; MAX_N]; MAX_N];
    ndu[0][0] = 1.0;
    for j in 1..=p {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = if ndu[j][r] != 0.0 {
                ndu[r][j - 1] / ndu[j][r]
            } else {
                0.0
            };
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    for j in 0..=p {
        ders[0][j] = ndu[j][p];
    }
    for r in 0..=p {
        let mut a = [[0.0f64; MAX_N]; 2];
        let mut s1 = 0usize;
        let mut s2 = 1usize;
        a[0][0] = 1.0;
        for k in 1..=n_deriv {
            let mut d = 0.0;
            let rk_i = r as isize - k as isize;
            let pk_i = p as isize - k as isize;
            let pk = pk_i as usize;
            if r >= k {
                let rk = rk_i as usize;
                a[s2][0] = a[s1][0] / ndu[pk + 1][rk];
                d = a[s2][0] * ndu[rk][pk];
            }
            let j1: isize = if rk_i >= -1 { 1 } else { -rk_i };
            let j2: isize = if (r as isize) - 1 <= pk_i {
                (k as isize) - 1
            } else {
                (p - r) as isize
            };
            let mut j = j1;
            while j <= j2 {
                let ju = j as usize;
                let col = (rk_i + j as isize) as usize;
                let denom = ndu[pk + 1][col];
                a[s2][ju] = if denom != 0.0 {
                    (a[s1][ju] - a[s1][ju - 1]) / denom
                } else {
                    0.0
                };
                d += a[s2][ju] * ndu[col][pk];
                j += 1;
            }
            if r <= pk {
                let denom = ndu[pk + 1][r];
                a[s2][k] = if denom != 0.0 {
                    -a[s1][k - 1] / denom
                } else {
                    0.0
                };
                d += a[s2][k] * ndu[r][pk];
            }
            ders[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut factor = p;
    for k in 1..=n_deriv {
        for j in 0..=p {
            ders[k][j] *= factor as f64;
        }
        factor *= p - k;
    }
    ders
}

/// Custom prototype surface: nondecreasing knots, control grid
/// `ctrl[u_index][v_index]`, degrees up to `MAX_DEG`.
struct CustomSurface {
    deg_u: usize,
    deg_v: usize,
    knots_u: Vec<f64>,
    knots_v: Vec<f64>,
    ctrl: Vec<Vec<P3>>,
}

impl CustomSurface {
    /// Position via A1 + A2 only, no heap allocation.
    fn point(&self, u: f64, v: f64) -> P3 {
        let nu = self.ctrl.len();
        let nv = self.ctrl[0].len();
        let span_u = find_span(nu - 1, self.deg_u, u, &self.knots_u);
        let span_v = find_span(nv - 1, self.deg_v, v, &self.knots_v);
        let bu = basis_funs(span_u, u, self.deg_u, &self.knots_u);
        let bv = basis_funs(span_v, v, self.deg_v, &self.knots_v);
        let mut p = [0.0f64; 3];
        for r in 0..=self.deg_u {
            let iu = span_u - self.deg_u + r;
            for s in 0..=self.deg_v {
                let iv = span_v - self.deg_v + s;
                let cp = self.ctrl[iu][iv];
                let b = bu[r] * bv[s];
                for c in 0..3 {
                    p[c] += b * cp[c];
                }
            }
        }
        p
    }

    /// Position, dS/du and dS/dv via A1 + A3, no heap allocation.
    fn eval(&self, u: f64, v: f64) -> (P3, P3, P3) {
        let nu = self.ctrl.len();
        let nv = self.ctrl[0].len();
        let span_u = find_span(nu - 1, self.deg_u, u, &self.knots_u);
        let span_v = find_span(nv - 1, self.deg_v, v, &self.knots_v);
        let bu = ders_basis_funs(span_u, u, self.deg_u, 1, &self.knots_u);
        let bv = ders_basis_funs(span_v, v, self.deg_v, 1, &self.knots_v);
        let mut p = [0.0f64; 3];
        let mut du = [0.0f64; 3];
        let mut dv = [0.0f64; 3];
        for r in 0..=self.deg_u {
            let iu = span_u - self.deg_u + r;
            for s in 0..=self.deg_v {
                let iv = span_v - self.deg_v + s;
                let cp = self.ctrl[iu][iv];
                let b = bu[0][r] * bv[0][s];
                let bu_d = bu[1][r] * bv[0][s];
                let bv_d = bu[0][r] * bv[1][s];
                for c in 0..3 {
                    p[c] += b * cp[c];
                    du[c] += bu_d * cp[c];
                    dv[c] += bv_d * cp[c];
                }
            }
        }
        (p, du, dv)
    }
}

// ---------------------------------------------------------------------------
// Independent slow oracle: recursive Cox-de Boor basis, its derivative, and
// de Boor point recursion (tensor-product curve de Boor).
// ---------------------------------------------------------------------------

/// Recursive Cox-de Boor basis `N_{i,p}(u)` with right-open convention and
/// the last basis equal to 1 at the upper domain end `knots[n_ctrl]`.
fn oracle_basis(i: usize, p: usize, u: f64, knots: &[f64], n_ctrl: usize) -> f64 {
    if i >= n_ctrl {
        return 0.0;
    }
    if p == 0 {
        if i + 1 == n_ctrl && u >= knots[n_ctrl] {
            return 1.0;
        }
        if knots[i] <= u && u < knots[i + 1] {
            return 1.0;
        }
        return 0.0;
    }
    let mut sum = 0.0;
    let d1 = knots[i + p] - knots[i];
    if d1 != 0.0 {
        sum += (u - knots[i]) / d1 * oracle_basis(i, p - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + p + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum += (knots[i + p + 1] - u) / d2 * oracle_basis(i + 1, p - 1, u, knots, n_ctrl);
    }
    sum
}

/// Recursive derivative of the Cox-de Boor basis:
/// `N'_{i,p} = p/(t_{i+p}-t_i) N_{i,p-1} - p/(t_{i+p+1}-t_{i+1}) N_{i+1,p-1}`.
fn oracle_basis_deriv(i: usize, p: usize, u: f64, knots: &[f64], n_ctrl: usize) -> f64 {
    if p == 0 || i >= n_ctrl {
        return 0.0;
    }
    let mut sum = 0.0;
    let d1 = knots[i + p] - knots[i];
    if d1 != 0.0 {
        sum += (p as f64) / d1 * oracle_basis(i, p - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + p + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum -= (p as f64) / d2 * oracle_basis(i + 1, p - 1, u, knots, n_ctrl);
    }
    sum
}

/// Independent linear span search for de Boor (not the A2.1 binary search).
fn de_boor_span(n_ctrl: usize, p: usize, u: f64, knots: &[f64]) -> usize {
    let n = n_ctrl - 1;
    if u >= knots[n + 1] {
        return n;
    }
    for k in p..=n {
        if knots[k] <= u && u < knots[k + 1] {
            return k;
        }
    }
    n
}

/// Standard de Boor curve point recursion (allocates a small Vec per call).
fn de_boor_curve(ctrl: &[P3], p: usize, knots: &[f64], u: f64) -> P3 {
    let n_ctrl = ctrl.len();
    let k = de_boor_span(n_ctrl, p, u, knots);
    let mut d: Vec<P3> = (0..=p).map(|j| ctrl[k - p + j]).collect();
    for r in 1..=p {
        for j in (r..=p).rev() {
            let denom = knots[k + 1 + j - r] - knots[k - p + j];
            let alpha = if denom != 0.0 {
                (u - knots[k - p + j]) / denom
            } else {
                0.0
            };
            let mut next = [0.0f64; 3];
            for c in 0..3 {
                next[c] = (1.0 - alpha) * d[j - 1][c] + alpha * d[j][c];
            }
            d[j] = next;
        }
    }
    d[p]
}

/// Tensor-product de Boor point: de Boor in v on every control row, then in u.
fn oracle_surface_point(
    ctrl: &[Vec<P3>],
    deg_u: usize,
    deg_v: usize,
    knots_u: &[f64],
    knots_v: &[f64],
    u: f64,
    v: f64,
) -> P3 {
    let nu = ctrl.len();
    let row_at_v: Vec<P3> = (0..nu)
        .map(|i| de_boor_curve(&ctrl[i], deg_v, knots_v, v))
        .collect();
    de_boor_curve(&row_at_v, deg_u, knots_u, u)
}

/// Slow oracle position and first derivatives from recursive Cox-de Boor basis
/// and its recursive derivative (no de Boor reuse, no A2/A3 algorithms).
fn oracle_surface_derivs(
    ctrl: &[Vec<P3>],
    deg_u: usize,
    deg_v: usize,
    knots_u: &[f64],
    knots_v: &[f64],
    u: f64,
    v: f64,
) -> (P3, P3, P3) {
    let nu = ctrl.len();
    let nv = ctrl[0].len();
    let mut bu = vec![0.0f64; nu];
    let mut dbu = vec![0.0f64; nu];
    for i in 0..nu {
        bu[i] = oracle_basis(i, deg_u, u, knots_u, nu);
        dbu[i] = oracle_basis_deriv(i, deg_u, u, knots_u, nu);
    }
    let mut bv = vec![0.0f64; nv];
    let mut dbv = vec![0.0f64; nv];
    for j in 0..nv {
        bv[j] = oracle_basis(j, deg_v, v, knots_v, nv);
        dbv[j] = oracle_basis_deriv(j, deg_v, v, knots_v, nv);
    }
    let mut p = [0.0f64; 3];
    let mut du = [0.0f64; 3];
    let mut dv = [0.0f64; 3];
    for i in 0..nu {
        for j in 0..nv {
            let cp = ctrl[i][j];
            for c in 0..3 {
                p[c] += bu[i] * bv[j] * cp[c];
                du[c] += dbu[i] * bv[j] * cp[c];
                dv[c] += bu[i] * dbv[j] * cp[c];
            }
        }
    }
    (p, du, dv)
}

// ---------------------------------------------------------------------------
// Small banded Cholesky solver for the fixed-boundary separable least-squares fit
// ---------------------------------------------------------------------------

struct BandedCholesky {
    n: usize,
    bw: usize,
    l: Vec<f64>,
}

impl BandedCholesky {
    fn factor(a: &[Vec<f64>], bw: usize) -> Result<Self, String> {
        let n = a.len();
        if n == 0 || a.iter().any(|row| row.len() != n) {
            return Err("empty or ragged matrix".to_string());
        }
        let stride = bw + 1;
        let mut l = vec![0.0f64; n * stride];
        for i in 0..n {
            let j_start = i.saturating_sub(bw);
            for j in j_start..=i {
                let mut sum = a[i][j];
                let k_start = i.saturating_sub(bw);
                for k in k_start..j {
                    sum -= l[i * stride + (i - k)] * l[j * stride + (j - k)];
                }
                if i == j {
                    if !(sum > 0.0) || !sum.is_finite() {
                        return Err(format!("matrix is not SPD at pivot {i}: {sum}"));
                    }
                    l[i * stride] = sum.sqrt();
                } else {
                    let ljj = l[j * stride];
                    l[i * stride + (i - j)] = sum / ljj;
                }
            }
        }
        Ok(Self { n, bw, l })
    }

    fn solve(&self, b: &mut [f64]) -> Result<(), String> {
        if b.len() != self.n {
            return Err("right-hand side length mismatch".to_string());
        }
        let stride = self.bw + 1;
        for i in 0..self.n {
            let mut sum = b[i];
            let k_start = i.saturating_sub(self.bw);
            for k in k_start..i {
                sum -= self.l[i * stride + (i - k)] * b[k];
            }
            b[i] = sum / self.l[i * stride];
        }
        for i in (0..self.n).rev() {
            let mut sum = b[i];
            let k_end = (i + self.bw).min(self.n - 1);
            for k in (i + 1)..=k_end {
                sum -= self.l[k * stride + (k - i)] * b[k];
            }
            b[i] = sum / self.l[i * stride];
        }
        Ok(())
    }

    fn diag_ratio(&self) -> f64 {
        let stride = self.bw + 1;
        let mut min_diag = f64::INFINITY;
        let mut max_diag = 0.0f64;
        for i in 0..self.n {
            let d = self.l[i * stride];
            min_diag = min_diag.min(d);
            max_diag = max_diag.max(d);
        }
        max_diag / min_diag
    }
}

/// Full `n_samples x n_ctrl` basis matrix for one parameter direction, built
/// from the A2 basis functions.
fn basis_matrix(params: &[f64], n_ctrl: usize, p: usize, knots: &[f64]) -> Vec<Vec<f64>> {
    params
        .iter()
        .map(|&u| {
            let span = find_span(n_ctrl - 1, p, u, knots);
            let local = basis_funs(span, u, p, knots);
            let mut row = vec![0.0f64; n_ctrl];
            for r in 0..=p {
                row[span - p + r] = local[r];
            }
            row
        })
        .collect()
}

/// Fit a 1D boundary control row/column with its two end control points fixed.
/// Solves the banded normal equations restricted to the interior control
/// indices `1..n_ctrl - 1` and returns all `n_ctrl` control points.
fn fit_boundary_curve(
    samples: &[P3],
    params: &[f64],
    p: usize,
    knots: &[f64],
    n_ctrl: usize,
    fixed_first: P3,
    fixed_last: P3,
) -> Result<(Vec<P3>, f64), String> {
    let bfull = basis_matrix(params, n_ctrl, p, knots);
    let m = n_ctrl - 2;
    let mut g = vec![vec![0.0f64; m]; m];
    let mut rhs = vec![[0.0f64; 3]; m];
    for (si, row) in bfull.iter().enumerate() {
        let fixed = add3(scale3(fixed_first, row[0]), scale3(fixed_last, row[n_ctrl - 1]));
        let target = sub3(samples[si], fixed);
        for a in 0..m {
            let ba = row[a + 1];
            if ba == 0.0 {
                continue;
            }
            for b in 0..m {
                g[a][b] += ba * row[b + 1];
            }
            for c in 0..3 {
                rhs[a][c] += ba * target[c];
            }
        }
    }
    let factor = BandedCholesky::factor(&g, p)?;
    let mut ctrl = vec![[0.0f64; 3]; n_ctrl];
    ctrl[0] = fixed_first;
    ctrl[n_ctrl - 1] = fixed_last;
    for c in 0..3 {
        let mut col: Vec<f64> = (0..m).map(|a| rhs[a][c]).collect();
        factor.solve(&mut col)?;
        for a in 0..m {
            ctrl[a + 1][c] = col[a];
        }
    }
    Ok((ctrl, factor.diag_ratio()))
}

// ---------------------------------------------------------------------------
// Seeded target patch, sample grid, and fixed-boundary separable fit
// ---------------------------------------------------------------------------

fn target_surface(u: f64, v: f64) -> P3 {
    let a = 2.0 * PI * u;
    let b = 2.0 * PI * v;
    [
        10.0 * u + 0.6 * b.sin(),
        10.0 * v + 0.4 * a.cos(),
        1.5 * a.sin() * b.cos() + 0.25 * u * v,
    ]
}

struct FittedPatch {
    deg_u: usize,
    deg_v: usize,
    knots_u: Vec<f64>,
    knots_v: Vec<f64>,
    ctrl: Vec<Vec<P3>>,
    sample_max_residual: f64,
    sample_rms_residual: f64,
    gradient_max: f64,
    boundary_max_residual: f64,
    corner_error: f64,
    chol_diag_ratios: [f64; 6],
}

fn fit_patch() -> Result<FittedPatch, String> {
    let deg_u = 3usize;
    let deg_v = 3usize;
    let nu = 7usize;
    let nv = 7usize;
    // Clamped cubic vectors with a repeated interior knot (multiplicity 2).
    let knots_u = vec![0.0, 0.0, 0.0, 0.0, 0.3, 0.3, 0.7, 1.0, 1.0, 1.0, 1.0];
    let knots_v = vec![0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.75, 1.0, 1.0, 1.0, 1.0];
    if knots_u.len() != nu + deg_u + 1 || knots_v.len() != nv + deg_v + 1 {
        return Err("knot vector length mismatch".to_string());
    }

    let grid_n = 41usize;
    let params: Vec<f64> = (0..grid_n)
        .map(|i| (i as f64) / ((grid_n - 1) as f64))
        .collect();
    let mut samples = vec![vec![[0.0f64; 3]; grid_n]; grid_n];
    for (iu, &u) in params.iter().enumerate() {
        for (iv, &v) in params.iter().enumerate() {
            samples[iu][iv] = target_surface(u, v);
        }
    }

    // Four boundary curves, each with both corner control points fixed.
    let q00 = samples[0][0];
    let q10 = samples[grid_n - 1][0];
    let q01 = samples[0][grid_n - 1];
    let q11 = samples[grid_n - 1][grid_n - 1];

    let bottom_samples: Vec<P3> = (0..grid_n).map(|i| samples[i][0]).collect();
    let top_samples: Vec<P3> = (0..grid_n).map(|i| samples[i][grid_n - 1]).collect();
    let left_samples: Vec<P3> = (0..grid_n).map(|j| samples[0][j]).collect();
    let right_samples: Vec<P3> = (0..grid_n).map(|j| samples[grid_n - 1][j]).collect();
    let (bottom, r_bottom) =
        fit_boundary_curve(&bottom_samples, &params, deg_u, &knots_u, nu, q00, q10)?;
    let (top, r_top) =
        fit_boundary_curve(&top_samples, &params, deg_u, &knots_u, nu, q01, q11)?;
    let (left, r_left) =
        fit_boundary_curve(&left_samples, &params, deg_v, &knots_v, nv, q00, q01)?;
    let (right, r_right) =
        fit_boundary_curve(&right_samples, &params, deg_v, &knots_v, nv, q10, q11)?;

    let mut ctrl = vec![vec![[0.0f64; 3]; nv]; nu];
    for i in 0..nu {
        ctrl[i][0] = bottom[i];
        ctrl[i][nv - 1] = top[i];
    }
    for j in 0..nv {
        ctrl[0][j] = left[j];
        ctrl[nu - 1][j] = right[j];
    }
    // Corners must agree bit-for-bit across the four boundary fits.
    ctrl[0][0] = q00;
    ctrl[nu - 1][0] = q10;
    ctrl[0][nv - 1] = q01;
    ctrl[nu - 1][nv - 1] = q11;

    let bu = basis_matrix(&params, nu, deg_u, &knots_u);
    let bv = basis_matrix(&params, nv, deg_v, &knots_v);

    // Separate the sample grid into fixed-boundary contribution and residual.
    let mut residual = vec![vec![[0.0f64; 3]; grid_n]; grid_n];
    for iu in 0..grid_n {
        for iv in 0..grid_n {
            let mut fixed = [0.0f64; 3];
            for a in 0..nu {
                for b in 0..nv {
                    if a == 0 || a == nu - 1 || b == 0 || b == nv - 1 {
                        let w = bu[iu][a] * bv[iv][b];
                        let cp = ctrl[a][b];
                        for c in 0..3 {
                            fixed[c] += w * cp[c];
                        }
                    }
                }
            }
            residual[iu][iv] = sub3(samples[iu][iv], fixed);
        }
    }

    // Interior least-squares normal equations: G_u P G_v = Bu_int^T R Bv_int.
    let mu = nu - 2;
    let mv = nv - 2;
    let mut gu = vec![vec![0.0f64; mu]; mu];
    for iu in 0..grid_n {
        for a in 0..mu {
            for b in 0..mu {
                gu[a][b] += bu[iu][a + 1] * bu[iu][b + 1];
            }
        }
    }
    let mut gv = vec![vec![0.0f64; mv]; mv];
    for iv in 0..grid_n {
        for a in 0..mv {
            for b in 0..mv {
                gv[a][b] += bv[iv][a + 1] * bv[iv][b + 1];
            }
        }
    }
    let mut rhs = vec![vec![[0.0f64; 3]; mv]; mu];
    for iu in 0..grid_n {
        for a in 0..mu {
            let ba = bu[iu][a + 1];
            if ba == 0.0 {
                continue;
            }
            for iv in 0..grid_n {
                for b in 0..mv {
                    let w = ba * bv[iv][b + 1];
                    if w == 0.0 {
                        continue;
                    }
                    let r = residual[iu][iv];
                    for c in 0..3 {
                        rhs[a][b][c] += w * r[c];
                    }
                }
            }
        }
    }
    // Factor once per direction and reuse for every column and coordinate.
    let fu = BandedCholesky::factor(&gu, deg_u)?;
    let fv = BandedCholesky::factor(&gv, deg_v)?;
    let ratio_u = fu.diag_ratio();
    let ratio_v = fv.diag_ratio();
    let mut z = vec![vec![[0.0f64; 3]; mv]; mu];
    for c in 0..3 {
        for b in 0..mv {
            let mut col: Vec<f64> = (0..mu).map(|a| rhs[a][b][c]).collect();
            fu.solve(&mut col)?;
            for a in 0..mu {
                z[a][b][c] = col[a];
            }
        }
        for a in 0..mu {
            let mut row: Vec<f64> = (0..mv).map(|b| z[a][b][c]).collect();
            fv.solve(&mut row)?;
            for b in 0..mv {
                ctrl[a + 1][b + 1][c] = row[b];
            }
        }
    }

    // Measure fit residuals with the fitted control net (custom evaluation),
    // and check the normal-equation gradient at the fitted interior control net
    // (should be zero up to rounding).
    let check_surface = CustomSurface {
        deg_u,
        deg_v,
        knots_u: knots_u.clone(),
        knots_v: knots_v.clone(),
        ctrl: ctrl.clone(),
    };
    let mut sample_max_residual = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut grad = vec![vec![[0.0f64; 3]; mv]; mu];
    for (iu, &u) in params.iter().enumerate() {
        for (iv, &v) in params.iter().enumerate() {
            let diff = sub3(check_surface.point(u, v), samples[iu][iv]);
            sample_max_residual = sample_max_residual.max(norm3(diff));
            sum_sq += diff[0] * diff[0] + diff[1] * diff[1] + diff[2] * diff[2];
            for a in 0..mu {
                let bua = bu[iu][a + 1];
                if bua == 0.0 {
                    continue;
                }
                for b in 0..mv {
                    let w = bua * bv[iv][b + 1];
                    if w == 0.0 {
                        continue;
                    }
                    for c in 0..3 {
                        grad[a][b][c] += w * diff[c];
                    }
                }
            }
        }
    }
    let sample_rms_residual = (sum_sq / ((grid_n * grid_n) as f64)).sqrt();
    let mut gradient_max = 0.0f64;
    for row in &grad {
        for g in row {
            gradient_max = gradient_max.max(g[0].abs()).max(g[1].abs()).max(g[2].abs());
        }
    }
    // Boundary residual: sample-grid edge points against the fitted patch.
    let mut boundary_max_residual = 0.0f64;
    for i in 0..grid_n {
        let u = params[i];
        let v = params[i];
        for (a, b) in [(u, 0.0), (u, 1.0), (0.0, v), (1.0, v)] {
            let diff = sub3(check_surface.point(a, b), target_surface(a, b));
            boundary_max_residual = boundary_max_residual.max(norm3(diff));
        }
    }
    let mut corner_error = 0.0f64;
    for (i, j) in [(0, 0), (nu - 1, 0), (0, nv - 1), (nu - 1, nv - 1)] {
        let u = if i == 0 { 0.0 } else { 1.0 };
        let v = if j == 0 { 0.0 } else { 1.0 };
        let diff = sub3(check_surface.point(u, v), target_surface(u, v));
        corner_error = corner_error.max(norm3(diff));
    }

    Ok(FittedPatch {
        deg_u,
        deg_v,
        knots_u,
        knots_v,
        ctrl,
        sample_max_residual,
        sample_rms_residual,
        gradient_max,
        boundary_max_residual,
        corner_error,
        chol_diag_ratios: [r_bottom, r_top, r_left, r_right, ratio_u, ratio_v],
    })
}

// ---------------------------------------------------------------------------
// Candidate evaluation and reporting
// ---------------------------------------------------------------------------

struct CandidateEval {
    name: String,
    max_pos_err: f64,
    max_pos_uv: (f64, f64),
    max_du_err: f64,
    max_dv_err: f64,
    max_deriv_uv: (f64, f64),
    panics: usize,
}

fn new_eval(name: &str) -> CandidateEval {
    CandidateEval {
        name: name.to_string(),
        max_pos_err: 0.0,
        max_pos_uv: (0.0, 0.0),
        max_du_err: 0.0,
        max_dv_err: 0.0,
        max_deriv_uv: (0.0, 0.0),
        panics: 0,
    }
}

fn record_error(
    res: &mut CandidateEval,
    pos_err: f64,
    du_err: f64,
    dv_err: f64,
    u: f64,
    v: f64,
) {
    if pos_err > res.max_pos_err {
        res.max_pos_err = pos_err;
        res.max_pos_uv = (u, v);
    }
    if du_err > res.max_du_err || dv_err > res.max_dv_err {
        res.max_deriv_uv = (u, v);
    }
    if du_err > res.max_du_err {
        res.max_du_err = du_err;
    }
    if dv_err > res.max_dv_err {
        res.max_dv_err = dv_err;
    }
}

fn evaluate_custom(
    surf: &CustomSurface,
    params: &[(f64, f64)],
    oracle: &[(P3, P3, P3)],
) -> CandidateEval {
    let mut out = new_eval("custom");
    for (&(u, v), &(op, odu, odv)) in params.iter().zip(oracle.iter()) {
        let result = catch_unwind(AssertUnwindSafe(|| surf.eval(u, v)));
        match result {
            Ok((p, du, dv)) => {
                record_error(
                    &mut out,
                    max_abs_diff3(p, op),
                    max_abs_diff3(du, odu),
                    max_abs_diff3(dv, odv),
                    u,
                    v,
                );
            }
            Err(_) => out.panics += 1,
        }
    }
    out
}

#[cfg(feature = "curvo-dep")]
fn evaluate_curvo(
    surf: &NurbsSurface3D<f64>,
    params: &[(f64, f64)],
    oracle: &[(P3, P3, P3)],
) -> CandidateEval {
    let mut out = new_eval("curvo");
    for (&(u, v), &(op, odu, odv)) in params.iter().zip(oracle.iter()) {
        let pos = catch_unwind(AssertUnwindSafe(|| surf.point_at(u, v)));
        let ders = catch_unwind(AssertUnwindSafe(|| surf.rational_derivatives(u, v, 1)));
        match (pos, ders) {
            (Ok(p), Ok(d)) if d.len() > 1 && d[0].len() > 1 && !d[1].is_empty() => {
                let p3 = [p.coords[0], p.coords[1], p.coords[2]];
                let du = [d[1][0][0], d[1][0][1], d[1][0][2]];
                let dv = [d[0][1][0], d[0][1][1], d[0][1][2]];
                record_error(
                    &mut out,
                    max_abs_diff3(p3, op),
                    max_abs_diff3(du, odu),
                    max_abs_diff3(dv, odv),
                    u,
                    v,
                );
            }
            _ => out.panics += 1,
        }
    }
    out
}

#[cfg(feature = "truck-dep")]
fn evaluate_truck(
    surf: &BSplineSurface<TruckPoint3>,
    params: &[(f64, f64)],
    oracle: &[(P3, P3, P3)],
) -> CandidateEval {
    let mut out = new_eval("truck");
    for (&(u, v), &(op, odu, odv)) in params.iter().zip(oracle.iter()) {
        let pos = catch_unwind(AssertUnwindSafe(|| surf.subs(u, v)));
        let du = catch_unwind(AssertUnwindSafe(|| surf.uder(u, v)));
        let dv = catch_unwind(AssertUnwindSafe(|| surf.vder(u, v)));
        match (pos, du, dv) {
            (Ok(p), Ok(d_u), Ok(d_v)) => {
                let p3 = [p.x, p.y, p.z];
                let du3 = [d_u.x, d_u.y, d_u.z];
                let dv3 = [d_v.x, d_v.y, d_v.z];
                record_error(
                    &mut out,
                    max_abs_diff3(p3, op),
                    max_abs_diff3(du3, odu),
                    max_abs_diff3(dv3, odv),
                    u,
                    v,
                );
            }
            _ => out.panics += 1,
        }
    }
    out
}

impl CandidateEval {
    #[cfg(any(feature = "curvo-dep", feature = "truck-dep"))]
    fn failed(name: &str) -> Self {
        Self {
            name: name.to_string(),
            max_pos_err: f64::NAN,
            max_pos_uv: (0.0, 0.0),
            max_du_err: f64::NAN,
            max_dv_err: f64::NAN,
            max_deriv_uv: (0.0, 0.0),
            panics: 1,
        }
    }
}

// ---------------------------------------------------------------------------
// Timing
// ---------------------------------------------------------------------------

/// Best-of-`rounds` average nanoseconds per call.
fn bench<F: FnMut() -> R, R>(iters: usize, rounds: usize, mut f: F) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..rounds {
        let start = Instant::now();
        for _ in 0..iters {
            black_box(f());
        }
        let ns = start.elapsed().as_nanos() as f64 / (iters as f64);
        if ns < best {
            best = ns;
        }
    }
    best
}

fn main() {
    let fit = match fit_patch() {
        Ok(p) => p,
        Err(e) => {
            println!("FIT FAILED: {e}");
            std::process::exit(1);
        }
    };

    println!(
        "patch: degrees=({},{}) ctrl={}x{} knots_u={:?} knots_v={:?}",
        fit.deg_u,
        fit.deg_v,
        fit.ctrl.len(),
        fit.ctrl[0].len(),
        fit.knots_u,
        fit.knots_v
    );
    println!(
        "fit: sample_grid=41x41 interior_ctrl={}x{} banded_cholesky_bw={} reused_across=3 coords x columns",
        fit.ctrl.len() - 2,
        fit.ctrl[0].len() - 2,
        fit.deg_u
    );
    println!(
        "fit: sample_max_residual={:.6e} sample_rms_residual={:.6e} normal_equation_gradient_max={:.6e}",
        fit.sample_max_residual, fit.sample_rms_residual, fit.gradient_max
    );
    println!(
        "fit: boundary_max_residual={:.6e} corner_error={:.6e}",
        fit.boundary_max_residual, fit.corner_error
    );
    println!(
        "fit: chol_diag_ratios=[bottom={:.6e}, top={:.6e}, left={:.6e}, right={:.6e}, interior_u={:.6e}, interior_v={:.6e}]",
        fit.chol_diag_ratios[0],
        fit.chol_diag_ratios[1],
        fit.chol_diag_ratios[2],
        fit.chol_diag_ratios[3],
        fit.chol_diag_ratios[4],
        fit.chol_diag_ratios[5]
    );

    // Seeded evaluation parameters: 200 random interior pairs plus endpoints,
    // corners and repeated-knot parameters.
    let mut rng = SplitMix64::new(SEED);
    let mut eval_params: Vec<(f64, f64)> = Vec::new();
    for _ in 0..200 {
        let u = rng.next_f64();
        let v = rng.next_f64();
        eval_params.push((u, v));
    }
    eval_params.extend_from_slice(&[
        (0.0, 0.0),
        (1.0, 0.0),
        (0.0, 1.0),
        (1.0, 1.0),
        (0.5, 0.5),
        (0.3, 0.45),
        (0.55, 0.25),
        (0.3, 0.25),
        (0.7, 0.75),
        (0.7, 0.5),
        (0.5, 0.25),
        (0.0, 0.5),
        (1.0, 0.5),
        (0.5, 0.0),
        (0.5, 1.0),
    ]);

    // Oracle at every evaluation parameter; also cross-check de Boor point
    // evaluation against recursive Cox-de Boor basis summation.
    let mut oracle = Vec::with_capacity(eval_params.len());
    let mut de_boor_vs_basis = 0.0f64;
    for &(u, v) in &eval_params {
        let (p, du, dv) = oracle_surface_derivs(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u,
            v,
        );
        let pd = oracle_surface_point(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u,
            v,
        );
        de_boor_vs_basis = de_boor_vs_basis.max(max_abs_diff3(p, pd));
        oracle.push((p, du, dv));
    }
    // Finite-difference check of the recursive derivative oracle away from knots.
    let mut fd_du_err = 0.0f64;
    let mut fd_dv_err = 0.0f64;
    let h = 1.0e-6f64;
    for &(u, v) in eval_params.iter().skip(20).take(10) {
        let pu = oracle_surface_point(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u + h,
            v,
        );
        let mu = oracle_surface_point(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u - h,
            v,
        );
        let pv = oracle_surface_point(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u,
            v + h,
        );
        let mv = oracle_surface_point(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u,
            v - h,
        );
        let (_, du, dv) = oracle_surface_derivs(
            &fit.ctrl,
            fit.deg_u,
            fit.deg_v,
            &fit.knots_u,
            &fit.knots_v,
            u,
            v,
        );
        let fdu = scale3(sub3(pu, mu), 1.0 / (2.0 * h));
        let fdv = scale3(sub3(pv, mv), 1.0 / (2.0 * h));
        fd_du_err = fd_du_err.max(max_abs_diff3(du, fdu));
        fd_dv_err = fd_dv_err.max(max_abs_diff3(dv, fdv));
    }
    println!(
        "oracle: eval_points={} de_boor_vs_recursive_basis_max_abs={:.6e} fd_check_h=1e-6 max_abs_du={:.6e} max_abs_dv={:.6e}",
        eval_params.len(),
        de_boor_vs_basis,
        fd_du_err,
        fd_dv_err
    );

    // Build the same fitted patch in all enabled candidates.
    let custom = CustomSurface {
        deg_u: fit.deg_u,
        deg_v: fit.deg_v,
        knots_u: fit.knots_u.clone(),
        knots_v: fit.knots_v.clone(),
        ctrl: fit.ctrl.clone(),
    };

    let res_custom = evaluate_custom(&custom, &eval_params, &oracle);
    println!(
        "candidate={} max_pos_err={:.6e} at ({:.6},{:.6}) max_du_err={:.6e} max_dv_err={:.6e} at ({:.6},{:.6}) panics={}",
        res_custom.name,
        res_custom.max_pos_err,
        res_custom.max_pos_uv.0,
        res_custom.max_pos_uv.1,
        res_custom.max_du_err,
        res_custom.max_dv_err,
        res_custom.max_deriv_uv.0,
        res_custom.max_deriv_uv.1,
        res_custom.panics
    );
    let rc = evaluate_custom(&custom, &eval_params[..200], &oracle[..200]);
    println!(
        "random_interior candidate={} max_pos_err={:.6e} max_du_err={:.6e} max_dv_err={:.6e} panics={}",
        rc.name, rc.max_pos_err, rc.max_du_err, rc.max_dv_err, rc.panics
    );

    #[cfg(feature = "curvo-dep")]
    {
        let curvo_grid: Vec<Vec<Point4<f64>>> = fit
            .ctrl
            .iter()
            .map(|row| {
                row.iter()
                    .map(|p| Point4::new(p[0], p[1], p[2], 1.0))
                    .collect()
            })
            .collect();
        let curvo_surface = NurbsSurface3D::<f64>::try_new(
            3usize,
            3usize,
            fit.knots_u.clone(),
            fit.knots_v.clone(),
            curvo_grid,
        );
        println!(
            "construct: curvo_try_new_ok={} (error_type=anyhow::Error)",
            curvo_surface.is_ok()
        );
        let res_curvo = match &curvo_surface {
            Ok(s) => evaluate_curvo(s, &eval_params, &oracle),
            Err(e) => {
                println!("curvo construction error: {e}");
                CandidateEval::failed("curvo")
            }
        };
        println!(
            "candidate={} max_pos_err={:.6e} at ({:.6},{:.6}) max_du_err={:.6e} max_dv_err={:.6e} at ({:.6},{:.6}) panics={}",
            res_curvo.name,
            res_curvo.max_pos_err,
            res_curvo.max_pos_uv.0,
            res_curvo.max_pos_uv.1,
            res_curvo.max_du_err,
            res_curvo.max_dv_err,
            res_curvo.max_deriv_uv.0,
            res_curvo.max_deriv_uv.1,
            res_curvo.panics
        );
        if let Ok(s) = &curvo_surface {
            let rcur = evaluate_curvo(s, &eval_params[..200], &oracle[..200]);
            println!(
                "random_interior candidate={} max_pos_err={:.6e} max_du_err={:.6e} max_dv_err={:.6e} panics={}",
                rcur.name, rcur.max_pos_err, rcur.max_du_err, rcur.max_dv_err, rcur.panics
            );
        }
        // Pointwise diagnostic at the endpoint and repeated-knot probes.
        for &(u, v) in &[
            (1.0, 1.0),
            (0.3, 0.45),
            (0.55, 0.25),
            (0.3, 0.25),
            (0.0, 0.0),
        ] {
            let idx = eval_params
                .iter()
                .position(|&(a, b)| a == u && b == v)
                .expect("probe parameter present");
            let (op, odu, odv) = oracle[idx];
            match &curvo_surface {
                Ok(s) => {
                    let cp = catch_unwind(AssertUnwindSafe(|| {
                        let p = s.point_at(u, v);
                        [p.coords[0], p.coords[1], p.coords[2]]
                    }));
                    let cd = catch_unwind(AssertUnwindSafe(|| {
                        let d = s.rational_derivatives(u, v, 1);
                        (
                            [d[1][0][0], d[1][0][1], d[1][0][2]],
                            [d[0][1][0], d[0][1][1], d[0][1][2]],
                        )
                    }));
                    match (cp, cd) {
                        (Ok(cp), Ok((cdu, cdv))) => println!(
                            "probe uv=({},{}) curvo: err_p={:.3e} du={:.3e} dv={:.3e}",
                            u,
                            v,
                            max_abs_diff3(cp, op),
                            max_abs_diff3(cdu, odu),
                            max_abs_diff3(cdv, odv)
                        ),
                        (Ok(cp), Err(_)) => println!(
                            "probe uv=({},{}) curvo: err_p={:.3e} DERIV_PANIC",
                            u,
                            v,
                            max_abs_diff3(cp, op)
                        ),
                        (Err(_), _) => {
                            println!("probe uv=({},{}) curvo: POINT_PANIC", u, v);
                        }
                    }
                }
                Err(_) => {}
            }
        }
        let (tu, tv) = eval_params[0];
        let iters_pos = 200_000usize;
        let iters_der = 50_000usize;
        if let Ok(s) = &curvo_surface {
            let t_curvo_pos = bench(iters_pos, 3, || {
                let p = s.point_at(tu, tv);
                [p.coords[0], p.coords[1], p.coords[2]]
            });
            let t_curvo_der = bench(iters_der, 3, || {
                let d = s.rational_derivatives(tu, tv, 1);
                let p = [d[0][0][0], d[0][0][1], d[0][0][2]];
                let du = [d[1][0][0], d[1][0][1], d[1][0][2]];
                let dv = [d[0][1][0], d[0][1][1], d[0][1][2]];
                (p, du, dv)
            });
            println!(
                "timing_ns: curvo_point_at={:.1} curvo_rational_derivatives={:.1}",
                t_curvo_pos, t_curvo_der
            );
        }
    }

    #[cfg(feature = "truck-dep")]
    {
        let truck_grid: Vec<Vec<TruckPoint3>> = fit
            .ctrl
            .iter()
            .map(|row| {
                row.iter()
                    .map(|p| TruckPoint3::new(p[0], p[1], p[2]))
                    .collect()
            })
            .collect();
        let truck_surface = BSplineSurface::try_new(
            (
                KnotVec::from(fit.knots_u.clone()),
                KnotVec::from(fit.knots_v.clone()),
            ),
            truck_grid,
        );
        println!(
            "construct: truck_try_new_ok={} (error_type=truck_geometry::errors::Error)",
            truck_surface.is_ok()
        );
        let res_truck = match &truck_surface {
            Ok(s) => evaluate_truck(s, &eval_params, &oracle),
            Err(e) => {
                println!("truck construction error: {e}");
                CandidateEval::failed("truck")
            }
        };
        println!(
            "candidate={} max_pos_err={:.6e} at ({:.6},{:.6}) max_du_err={:.6e} max_dv_err={:.6e} at ({:.6},{:.6}) panics={}",
            res_truck.name,
            res_truck.max_pos_err,
            res_truck.max_pos_uv.0,
            res_truck.max_pos_uv.1,
            res_truck.max_du_err,
            res_truck.max_dv_err,
            res_truck.max_deriv_uv.0,
            res_truck.max_deriv_uv.1,
            res_truck.panics
        );
        if let Ok(s) = &truck_surface {
            let rtr = evaluate_truck(s, &eval_params[..200], &oracle[..200]);
            println!(
                "random_interior candidate={} max_pos_err={:.6e} max_du_err={:.6e} max_dv_err={:.6e} panics={}",
                rtr.name, rtr.max_pos_err, rtr.max_du_err, rtr.max_dv_err, rtr.panics
            );
        }
        // Pointwise diagnostic at the endpoint and repeated-knot probes.
        for &(u, v) in &[
            (1.0, 1.0),
            (0.3, 0.45),
            (0.55, 0.25),
            (0.3, 0.25),
            (0.0, 0.0),
        ] {
            let idx = eval_params
                .iter()
                .position(|&(a, b)| a == u && b == v)
                .expect("probe parameter present");
            let (op, odu, odv) = oracle[idx];
            match &truck_surface {
                Ok(s) => {
                    let cp = catch_unwind(AssertUnwindSafe(|| {
                        let p = s.subs(u, v);
                        [p.x, p.y, p.z]
                    }));
                    let cd = catch_unwind(AssertUnwindSafe(|| {
                        let du = s.uder(u, v);
                        let dv = s.vder(u, v);
                        ([du.x, du.y, du.z], [dv.x, dv.y, dv.z])
                    }));
                    match (cp, cd) {
                        (Ok(cp), Ok((cdu, cdv))) => println!(
                            "probe uv=({},{}) truck: err_p={:.3e} du={:.3e} dv={:.3e}",
                            u,
                            v,
                            max_abs_diff3(cp, op),
                            max_abs_diff3(cdu, odu),
                            max_abs_diff3(cdv, odv)
                        ),
                        (Ok(cp), Err(_)) => println!(
                            "probe uv=({},{}) truck: err_p={:.3e} DERIV_PANIC",
                            u,
                            v,
                            max_abs_diff3(cp, op)
                        ),
                        (Err(_), _) => {
                            println!("probe uv=({},{}) truck: POINT_PANIC", u, v);
                        }
                    }
                }
                Err(_) => {}
            }
        }
        let (tu, tv) = eval_params[0];
        let iters_pos = 200_000usize;
        let iters_der = 50_000usize;
        if let Ok(s) = &truck_surface {
            let t_truck_pos = bench(iters_pos, 3, || {
                let p = s.subs(tu, tv);
                [p.x, p.y, p.z]
            });
            let t_truck_der = bench(iters_der, 3, || {
                let p = s.subs(tu, tv);
                let du = s.uder(tu, tv);
                let dv = s.vder(tu, tv);
                ([p.x, p.y, p.z], [du.x, du.y, du.z], [dv.x, dv.y, dv.z])
            });
            println!(
                "timing_ns: truck_subs={:.1} truck_subs_uder_vder={:.1}",
                t_truck_pos, t_truck_der
            );
        }
    }

    let (tu, tv) = eval_params[0];
    let iters_pos = 200_000usize;
    let iters_der = 50_000usize;
    let t_custom_pos = bench(iters_pos, 3, || custom.point(tu, tv));
    let t_custom_der = bench(iters_der, 3, || custom.eval(tu, tv));
    println!(
        "timing_ns: custom_point={:.1} custom_derivs={:.1}",
        t_custom_pos, t_custom_der
    );
}
