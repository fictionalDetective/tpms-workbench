// SPDX-License-Identifier: Apache-2.0

//! P1-11 B-spline core tests: independent slow recursive Cox-de Boor and de
//! Boor oracles, A1-A4 property checks, typed errors and the committed `SciPy`
//! reference fixtures.

use std::error::Error;

use serde_json::Value;

use tpms_fit::{
    BSplineCurve, BSplineSurface, ControlGrid, MAX_BASIS, MAX_DEGREE, MAX_DERIV_ORDER, SplineError,
    basis_derivatives, basis_funs, eval_curve, eval_curve_derivs, eval_surface,
    eval_surface_first_derivs, find_span,
};

const SEED: u64 = 20_261_214;
const A2_TOL: f64 = 1e-13;
const A3_TOL: f64 = 1e-12;
const A4_TOL: f64 = 1e-12;
const FIXTURE_VALUE_TOL: f64 = 1e-12;
const FIXTURE_DERIV_TOL: f64 = 1e-10;

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

/// Seeded `SplitMix64` generator (no external dependency).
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

fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tolerance * scale,
        "{label}: actual {actual:?}, expected {expected:?}, tolerance {tolerance:e}"
    );
}

fn assert_abs(actual: f64, expected: f64, tolerance: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: actual {actual:?}, expected {expected:?}, tolerance {tolerance:e}"
    );
}

fn assert_point_close(actual: [f64; 3], expected: [f64; 3], tolerance: f64, label: &str) {
    for (axis, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert_close(a, e, tolerance, &format!("{label}[{axis}]"));
    }
}

fn assert_point_abs(actual: [f64; 3], expected: [f64; 3], tolerance: f64, label: &str) {
    for (axis, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert_abs(a, e, tolerance, &format!("{label}[{axis}]"));
    }
}

#[derive(Clone, Debug)]
struct CurveCase {
    degree: usize,
    knots: Vec<f64>,
    ctrl: Vec<[f64; 3]>,
}

impl CurveCase {
    fn to_curve(&self) -> Result<BSplineCurve, SplineError> {
        BSplineCurve::new(self.degree, self.knots.clone(), self.ctrl.clone())
    }

    fn domain(&self) -> (f64, f64) {
        let n_ctrl = self.ctrl.len();
        (self.knots[self.degree], self.knots[n_ctrl])
    }

    fn sample_parameters(&self, rng: &mut SplitMix64, random_count: usize) -> Vec<f64> {
        let (low, high) = self.domain();
        let n_ctrl = self.ctrl.len();
        let mut samples = vec![low, high];
        for &knot in &self.knots[self.degree + 1..n_ctrl] {
            if knot >= low && knot <= high {
                samples.push(knot);
            }
        }
        for _ in 0..random_count {
            samples.push(rng.range(low, high));
        }
        samples
    }
}

#[derive(Clone, Debug)]
struct SurfaceCase {
    deg_u: usize,
    deg_v: usize,
    knots_u: Vec<f64>,
    knots_v: Vec<f64>,
    nu: usize,
    nv: usize,
    ctrl: Vec<[f64; 3]>,
}

impl SurfaceCase {
    fn to_surface(&self) -> Result<BSplineSurface, SplineError> {
        let grid = ControlGrid::new(self.nu, self.nv, self.ctrl.clone())?;
        BSplineSurface::new(
            self.deg_u,
            self.deg_v,
            self.knots_u.clone(),
            self.knots_v.clone(),
            grid,
        )
    }

    fn point(&self, iu: usize, iv: usize) -> [f64; 3] {
        self.ctrl[iu * self.nv + iv]
    }
}

/// Clamped knot vector on `[0, 1]` with seeded interior knots. The first
/// interior knot is repeated `multiplicity` times (capped at the available
/// interior count); the interior spacing stays strictly positive otherwise.
fn clamped_knots(
    rng: &mut SplitMix64,
    degree: usize,
    n_ctrl: usize,
    multiplicity: usize,
) -> Vec<f64> {
    let n_interior = n_ctrl - degree - 1;
    let spacing = 0.9 / small_f64(n_interior + 1);
    let mut interior = Vec::with_capacity(n_interior);
    for i in 0..n_interior {
        let center = 0.05 + spacing * small_f64(i + 1);
        let jitter = rng.range(-0.25 * spacing, 0.25 * spacing);
        interior.push(center + jitter);
    }
    let repeats = multiplicity.min(n_interior).max(1);
    if repeats > 1 {
        let first = interior[0];
        for slot in interior.iter_mut().take(repeats).skip(1) {
            *slot = first;
        }
    }
    let mut knots = vec![0.0; degree + 1];
    knots.extend(interior);
    knots.extend(vec![1.0; degree + 1]);
    knots
}

/// Strictly increasing seeded knot vector without clamped ends.
fn general_knots(rng: &mut SplitMix64, degree: usize, n_ctrl: usize) -> Vec<f64> {
    let total = n_ctrl + degree + 1;
    let denominator = small_f64(total);
    (0..total)
        .map(|i| (small_f64(i) + rng.range(0.0, 0.8)) / denominator)
        .collect()
}

fn random_curve_case(
    rng: &mut SplitMix64,
    degree: usize,
    n_ctrl: usize,
    multiplicity: usize,
) -> CurveCase {
    let knots = clamped_knots(rng, degree, n_ctrl, multiplicity);
    let ctrl = (0..n_ctrl).map(|_| rng.point(10.0)).collect();
    CurveCase {
        degree,
        knots,
        ctrl,
    }
}

fn general_curve_case(rng: &mut SplitMix64, degree: usize, n_ctrl: usize) -> CurveCase {
    let knots = general_knots(rng, degree, n_ctrl);
    let ctrl = (0..n_ctrl).map(|_| rng.point(10.0)).collect();
    CurveCase {
        degree,
        knots,
        ctrl,
    }
}

fn uneven_curve_case() -> CurveCase {
    CurveCase {
        degree: 3,
        knots: vec![
            0.0,
            0.0,
            0.0,
            0.0,
            1e-6,
            2e-6,
            1.0 - 1e-6,
            1.0,
            1.0,
            1.0,
            1.0,
        ],
        ctrl: vec![
            [0.0, 0.0, 0.0],
            [1.0, -0.5, 0.25],
            [2.0, 0.25, -1.0],
            [0.5, 1.5, 0.75],
            [-1.0, 0.5, 2.0],
            [0.25, -1.25, 0.5],
            [1.5, 0.75, -0.25],
        ],
    }
}

fn random_surface_case(
    rng: &mut SplitMix64,
    deg_u: usize,
    deg_v: usize,
    nu: usize,
    nv: usize,
    mult_u: usize,
    mult_v: usize,
) -> SurfaceCase {
    let knots_u = clamped_knots(rng, deg_u, nu, mult_u);
    let knots_v = clamped_knots(rng, deg_v, nv, mult_v);
    let ctrl = (0..nu * nv).map(|_| rng.point(10.0)).collect();
    SurfaceCase {
        deg_u,
        deg_v,
        knots_u,
        knots_v,
        nu,
        nv,
        ctrl,
    }
}

fn multiplicities(degree: usize) -> Vec<usize> {
    let mut values = vec![1];
    if degree >= 2 {
        values.push(2);
    }
    if degree >= 3 {
        values.push(degree);
    }
    values
}

// ---------------------------------------------------------------------------
// Independent slow oracles (linear span search, recursive Cox-de Boor basis
// and basis derivatives, de Boor point recursion, tensor product).
// ---------------------------------------------------------------------------

fn oracle_find_span(degree: usize, knots: &[f64], u: f64) -> usize {
    let n_ctrl = knots.len() - degree - 1;
    let n = n_ctrl - 1;
    let low = knots[degree];
    let high = knots[n + 1];
    if u <= low {
        return degree;
    }
    if u >= high {
        return n;
    }
    for k in degree..=n {
        if knots[k] <= u && u < knots[k + 1] {
            return k;
        }
    }
    n
}

/// Recursive Cox-de Boor basis `N_{i,p}(u)` with right-open spans and the
/// upper domain end mapped to the left-hand limit of the last non-empty span.
fn oracle_basis(i: usize, degree: usize, u: f64, knots: &[f64], n_ctrl: usize) -> f64 {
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
        sum += (u - knots[i]) / d1 * oracle_basis(i, degree - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + degree + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum += (knots[i + degree + 1] - u) / d2 * oracle_basis(i + 1, degree - 1, u, knots, n_ctrl);
    }
    sum
}

/// Recursive derivative of the Cox-de Boor basis:
/// `N'_{i,p} = p/(t_{i+p}-t_i) N_{i,p-1} - p/(t_{i+p+1}-t_{i+1}) N_{i+1,p-1}`.
fn oracle_basis_deriv_order(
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
        return oracle_basis(i, degree, u, knots, n_ctrl);
    }
    if degree == 0 {
        return 0.0;
    }
    let factor = small_f64(degree);
    let mut sum = 0.0;
    let d1 = knots[i + degree] - knots[i];
    if d1 != 0.0 {
        sum += factor / d1 * oracle_basis_deriv_order(i, degree - 1, order - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + degree + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum -=
            factor / d2 * oracle_basis_deriv_order(i + 1, degree - 1, order - 1, u, knots, n_ctrl);
    }
    sum
}

fn oracle_curve_deriv_order(
    ctrl: &[[f64; 3]],
    degree: usize,
    knots: &[f64],
    u: f64,
    order: usize,
) -> [f64; 3] {
    let n_ctrl = ctrl.len();
    let mut out = [0.0; 3];
    for (i, cp) in ctrl.iter().enumerate() {
        let weight = oracle_basis_deriv_order(i, degree, order, u, knots, n_ctrl);
        for (slot, &coord) in out.iter_mut().zip(cp.iter()) {
            *slot += weight * coord;
        }
    }
    out
}

/// Standard de Boor curve point recursion with a linear span search.
fn oracle_de_boor_curve(ctrl: &[[f64; 3]], degree: usize, knots: &[f64], u: f64) -> [f64; 3] {
    let span = oracle_find_span(degree, knots, u);
    let mut d: Vec<[f64; 3]> = (0..=degree).map(|j| ctrl[span - degree + j]).collect();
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
            for ((slot, &left_coord), &right_coord) in
                next.iter_mut().zip(left.iter()).zip(right.iter())
            {
                *slot = (1.0 - alpha) * left_coord + alpha * right_coord;
            }
            d[j] = next;
        }
    }
    d[degree]
}

/// Derivative control points (Piegl-Tiller A3.3) for A13 cross-checks.
fn derivative_control_points(
    ctrl: &[[f64; 3]],
    degree: usize,
    knots: &[f64],
) -> (Vec<[f64; 3]>, Vec<f64>, usize) {
    let n_ctrl = ctrl.len();
    let factor_degree = small_f64(degree);
    let mut dctrl = Vec::with_capacity(n_ctrl - 1);
    for i in 0..n_ctrl - 1 {
        let denom = knots[i + degree + 1] - knots[i + 1];
        let factor = if denom == 0.0 {
            0.0
        } else {
            factor_degree / denom
        };
        let a = ctrl[i];
        let b = ctrl[i + 1];
        let mut point = [0.0; 3];
        for (slot, (&next_coord, &prev_coord)) in point.iter_mut().zip(b.iter().zip(a.iter())) {
            *slot = factor * (next_coord - prev_coord);
        }
        dctrl.push(point);
    }
    (dctrl, knots[1..knots.len() - 1].to_vec(), degree - 1)
}

fn oracle_de_boor_surface(case: &SurfaceCase, u: f64, v: f64) -> [f64; 3] {
    let rows: Vec<[f64; 3]> = (0..case.nu)
        .map(|iu| {
            let row: Vec<[f64; 3]> = (0..case.nv).map(|iv| case.point(iu, iv)).collect();
            oracle_de_boor_curve(&row, case.deg_v, &case.knots_v, v)
        })
        .collect();
    oracle_de_boor_curve(&rows, case.deg_u, &case.knots_u, u)
}

fn oracle_surface_position(case: &SurfaceCase, u: f64, v: f64) -> [f64; 3] {
    let bu: Vec<f64> = (0..case.nu)
        .map(|i| oracle_basis(i, case.deg_u, u, &case.knots_u, case.nu))
        .collect();
    let bv: Vec<f64> = (0..case.nv)
        .map(|j| oracle_basis(j, case.deg_v, v, &case.knots_v, case.nv))
        .collect();
    let mut out = [0.0; 3];
    for (iu, &wu) in bu.iter().enumerate() {
        for (iv, &wv) in bv.iter().enumerate() {
            let weight = wu * wv;
            let cp = case.point(iu, iv);
            for (slot, &coord) in out.iter_mut().zip(cp.iter()) {
                *slot += weight * coord;
            }
        }
    }
    out
}

fn oracle_surface_first_derivs(
    case: &SurfaceCase,
    u: f64,
    v: f64,
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let bu: Vec<f64> = (0..case.nu)
        .map(|i| oracle_basis(i, case.deg_u, u, &case.knots_u, case.nu))
        .collect();
    let dbu: Vec<f64> = (0..case.nu)
        .map(|i| oracle_basis_deriv_order(i, case.deg_u, 1, u, &case.knots_u, case.nu))
        .collect();
    let bv: Vec<f64> = (0..case.nv)
        .map(|j| oracle_basis(j, case.deg_v, v, &case.knots_v, case.nv))
        .collect();
    let dbv: Vec<f64> = (0..case.nv)
        .map(|j| oracle_basis_deriv_order(j, case.deg_v, 1, v, &case.knots_v, case.nv))
        .collect();
    let mut point = [0.0; 3];
    let mut du = [0.0; 3];
    let mut dv = [0.0; 3];
    for (iu, (&wu, &dwu)) in bu.iter().zip(dbu.iter()).enumerate() {
        for (iv, (&wv, &dbv_iv)) in bv.iter().zip(dbv.iter()).enumerate() {
            let cp = case.point(iu, iv);
            let blend = wu * wv;
            let du_term = dwu * wv;
            let dv_scale = wu * dbv_iv;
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
    (point, du, dv)
}

// ---------------------------------------------------------------------------
// A1-A3: span search, basis values and basis derivatives.
// ---------------------------------------------------------------------------

#[test]
fn find_span_matches_linear_oracle_and_invariants() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED);
    for degree in 1..=MAX_DEGREE {
        for base in [degree + 1, degree + 4, degree + 12] {
            for multiplicity in multiplicities(degree) {
                let n_ctrl = base.max(degree + 1 + multiplicity);
                let case = random_curve_case(&mut rng, degree, n_ctrl, multiplicity);
                let n = n_ctrl - 1;
                let high = case.knots[n + 1];
                for u in case.sample_parameters(&mut rng, 12) {
                    let span = find_span(degree, &case.knots, u)?;
                    assert_eq!(span, oracle_find_span(degree, &case.knots, u), "u={u}");
                    assert!(span >= degree && span <= n);
                    let lower = case.knots[span];
                    let upper = case.knots[span + 1];
                    assert!(lower <= u, "u={u} span={span} lower={lower}");
                    assert!(lower < upper, "empty span {span}");
                    if u.partial_cmp(&high) == Some(std::cmp::Ordering::Equal) {
                        assert_eq!(span, n);
                    } else {
                        assert!(u < upper, "u={u} must be below {upper}");
                    }
                }
            }
            let n_ctrl = base;
            let knots = general_knots(&mut rng, degree, n_ctrl);
            let n = n_ctrl - 1;
            let low = knots[degree];
            let high = knots[n + 1];
            let mut params = vec![low, high];
            params.extend(knots[degree..=n + 1].iter().copied());
            for _ in 0..12 {
                params.push(rng.range(low, high));
            }
            for u in params {
                let span = find_span(degree, &knots, u)?;
                assert_eq!(span, oracle_find_span(degree, &knots, u));
                assert!(span >= degree && span <= n);
                assert!(knots[span] <= u && knots[span] < knots[span + 1]);
                if u.partial_cmp(&high) == Some(std::cmp::Ordering::Equal) {
                    assert_eq!(span, n);
                } else {
                    assert!(u < knots[span + 1]);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn basis_funs_matches_recursive_oracle_and_invariants() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 1);
    for degree in 1..=MAX_DEGREE {
        let mut cases = Vec::new();
        for base in [degree + 1, degree + 4, degree + 12] {
            for multiplicity in multiplicities(degree) {
                let n_ctrl = base.max(degree + 1 + multiplicity);
                cases.push(random_curve_case(&mut rng, degree, n_ctrl, multiplicity));
            }
        }
        cases.push(general_curve_case(&mut rng, degree, degree + 4));
        for case in &cases {
            let n_ctrl = case.ctrl.len();
            for u in case.sample_parameters(&mut rng, 8) {
                let span = find_span(degree, &case.knots, u)?;
                let values = basis_funs(span, u, degree, &case.knots)?;
                let mut sum = 0.0;
                let mut nonzero = 0_usize;
                for (r, &value) in values.iter().enumerate().take(degree + 1) {
                    assert!(value >= 0.0, "negative basis value");
                    if value > 0.0 {
                        nonzero += 1;
                    }
                    sum += value;
                    let index = span - degree + r;
                    let expected = oracle_basis(index, degree, u, &case.knots, n_ctrl);
                    assert_close(value, expected, A2_TOL, "active basis value");
                }
                assert_close(sum, 1.0, A2_TOL, "partition of unity");
                assert!(nonzero <= degree + 1);
                for &value in values.iter().skip(degree + 1) {
                    assert_abs(value, 0.0, 0.0, "inactive slot must be zero");
                }
                for i in 0..n_ctrl {
                    let computed = if i >= span - degree && i <= span {
                        values[i + degree - span]
                    } else {
                        0.0
                    };
                    let expected = oracle_basis(i, degree, u, &case.knots, n_ctrl);
                    assert_close(computed, expected, A2_TOL, "basis outside active window");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn basis_derivatives_match_recursive_oracle_and_zero_above_degree() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 2);
    for degree in 1..=MAX_DEGREE {
        let mut cases = Vec::new();
        for base in [degree + 1, degree + 4, degree + 12] {
            for multiplicity in multiplicities(degree) {
                let n_ctrl = base.max(degree + 1 + multiplicity);
                cases.push(random_curve_case(&mut rng, degree, n_ctrl, multiplicity));
            }
        }
        cases.push(general_curve_case(&mut rng, degree, degree + 4));
        for case in &cases {
            let n_ctrl = case.ctrl.len();
            for u in case.sample_parameters(&mut rng, 6) {
                let span = find_span(degree, &case.knots, u)?;
                let ders = basis_derivatives(span, u, degree, MAX_DERIV_ORDER, &case.knots)?;
                let values = basis_funs(span, u, degree, &case.knots)?;
                for r in 0..=degree {
                    let index = span - degree + r;
                    let expected_zero = oracle_basis(index, degree, u, &case.knots, n_ctrl);
                    assert_close(ders[0][r], expected_zero, A2_TOL, "row 0 vs oracle");
                    assert_close(ders[0][r], values[r], A2_TOL, "row 0 vs basis_funs");
                    for (order, row) in ders
                        .iter()
                        .enumerate()
                        .take(degree.min(MAX_DERIV_ORDER) + 1)
                        .skip(1)
                    {
                        let expected =
                            oracle_basis_deriv_order(index, degree, order, u, &case.knots, n_ctrl);
                        assert_close(row[r], expected, A3_TOL, "recursive derivative");
                    }
                }
                for row in &ders {
                    for &value in row.iter().skip(degree + 1) {
                        assert_abs(value, 0.0, 0.0, "column above degree");
                    }
                }
                for row in ders.iter().skip(degree + 1) {
                    for &value in row.iter().take(degree + 1) {
                        assert_abs(value, 0.0, 0.0, "order above degree must be zero");
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn first_derivative_matches_central_differences() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 3);
    let mut cases = Vec::new();
    for degree in 1..=MAX_DEGREE {
        for base in [degree + 4, degree + 12] {
            cases.push(random_curve_case(&mut rng, degree, base, 1));
            if degree >= 2 {
                cases.push(random_curve_case(&mut rng, degree, base, 2));
            }
        }
    }
    cases.push(uneven_curve_case());
    let mut checked = 0_usize;
    for case in &cases {
        let curve = case.to_curve()?;
        let (low, high) = case.domain();
        let h = 1e-6 * (high - low);
        let n = case.ctrl.len() - 1;
        for span in case.degree..=n {
            let lower = case.knots[span];
            let upper = case.knots[span + 1];
            let width = upper - lower;
            if width <= 16.0 * h {
                continue;
            }
            let u = lower + width * rng.range(0.25, 0.75);
            let plus = eval_curve(&curve, u + h)?;
            let minus = eval_curve(&curve, u - h)?;
            let mut fd = [0.0; 3];
            for ((slot, &p), &m) in fd.iter_mut().zip(plus.iter()).zip(minus.iter()) {
                *slot = (p - m) / (2.0 * h);
            }
            let analytic = eval_curve_derivs(&curve, u, 1)?.ders[1];
            assert_point_close(analytic, fd, 1e-6, "central difference");
            checked += 1;
        }
    }
    assert!(checked > 30, "expected many checks, got {checked}");
    Ok(())
}

#[test]
fn first_derivative_matches_derivative_control_points() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 4);
    let mut checked = 0_usize;
    for degree in 1..=MAX_DEGREE {
        for base in [degree + 1, degree + 4, degree + 12] {
            for multiplicity in multiplicities(degree) {
                let n_ctrl = base.max(degree + 1 + multiplicity);
                let case = random_curve_case(&mut rng, degree, n_ctrl, multiplicity);
                let curve = case.to_curve()?;
                let (low, high) = case.domain();
                let (dctrl, dknots, ddegree) =
                    derivative_control_points(&case.ctrl, degree, &case.knots);
                let n = case.ctrl.len() - 1;
                let mut params = vec![low, high];
                for span in degree..=n {
                    let lower = case.knots[span];
                    let upper = case.knots[span + 1];
                    if lower < upper {
                        params.push(lower.midpoint(upper));
                    }
                }
                for _ in 0..6 {
                    params.push(rng.range(low, high));
                }
                for u in params {
                    let analytic = eval_curve_derivs(&curve, u, 1)?.ders[1];
                    let via_control_points =
                        oracle_curve_deriv_order(&dctrl, ddegree, &dknots, u, 0);
                    assert_point_close(
                        analytic,
                        via_control_points,
                        A3_TOL,
                        "derivative control points",
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 100, "expected many checks, got {checked}");
    Ok(())
}

fn assert_point_close_scaled(actual: [f64; 3], expected: [f64; 3], tolerance: f64, label: &str) {
    let scale = expected
        .iter()
        .chain(actual.iter())
        .fold(1.0_f64, |acc, &v| acc.max(v.abs()));
    for (axis, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert!(
            (a - e).abs() <= tolerance * scale,
            "{label}[{axis}]: actual {a:?}, expected {e:?}, scale {scale:e}, tolerance {tolerance:e}"
        );
    }
}

fn assert_point_relative(actual: [f64; 3], expected: [f64; 3], relative: f64, label: &str) {
    let scale = expected
        .iter()
        .chain(actual.iter())
        .fold(0.0_f64, |acc, &v| acc.max(v.abs()));
    for (axis, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert!(
            (a - e).abs() <= relative * scale,
            "{label}[{axis}]: actual {a:?}, expected {e:?}, scale {scale:e}, relative {relative:e}"
        );
    }
}

fn eval_polynomial(coeffs: &[[f64; 3]], u: f64) -> [f64; 3] {
    let mut out = [0.0; 3];
    for coeff in coeffs.iter().rev() {
        let previous = out;
        for (slot, (&old, &c)) in out.iter_mut().zip(previous.iter().zip(coeff.iter())) {
            *slot = old * u + c;
        }
    }
    out
}

fn eval_surface_polynomial(
    coeffs: &[[f64; 3]],
    deg_u: usize,
    deg_v: usize,
    u: f64,
    v: f64,
) -> [f64; 3] {
    let mut powers_u = [0.0; MAX_BASIS];
    let mut powers_v = [0.0; MAX_BASIS];
    powers_u[0] = 1.0;
    powers_v[0] = 1.0;
    for k in 1..=deg_u {
        powers_u[k] = powers_u[k - 1] * u;
    }
    for k in 1..=deg_v {
        powers_v[k] = powers_v[k - 1] * v;
    }
    let mut out = [0.0; 3];
    for (a, &power_u) in powers_u.iter().enumerate().take(deg_u + 1) {
        for (b, &power_v) in powers_v.iter().enumerate().take(deg_v + 1) {
            let coeff = coeffs.get(a * (deg_v + 1) + b).copied().unwrap_or([0.0; 3]);
            let weight = power_u * power_v;
            for (slot, &c) in out.iter_mut().zip(coeff.iter()) {
                *slot += weight * c;
            }
        }
    }
    out
}

fn binomial(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    let mut result = 1.0;
    for i in 1..=k.min(n - k) {
        result = result * small_f64(n + 1 - i) / small_f64(i);
    }
    result
}

fn elementary_symmetric(args: &[f64], k: usize) -> f64 {
    if k == 0 {
        return 1.0;
    }
    if k > args.len() {
        return 0.0;
    }
    let mut table = [0.0; MAX_BASIS];
    table[0] = 1.0;
    let mut count = 0_usize;
    for &value in args {
        count += 1;
        let upper = count.min(k);
        let mut j = upper;
        while j >= 1 {
            table[j] += value * table[j - 1];
            j -= 1;
        }
    }
    table[k]
}

/// Polar form (blossom) of a power-basis polynomial of degree at most
/// `degree`, evaluated on `args` (`args.len() == degree`).
fn blossom_curve(coeffs: &[[f64; 3]], degree: usize, args: &[f64]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (power, coeff) in coeffs.iter().enumerate() {
        if power > degree {
            break;
        }
        let weight = elementary_symmetric(args, power) / binomial(degree, power);
        for (slot, &c) in out.iter_mut().zip(coeff.iter()) {
            *slot += weight * c;
        }
    }
    out
}

/// Tensor-product blossom of `sum a_{kl} u^k v^l` with `u` arguments
/// `u_args` and `v` arguments `v_args`.
fn blossom_surface(
    coeffs: &[[f64; 3]],
    deg_u: usize,
    deg_v: usize,
    u_args: &[f64],
    v_args: &[f64],
) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (index, coeff) in coeffs.iter().enumerate() {
        let power_u = index / (deg_v + 1);
        let power_v = index % (deg_v + 1);
        if power_u > deg_u || power_v > deg_v {
            continue;
        }
        let weight = elementary_symmetric(u_args, power_u) / binomial(deg_u, power_u)
            * elementary_symmetric(v_args, power_v)
            / binomial(deg_v, power_v);
        for (slot, &c) in out.iter_mut().zip(coeff.iter()) {
            *slot += weight * c;
        }
    }
    out
}

fn random_curve_coeffs(rng: &mut SplitMix64, degree: usize) -> Vec<[f64; 3]> {
    (0..=degree).map(|_| rng.point(2.0)).collect()
}

fn random_surface_coeffs(rng: &mut SplitMix64, deg_u: usize, deg_v: usize) -> Vec<[f64; 3]> {
    let count = (deg_u + 1) * (deg_v + 1);
    (0..count).map(|_| rng.point(2.0)).collect()
}

#[test]
fn curve_evaluation_matches_de_boor_and_basis_oracles() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 10);
    let mut checked = 0_usize;
    for degree in 1..=MAX_DEGREE {
        let mut cases = Vec::new();
        for base in [degree + 1, degree + 4, degree + 12] {
            for multiplicity in multiplicities(degree) {
                let n_ctrl = base.max(degree + 1 + multiplicity);
                cases.push(random_curve_case(&mut rng, degree, n_ctrl, multiplicity));
            }
        }
        cases.push(general_curve_case(&mut rng, degree, degree + 4));
        for case in &cases {
            let curve = case.to_curve()?;
            for u in case.sample_parameters(&mut rng, 6) {
                let actual = eval_curve(&curve, u)?;
                let de_boor = oracle_de_boor_curve(&case.ctrl, degree, &case.knots, u);
                let basis = oracle_curve_deriv_order(&case.ctrl, degree, &case.knots, u, 0);
                assert_point_abs(actual, de_boor, A4_TOL, "de Boor oracle");
                assert_point_abs(actual, basis, A4_TOL, "recursive basis oracle");
                let derivs = eval_curve_derivs(&curve, u, 0)?;
                assert_point_abs(derivs.ders[0], actual, A4_TOL, "order 0 equals point");
                for &value in derivs.ders.iter().skip(1).flatten() {
                    assert_abs(value, 0.0, 0.0, "orders above request are zero");
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 100, "expected many checks, got {checked}");
    Ok(())
}

#[test]
fn second_derivative_matches_central_differences() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 11);
    let mut cases = Vec::new();
    for degree in [2, 3, 4, 5] {
        for base in [degree + 4, degree + 12] {
            cases.push(random_curve_case(&mut rng, degree, base, 1));
            cases.push(random_curve_case(&mut rng, degree, base, 2));
        }
    }
    cases.push(uneven_curve_case());
    let mut checked = 0_usize;
    for case in &cases {
        let curve = case.to_curve()?;
        let (low, high) = case.domain();
        let h = 1e-6 * (high - low);
        let n = case.ctrl.len() - 1;
        for span in case.degree..=n {
            let lower = case.knots[span];
            let upper = case.knots[span + 1];
            let width = upper - lower;
            if width <= 16.0 * h {
                continue;
            }
            let u = lower + width * rng.range(0.25, 0.75);
            let d_plus = eval_curve_derivs(&curve, u + h, 1)?.ders[1];
            let d_minus = eval_curve_derivs(&curve, u - h, 1)?.ders[1];
            let mut fd = [0.0; 3];
            for ((slot, &p), &m) in fd.iter_mut().zip(d_plus.iter()).zip(d_minus.iter()) {
                *slot = (p - m) / (2.0 * h);
            }
            let analytic = eval_curve_derivs(&curve, u, 2)?.ders[2];
            assert_point_close_scaled(analytic, fd, 1e-6, "second central difference");
            checked += 1;
        }
    }
    assert!(checked > 30, "expected many checks, got {checked}");
    Ok(())
}

const AFFINE_U: [f64; 3] = [1.5, -2.0, 0.75];
const AFFINE_V: [f64; 3] = [-0.5, 0.25, 2.25];
const AFFINE_SHIFT: [f64; 3] = [0.125, -3.0, 4.5];

fn greville_abscissa(knots: &[f64], degree: usize, index: usize) -> f64 {
    let window = &knots[index + 1..=index + degree];
    let sum: f64 = window.iter().sum();
    sum / small_f64(degree)
}

fn affine_surface_point(u: f64, v: f64) -> [f64; 3] {
    let mut point = [0.0; 3];
    for (axis, slot) in point.iter_mut().enumerate() {
        *slot = AFFINE_U[axis] * u + AFFINE_V[axis] * v + AFFINE_SHIFT[axis];
    }
    point
}

#[test]
fn greville_control_points_reproduce_affine_polynomials() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 22);
    let mut checked = 0_usize;
    for degree in 1..=MAX_DEGREE {
        for multiplicity in multiplicities(degree) {
            let n_ctrl = degree + 5;
            let knots = clamped_knots(&mut rng, degree, n_ctrl, multiplicity);
            let ctrl: Vec<[f64; 3]> = (0..n_ctrl)
                .map(|i| affine_surface_point(greville_abscissa(&knots, degree, i), 0.0))
                .collect();
            let curve = BSplineCurve::new(degree, knots.clone(), ctrl)?;
            let mut samples = vec![0.0, 1.0];
            samples.extend(knots.iter().copied().filter(|&k| k > 0.0 && k < 1.0));
            for _ in 0..6 {
                samples.push(rng.unit());
            }
            for u in samples {
                let actual = eval_curve(&curve, u)?;
                assert_point_abs(
                    actual,
                    affine_surface_point(u, 0.0),
                    A4_TOL,
                    "Greville affine curve",
                );
                checked += 1;
            }
        }
    }
    for (deg_u, deg_v) in [(1, 1), (2, 3), (3, 3), (5, 4)] {
        let nu = deg_u + 4;
        let nv = deg_v + 4;
        let knots_u = clamped_knots(&mut rng, deg_u, nu, 1);
        let knots_v = clamped_knots(&mut rng, deg_v, nv, 1);
        let mut ctrl = Vec::with_capacity(nu * nv);
        for i in 0..nu {
            let u = greville_abscissa(&knots_u, deg_u, i);
            for j in 0..nv {
                let v = greville_abscissa(&knots_v, deg_v, j);
                ctrl.push(affine_surface_point(u, v));
            }
        }
        let grid = ControlGrid::new(nu, nv, ctrl)?;
        let surface = BSplineSurface::new(deg_u, deg_v, knots_u.clone(), knots_v.clone(), grid)?;
        let mut us = vec![0.0, 1.0];
        us.extend(knots_u.iter().copied().filter(|&k| k > 0.0 && k < 1.0));
        for _ in 0..4 {
            us.push(rng.unit());
        }
        let mut vs = vec![0.0, 1.0];
        vs.extend(knots_v.iter().copied().filter(|&k| k > 0.0 && k < 1.0));
        for _ in 0..4 {
            vs.push(rng.unit());
        }
        for &u in &us {
            for &v in &vs {
                let actual = eval_surface(&surface, u, v)?;
                assert_point_abs(
                    actual,
                    affine_surface_point(u, v),
                    A4_TOL,
                    "Greville affine surface",
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "expected many checks, got {checked}");
    Ok(())
}

#[test]
fn curve_polynomial_reproduction_is_exact() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 20);
    let mut checked = 0_usize;
    for degree in 1..=MAX_DEGREE {
        for n_ctrl in [degree + 1, degree + 4, degree + 12] {
            for multiplicity in multiplicities(degree) {
                if n_ctrl < degree + 1 + multiplicity {
                    continue;
                }
                let knots = clamped_knots(&mut rng, degree, n_ctrl, multiplicity);
                let coeffs = random_curve_coeffs(&mut rng, degree);
                let ctrl: Vec<[f64; 3]> = (0..n_ctrl)
                    .map(|i| blossom_curve(&coeffs, degree, &knots[i + 1..=i + degree]))
                    .collect();
                let curve = BSplineCurve::new(degree, knots.clone(), ctrl)?;
                let mut samples = vec![0.0, 1.0];
                samples.extend(knots.iter().copied().filter(|&k| k > 0.0 && k < 1.0));
                for _ in 0..10 {
                    samples.push(rng.unit());
                }
                for u in samples {
                    let actual = eval_curve(&curve, u)?;
                    let expected = eval_polynomial(&coeffs, u);
                    assert_point_abs(actual, expected, A4_TOL, "curve polynomial reproduction");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 200, "expected many checks, got {checked}");
    Ok(())
}

#[test]
fn surface_polynomial_reproduction_is_exact() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 21);
    let mut checked = 0_usize;
    for (deg_u, deg_v) in [(1, 1), (2, 3), (3, 3), (4, 2), (5, 5)] {
        for (extra_u, extra_v) in [(0, 0), (3, 4), (8, 6)] {
            let nu = deg_u + 1 + extra_u;
            let nv = deg_v + 1 + extra_v;
            let mult_u = if deg_u >= 2 && extra_u >= 2 { 2 } else { 1 };
            let mult_v = if deg_v >= 2 && extra_v >= 2 { 2 } else { 1 };
            let knots_u = clamped_knots(&mut rng, deg_u, nu, mult_u);
            let knots_v = clamped_knots(&mut rng, deg_v, nv, mult_v);
            let coeffs = random_surface_coeffs(&mut rng, deg_u, deg_v);
            let mut ctrl = Vec::with_capacity(nu * nv);
            for i in 0..nu {
                let u_args = &knots_u[i + 1..=i + deg_u];
                for j in 0..nv {
                    let v_args = &knots_v[j + 1..=j + deg_v];
                    ctrl.push(blossom_surface(&coeffs, deg_u, deg_v, u_args, v_args));
                }
            }
            let grid = ControlGrid::new(nu, nv, ctrl)?;
            let surface =
                BSplineSurface::new(deg_u, deg_v, knots_u.clone(), knots_v.clone(), grid)?;
            let mut us = vec![0.0, 1.0];
            us.extend(knots_u.iter().copied().filter(|&k| k > 0.0 && k < 1.0));
            for _ in 0..4 {
                us.push(rng.unit());
            }
            let mut vs = vec![0.0, 1.0];
            vs.extend(knots_v.iter().copied().filter(|&k| k > 0.0 && k < 1.0));
            for _ in 0..4 {
                vs.push(rng.unit());
            }
            for &u in &us {
                for &v in &vs {
                    let actual = eval_surface(&surface, u, v)?;
                    let expected = eval_surface_polynomial(&coeffs, deg_u, deg_v, u, v);
                    assert_point_abs(actual, expected, A4_TOL, "surface polynomial reproduction");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 500, "expected many checks, got {checked}");
    Ok(())
}

fn affine_point(point: [f64; 3], scale: [f64; 3], translate: [f64; 3]) -> [f64; 3] {
    [
        scale[0] * point[0] + translate[0],
        scale[1] * point[1] + translate[1],
        scale[2] * point[2] + translate[2],
    ]
}

fn affine_vector(vector: [f64; 3], scale: [f64; 3]) -> [f64; 3] {
    [
        scale[0] * vector[0],
        scale[1] * vector[1],
        scale[2] * vector[2],
    ]
}

#[test]
fn affine_invariance_curve_and_surface() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 30);
    let scale = [2.5, -0.75, 1.25];
    let translate = [3.0, -7.5, 0.25];
    let mut checked = 0_usize;
    for degree in 1..=MAX_DEGREE {
        let n_ctrl = degree + 4;
        for multiplicity in multiplicities(degree) {
            let case = random_curve_case(&mut rng, degree, n_ctrl, multiplicity);
            let curve = case.to_curve()?;
            let moved_ctrl: Vec<[f64; 3]> = case
                .ctrl
                .iter()
                .map(|&point| affine_point(point, scale, translate))
                .collect();
            let moved = BSplineCurve::new(degree, case.knots.clone(), moved_ctrl)?;
            for u in case.sample_parameters(&mut rng, 5) {
                let base = eval_curve(&curve, u)?;
                let expected = affine_point(base, scale, translate);
                assert_point_close_scaled(eval_curve(&moved, u)?, expected, A4_TOL, "curve affine");
                let base_d = eval_curve_derivs(&curve, u, 1)?.ders[1];
                let expected_d = affine_vector(base_d, scale);
                let moved_d = eval_curve_derivs(&moved, u, 1)?.ders[1];
                assert_point_close_scaled(moved_d, expected_d, A4_TOL, "curve derivative affine");
                checked += 1;
            }
        }
    }
    for (deg_u, deg_v) in [(1, 1), (3, 3), (5, 5)] {
        let mult_u = if deg_u >= 2 { 2 } else { 1 };
        let mult_v = if deg_v >= 2 { 2 } else { 1 };
        let case =
            random_surface_case(&mut rng, deg_u, deg_v, deg_u + 4, deg_v + 4, mult_u, mult_v);
        let surface = case.to_surface()?;
        let moved_ctrl: Vec<[f64; 3]> = case
            .ctrl
            .iter()
            .map(|&point| affine_point(point, scale, translate))
            .collect();
        let grid = ControlGrid::new(case.nu, case.nv, moved_ctrl)?;
        let moved = BSplineSurface::new(
            deg_u,
            deg_v,
            case.knots_u.clone(),
            case.knots_v.clone(),
            grid,
        )?;
        let mut params = vec![(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)];
        for _ in 0..5 {
            params.push((rng.unit(), rng.unit()));
        }
        for (u, v) in params {
            let base_point = eval_surface(&surface, u, v)?;
            let expected = affine_point(base_point, scale, translate);
            assert_point_close_scaled(
                eval_surface(&moved, u, v)?,
                expected,
                A4_TOL,
                "surface affine",
            );
            let base = eval_surface_first_derivs(&surface, u, v)?;
            let moved_derivs = eval_surface_first_derivs(&moved, u, v)?;
            assert_point_close_scaled(
                moved_derivs.point,
                affine_point(base.point, scale, translate),
                A4_TOL,
                "surface point affine",
            );
            assert_point_close_scaled(
                moved_derivs.du,
                affine_vector(base.du, scale),
                A4_TOL,
                "surface du affine",
            );
            assert_point_close_scaled(
                moved_derivs.dv,
                affine_vector(base.dv, scale),
                A4_TOL,
                "surface dv affine",
            );
            checked += 1;
        }
    }
    assert!(checked > 100, "expected many checks, got {checked}");
    Ok(())
}

#[test]
fn clamped_endpoints_interpolate_control_points() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 31);
    for degree in 1..=MAX_DEGREE {
        for multiplicity in multiplicities(degree) {
            let n_ctrl = (degree + 4).max(degree + 1 + multiplicity);
            let case = random_curve_case(&mut rng, degree, n_ctrl, multiplicity);
            let curve = case.to_curve()?;
            assert_point_abs(
                eval_curve(&curve, 0.0)?,
                case.ctrl[0],
                A4_TOL,
                "curve start",
            );
            assert_point_abs(
                eval_curve(&curve, 1.0)?,
                case.ctrl[n_ctrl - 1],
                A4_TOL,
                "curve end",
            );
            let nv = (degree + 4).max(degree + 1 + multiplicity);
            let surface_case = random_surface_case(
                &mut rng,
                degree,
                degree,
                n_ctrl,
                nv,
                multiplicity,
                multiplicity,
            );
            let surface = surface_case.to_surface()?;
            let corners = [
                (0.0, 0.0, surface_case.point(0, 0)),
                (0.0, 1.0, surface_case.point(0, nv - 1)),
                (1.0, 0.0, surface_case.point(n_ctrl - 1, 0)),
                (1.0, 1.0, surface_case.point(n_ctrl - 1, nv - 1)),
            ];
            for (u, v, expected) in corners {
                assert_point_abs(
                    eval_surface(&surface, u, v)?,
                    expected,
                    A4_TOL,
                    "surface corner interpolation",
                );
            }
        }
    }
    Ok(())
}

#[test]
fn surface_evaluation_and_derivatives_match_oracles() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 32);
    let mut checked = 0_usize;
    let pairs = [(1, 1), (1, 3), (2, 4), (3, 3), (4, 2), (5, 5), (5, 1)];
    for (deg_u, deg_v) in pairs {
        for (extra_u, extra_v) in [(0, 0), (3, 3), (8, 6)] {
            let mult_u = if deg_u >= 2 && extra_u >= 2 { 2 } else { 1 };
            let mult_v = if deg_v >= 2 && extra_v >= 2 { 2 } else { 1 };
            let nu = deg_u + 1 + extra_u;
            let nv = deg_v + 1 + extra_v;
            let case = random_surface_case(&mut rng, deg_u, deg_v, nu, nv, mult_u, mult_v);
            let surface = case.to_surface()?;
            let base_u = rng.unit();
            let base_v = rng.unit();
            let mut params = vec![(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)];
            for &knot in &case.knots_u[deg_u + 1..nu] {
                params.push((knot, base_v));
            }
            for &knot in &case.knots_v[deg_v + 1..nv] {
                params.push((base_u, knot));
            }
            for _ in 0..6 {
                params.push((rng.range(0.0, 1.0), rng.range(0.0, 1.0)));
            }
            for (u, v) in params {
                let point = eval_surface(&surface, u, v)?;
                let de_boor = oracle_de_boor_surface(&case, u, v);
                let basis = oracle_surface_position(&case, u, v);
                assert_point_abs(point, de_boor, A4_TOL, "surface de Boor oracle");
                assert_point_abs(point, basis, A4_TOL, "surface recursive basis oracle");
                let derivs = eval_surface_first_derivs(&surface, u, v)?;
                let oracle = oracle_surface_first_derivs(&case, u, v);
                assert_point_abs(derivs.point, point, A4_TOL, "first_derivs point");
                assert_point_abs(derivs.point, oracle.0, A4_TOL, "oracle point");
                assert_point_close_scaled(derivs.du, oracle.1, A3_TOL, "oracle du");
                assert_point_close_scaled(derivs.dv, oracle.2, A3_TOL, "oracle dv");
                let repeated = eval_surface_first_derivs(&surface, u, v)?;
                assert_eq!(derivs, repeated, "deterministic repeat");
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "expected many checks, got {checked}");
    Ok(())
}

struct DerivativeNet {
    points: Vec<[f64; 3]>,
    knots_u: Vec<f64>,
    knots_v: Vec<f64>,
    deg_u: usize,
    deg_v: usize,
    rows: usize,
    cols: usize,
}

fn derivative_net_u(case: &SurfaceCase) -> DerivativeNet {
    let net_rows = case.nu - 1;
    let net_cols = case.nv;
    let factor = small_f64(case.deg_u);
    let mut points = Vec::with_capacity(net_rows * net_cols);
    for i in 0..net_rows {
        let denom = case.knots_u[i + case.deg_u + 1] - case.knots_u[i + 1];
        let scale = if denom == 0.0 { 0.0 } else { factor / denom };
        for j in 0..net_cols {
            let a = case.point(i, j);
            let b = case.point(i + 1, j);
            let mut point = [0.0; 3];
            for (slot, (&bv, &av)) in point.iter_mut().zip(b.iter().zip(a.iter())) {
                *slot = scale * (bv - av);
            }
            points.push(point);
        }
    }
    DerivativeNet {
        points,
        knots_u: case.knots_u[1..case.knots_u.len() - 1].to_vec(),
        knots_v: case.knots_v.clone(),
        deg_u: case.deg_u - 1,
        deg_v: case.deg_v,
        rows: net_rows,
        cols: net_cols,
    }
}

fn derivative_net_v(case: &SurfaceCase) -> DerivativeNet {
    let net_rows = case.nu;
    let net_cols = case.nv - 1;
    let factor = small_f64(case.deg_v);
    let mut points = Vec::with_capacity(net_rows * net_cols);
    for i in 0..net_rows {
        for j in 0..net_cols {
            let denom = case.knots_v[j + case.deg_v + 1] - case.knots_v[j + 1];
            let scale = if denom == 0.0 { 0.0 } else { factor / denom };
            let a = case.point(i, j);
            let b = case.point(i, j + 1);
            let mut point = [0.0; 3];
            for (slot, (&bv, &av)) in point.iter_mut().zip(b.iter().zip(a.iter())) {
                *slot = scale * (bv - av);
            }
            points.push(point);
        }
    }
    DerivativeNet {
        points,
        knots_u: case.knots_u.clone(),
        knots_v: case.knots_v[1..case.knots_v.len() - 1].to_vec(),
        deg_u: case.deg_u,
        deg_v: case.deg_v - 1,
        rows: net_rows,
        cols: net_cols,
    }
}

fn oracle_surface_from_net(net: &DerivativeNet, u: f64, v: f64) -> [f64; 3] {
    let mut weights_u = vec![0.0; net.rows];
    for (i, slot) in weights_u.iter_mut().enumerate() {
        *slot = oracle_basis_deriv_order(i, net.deg_u, 0, u, &net.knots_u, net.rows);
    }
    let mut weights_v = vec![0.0; net.cols];
    for (j, slot) in weights_v.iter_mut().enumerate() {
        *slot = oracle_basis_deriv_order(j, net.deg_v, 0, v, &net.knots_v, net.cols);
    }
    let mut out = [0.0; 3];
    for (i, &wu) in weights_u.iter().enumerate() {
        for (j, &wv) in weights_v.iter().enumerate() {
            let weight = wu * wv;
            if let Some(&point) = net.points.get(i * net.cols + j) {
                for (slot, &c) in out.iter_mut().zip(point.iter()) {
                    *slot += weight * c;
                }
            }
        }
    }
    out
}

#[test]
fn surface_first_derivatives_match_derivative_control_nets() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(SEED + 24);
    let mut checked = 0_usize;
    for (deg_u, deg_v) in [(1, 1), (1, 3), (2, 2), (3, 1), (3, 3), (4, 2), (5, 5)] {
        for mult in [1_usize, 2] {
            let mult_u = if deg_u >= 2 { mult } else { 1 };
            let mult_v = if deg_v >= 2 { mult } else { 1 };
            let nu = (deg_u + 4).max(deg_u + 1 + mult_u);
            let nv = (deg_v + 4).max(deg_v + 1 + mult_v);
            let case = random_surface_case(&mut rng, deg_u, deg_v, nu, nv, mult_u, mult_v);
            let surface = case.to_surface()?;
            let along_horizontal = derivative_net_u(&case);
            let along_vertical = derivative_net_v(&case);
            let base_u = rng.unit();
            let base_v = rng.unit();
            let mut params = vec![(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)];
            for &knot in &case.knots_u[deg_u + 1..nu] {
                params.push((knot, base_v));
            }
            for &knot in &case.knots_v[deg_v + 1..nv] {
                params.push((base_u, knot));
            }
            for _ in 0..5 {
                params.push((rng.range(0.0, 1.0), rng.range(0.0, 1.0)));
            }
            for (u, v) in params {
                let derivs = eval_surface_first_derivs(&surface, u, v)?;
                let net_result_u = oracle_surface_from_net(&along_horizontal, u, v);
                let net_result_v = oracle_surface_from_net(&along_vertical, u, v);
                assert_point_close_scaled(derivs.du, net_result_u, A3_TOL, "du vs A13 net");
                assert_point_close_scaled(derivs.dv, net_result_v, A3_TOL, "dv vs A13 net");
                checked += 1;
            }
        }
    }
    assert!(checked > 150, "expected many checks, got {checked}");
    Ok(())
}

#[test]
fn edge_cases_are_finite_and_match_oracles() -> Result<(), Box<dyn Error>> {
    // Degree 1 piecewise-linear curve: each span is the chord between its two
    // control points and the derivative is the constant chord slope.
    let knots = vec![0.0, 0.0, 0.25, 0.5, 0.75, 1.0, 1.0];
    let ctrl = vec![
        [0.0, 0.0, 0.0],
        [1.0, 2.0, -1.0],
        [2.5, 1.0, 0.5],
        [3.0, -2.0, 2.0],
        [4.0, 0.5, 3.0],
    ];
    let linear = BSplineCurve::new(1, knots.clone(), ctrl.clone())?;
    for span in 1..=4 {
        let lower = knots[span];
        let upper = knots[span + 1];
        let a = ctrl[span - 1];
        let b = ctrl[span];
        let u = lower + 0.3 * (upper - lower);
        let t = (u - lower) / (upper - lower);
        let mut expected = [0.0; 3];
        let mut slope = [0.0; 3];
        for ((slot, &av), &bv) in expected.iter_mut().zip(a.iter()).zip(b.iter()) {
            *slot = (1.0 - t) * av + t * bv;
        }
        for ((slot, &av), &bv) in slope.iter_mut().zip(a.iter()).zip(b.iter()) {
            *slot = (bv - av) / (upper - lower);
        }
        assert_point_relative(eval_curve(&linear, u)?, expected, A4_TOL, "linear point");
        let derivative = eval_curve_derivs(&linear, u, 1)?.ders[1];
        assert_point_relative(derivative, slope, A3_TOL, "linear slope");
        assert_point_relative(eval_curve(&linear, lower)?, a, A4_TOL, "span start");
    }
    assert_point_relative(eval_curve(&linear, 1.0)?, ctrl[4], A4_TOL, "linear end");

    // Very uneven knot spacing (ratio 1e6).
    let uneven = uneven_curve_case();
    let uneven_curve = uneven.to_curve()?;
    let mut rng = SplitMix64::new(SEED + 40);
    for u in uneven.sample_parameters(&mut rng, 12) {
        let point = eval_curve(&uneven_curve, u)?;
        let de_boor = oracle_de_boor_curve(&uneven.ctrl, uneven.degree, &uneven.knots, u);
        let basis = oracle_curve_deriv_order(&uneven.ctrl, uneven.degree, &uneven.knots, u, 0);
        assert_point_relative(point, de_boor, A4_TOL, "uneven point de Boor");
        assert_point_relative(point, basis, A4_TOL, "uneven point basis");
        let derivs = eval_curve_derivs(&uneven_curve, u, 2)?;
        let d1 = oracle_curve_deriv_order(&uneven.ctrl, uneven.degree, &uneven.knots, u, 1);
        let d2 = oracle_curve_deriv_order(&uneven.ctrl, uneven.degree, &uneven.knots, u, 2);
        assert_point_relative(derivs.ders[1], d1, A3_TOL, "uneven first derivative");
        assert_point_relative(derivs.ders[2], d2, A3_TOL, "uneven second derivative");
        assert_eq!(
            eval_curve_derivs(&uneven_curve, u, 2)?,
            derivs,
            "uneven repeat"
        );
    }

    // Large and small finite control-point magnitudes (no cancellation).
    let base_knots = vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0];
    let base_ctrl: Vec<[f64; 3]> = (0..5)
        .map(|i| {
            let x = small_f64(i);
            [1.0 + x, 2.0 + 0.5 * x, 3.0 - 0.25 * x]
        })
        .collect();
    let base = BSplineCurve::new(3, base_knots.clone(), base_ctrl.clone())?;
    for scale in [1e-12_f64, 1e12_f64] {
        let scaled_ctrl: Vec<[f64; 3]> = base_ctrl
            .iter()
            .map(|&point| affine_vector(point, [scale; 3]))
            .collect();
        let scaled = BSplineCurve::new(3, base_knots.clone(), scaled_ctrl)?;
        for u in [0.0, 0.125, 0.5, 0.75, 1.0] {
            let expected = affine_vector(eval_curve(&base, u)?, [scale; 3]);
            let actual = eval_curve(&scaled, u)?;
            assert!(actual.iter().all(|value| value.is_finite()));
            assert_point_relative(actual, expected, A4_TOL, "magnitude point");
            let expected_d = affine_vector(eval_curve_derivs(&base, u, 1)?.ders[1], [scale; 3]);
            let actual_d = eval_curve_derivs(&scaled, u, 1)?.ders[1];
            assert_point_relative(actual_d, expected_d, A3_TOL, "magnitude derivative");
        }
    }
    Ok(())
}

#[test]
fn free_knot_functions_reject_invalid_inputs_and_report_exact_values() -> Result<(), Box<dyn Error>>
{
    let clamped = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let span = find_span(2, &clamped, 0.5)?;
    assert_eq!(span, 2);
    assert_eq!(
        basis_funs(span, 0.5, 2, &clamped)?,
        [0.25, 0.5, 0.25, 0.0, 0.0, 0.0]
    );
    let order_zero = basis_derivatives(span, 0.5, 2, 0, &clamped)?;
    assert_eq!(order_zero[0], [0.25, 0.5, 0.25, 0.0, 0.0, 0.0]);
    for row in order_zero.iter().skip(1) {
        assert_eq!(*row, [0.0; MAX_BASIS]);
    }

    assert!(matches!(
        find_span(0, &clamped, 0.5),
        Err(SplineError::UnsupportedDegree { degree: 0 })
    ));
    assert!(matches!(
        find_span(2, &[0.0, 0.0, 0.0, 1.0, 1.0], 0.5),
        Err(SplineError::KnotCount {
            expected: 6,
            actual: 5
        })
    ));
    assert!(matches!(
        find_span(2, &[0.0, 0.0, 0.0, f64::NAN, 1.0, 1.0], 0.5),
        Err(SplineError::NonFiniteKnot { index: 3 })
    ));
    assert!(matches!(
        find_span(2, &[0.0, 0.0, 0.0, 1.0, 0.5, 1.0], 0.5),
        Err(SplineError::DecreasingKnot { index: 4 })
    ));
    assert!(matches!(
        find_span(2, &[0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 1.0], 0.6),
        Err(SplineError::KnotMultiplicity {
            index: 6,
            multiplicity: 4
        })
    ));
    assert!(matches!(
        find_span(2, &[0.0, 0.0, 0.5, 0.5, 1.0, 1.0], 0.75),
        Err(SplineError::EmptyEndSpan { start: true })
    ));
    assert!(matches!(
        find_span(2, &[0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 1.0], 0.25),
        Err(SplineError::EmptyEndSpan { start: false })
    ));
    Ok(())
}

#[test]
fn free_knot_functions_validate_parameters_and_spans() -> Result<(), Box<dyn Error>> {
    let clamped = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let span = find_span(2, &clamped, 0.5)?;
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            find_span(2, &clamped, bad),
            Err(SplineError::NonFiniteParameter)
        ));
        assert!(matches!(
            basis_funs(span, bad, 2, &clamped),
            Err(SplineError::NonFiniteParameter)
        ));
        assert!(matches!(
            basis_derivatives(span, bad, 2, 1, &clamped),
            Err(SplineError::NonFiniteParameter)
        ));
    }
    for outside in [-1e-9, 1.0 + 1e-9] {
        assert!(matches!(
            find_span(2, &clamped, outside),
            Err(SplineError::ParameterOutsideDomain)
        ));
        assert!(matches!(
            basis_funs(span, outside, 2, &clamped),
            Err(SplineError::ParameterOutsideDomain)
        ));
    }
    assert!(matches!(
        basis_funs(1, 0.5, 2, &clamped),
        Err(SplineError::InvalidSpan { span: 1 })
    ));
    assert!(matches!(
        basis_funs(3, 0.5, 2, &clamped),
        Err(SplineError::InvalidSpan { span: 3 })
    ));
    let two_span_knots = vec![0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0];
    assert_eq!(find_span(2, &two_span_knots, 0.25)?, 2);
    assert!(matches!(
        basis_funs(3, 0.25, 2, &two_span_knots),
        Err(SplineError::InvalidSpan { span: 3 })
    ));
    assert!(matches!(
        basis_derivatives(3, 0.25, 2, 1, &two_span_knots),
        Err(SplineError::InvalidSpan { span: 3 })
    ));
    assert_eq!(find_span(2, &two_span_knots, 0.5)?, 3);
    let on_knot = basis_funs(3, 0.5, 2, &two_span_knots)?;
    assert_eq!(&on_knot[..3], &[0.5, 0.5, 0.0]);
    assert!(matches!(
        basis_funs(2, 0.5, 2, &two_span_knots),
        Err(SplineError::InvalidSpan { span: 2 })
    ));
    let empty_span_knots = vec![0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0];
    assert_eq!(find_span(2, &empty_span_knots, 0.5)?, 4);
    assert!(matches!(
        basis_funs(3, 0.5, 2, &empty_span_knots),
        Err(SplineError::InvalidSpan { span: 3 })
    ));
    assert!(matches!(
        basis_funs(2, 0.75, 2, &empty_span_knots),
        Err(SplineError::InvalidSpan { span: 2 })
    ));
    assert!(matches!(
        basis_derivatives(3, 0.5, 2, 1, &empty_span_knots),
        Err(SplineError::InvalidSpan { span: 3 })
    ));
    assert!(matches!(
        basis_derivatives(span, 0.5, 2, MAX_DERIV_ORDER + 1, &clamped),
        Err(SplineError::UnsupportedOrder { order: 7, max: 6 })
    ));
    assert!(matches!(
        basis_derivatives(span, 0.5, 0, 1, &clamped),
        Err(SplineError::UnsupportedDegree { degree: 0 })
    ));
    Ok(())
}

#[test]
fn curve_api_rejects_invalid_data_and_parameters() -> Result<(), Box<dyn Error>> {
    let ctrl = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0]];
    assert!(matches!(
        BSplineCurve::new(0, vec![0.0, 0.0, 1.0, 1.0], ctrl[..2].to_vec()),
        Err(SplineError::UnsupportedDegree { degree: 0 })
    ));
    assert!(matches!(
        BSplineCurve::new(6, vec![0.0; 14], vec![[0.0; 3]; 7]),
        Err(SplineError::UnsupportedDegree { degree: 6 })
    ));
    assert!(matches!(
        BSplineCurve::new(2, vec![0.0; 6], vec![[0.0; 3]; 2]),
        Err(SplineError::TooFewControlPoints {
            degree: 2,
            available: 2
        })
    ));
    assert!(matches!(
        BSplineCurve::new(2, vec![0.0; 7], ctrl.clone()),
        Err(SplineError::KnotCount {
            expected: 6,
            actual: 7
        })
    ));
    assert!(matches!(
        BSplineCurve::new(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![[0.0; 3], [f64::NAN, 0.0, 0.0], [2.0, 0.0, 0.0]]
        ),
        Err(SplineError::NonFiniteControlPoint { index: 1 })
    ));
    assert!(matches!(
        BSplineCurve::new(
            2,
            vec![0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 1.0],
            vec![[0.0; 3]; 5]
        ),
        Err(SplineError::KnotMultiplicity {
            index: 6,
            multiplicity: 4
        })
    ));

    let curve = BSplineCurve::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], ctrl)?;
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            eval_curve(&curve, bad),
            Err(SplineError::NonFiniteParameter)
        ));
        assert!(matches!(
            eval_curve_derivs(&curve, bad, 1),
            Err(SplineError::NonFiniteParameter)
        ));
    }
    for outside in [-1e-9, 1.0 + 1e-9] {
        assert!(matches!(
            eval_curve(&curve, outside),
            Err(SplineError::ParameterOutsideDomain)
        ));
        assert!(matches!(
            eval_curve_derivs(&curve, outside, 2),
            Err(SplineError::ParameterOutsideDomain)
        ));
    }
    assert!(matches!(
        eval_curve_derivs(&curve, 0.5, MAX_DERIV_ORDER + 1),
        Err(SplineError::UnsupportedOrder { order: 7, max: 6 })
    ));
    let max_order = eval_curve_derivs(&curve, 0.5, MAX_DERIV_ORDER)?;
    for row in max_order.ders.iter().skip(3) {
        assert_eq!(*row, [0.0; 3]);
    }
    let order_zero = eval_curve_derivs(&curve, 0.5, 0)?;
    assert_point_abs(
        order_zero.ders[0],
        eval_curve(&curve, 0.5)?,
        A4_TOL,
        "order zero",
    );
    for row in order_zero.ders.iter().skip(1) {
        assert_eq!(*row, [0.0; 3]);
    }
    Ok(())
}

#[test]
fn control_grid_and_surface_constructors_reject_invalid_data() -> Result<(), Box<dyn Error>> {
    let grid = ControlGrid::new(
        2,
        2,
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
    )?;
    assert!(matches!(
        ControlGrid::new(0, 2, Vec::new()),
        Err(SplineError::InvalidControlGrid {
            rows: 0,
            cols: 2,
            len: 0
        })
    ));
    assert!(matches!(
        ControlGrid::new(2, 0, Vec::new()),
        Err(SplineError::InvalidControlGrid {
            rows: 2,
            cols: 0,
            len: 0
        })
    ));
    assert!(matches!(
        ControlGrid::new(2, 2, vec![[0.0; 3]; 3]),
        Err(SplineError::InvalidControlGrid {
            rows: 2,
            cols: 2,
            len: 3
        })
    ));
    assert!(matches!(
        ControlGrid::new(
            2,
            2,
            vec![
                [0.0, 0.0, 0.0],
                [f64::INFINITY, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
            ]
        ),
        Err(SplineError::NonFiniteControlPoint { index: 1 })
    ));
    let knots = vec![0.0, 0.0, 1.0, 1.0];
    assert!(matches!(
        BSplineSurface::new(0, 1, knots.clone(), knots.clone(), grid.clone()),
        Err(SplineError::UnsupportedDegree { degree: 0 })
    ));
    assert!(matches!(
        BSplineSurface::new(1, 6, knots.clone(), knots.clone(), grid.clone()),
        Err(SplineError::UnsupportedDegree { degree: 6 })
    ));
    assert!(matches!(
        BSplineSurface::new(
            2,
            1,
            vec![0.0, 0.0, 0.0, 1.0, 1.0],
            knots.clone(),
            grid.clone()
        ),
        Err(SplineError::TooFewControlPoints {
            degree: 2,
            available: 2
        })
    ));
    assert!(matches!(
        BSplineSurface::new(
            1,
            1,
            vec![0.0, 0.0, 1.0, 1.0, 1.0],
            knots.clone(),
            grid.clone()
        ),
        Err(SplineError::KnotCount {
            expected: 4,
            actual: 5
        })
    ));
    assert!(matches!(
        BSplineSurface::new(1, 1, knots.clone(), vec![0.0, 0.0, 1.0], grid.clone()),
        Err(SplineError::KnotCount {
            expected: 4,
            actual: 3
        })
    ));
    assert!(BSplineSurface::new(1, 1, knots.clone(), knots.clone(), grid).is_ok());
    Ok(())
}

#[test]
fn surface_evaluation_rejects_invalid_parameters() -> Result<(), Box<dyn Error>> {
    let grid = ControlGrid::new(
        2,
        2,
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
    )?;
    let knots = vec![0.0, 0.0, 1.0, 1.0];
    let surface = BSplineSurface::new(1, 1, knots.clone(), knots.clone(), grid)?;
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            eval_surface(&surface, bad, 0.5),
            Err(SplineError::NonFiniteParameter)
        ));
        assert!(matches!(
            eval_surface(&surface, 0.5, bad),
            Err(SplineError::NonFiniteParameter)
        ));
        assert!(matches!(
            eval_surface_first_derivs(&surface, bad, 0.5),
            Err(SplineError::NonFiniteParameter)
        ));
        assert!(matches!(
            eval_surface_first_derivs(&surface, 0.5, bad),
            Err(SplineError::NonFiniteParameter)
        ));
    }
    assert!(matches!(
        eval_surface(&surface, -0.1, 0.5),
        Err(SplineError::ParameterOutsideDomain)
    ));
    assert!(matches!(
        eval_surface(&surface, 0.5, 1.1),
        Err(SplineError::ParameterOutsideDomain)
    ));
    assert!(matches!(
        eval_surface_first_derivs(&surface, 1.1, 0.5),
        Err(SplineError::ParameterOutsideDomain)
    ));
    assert!(matches!(
        eval_surface_first_derivs(&surface, 0.5, -0.1),
        Err(SplineError::ParameterOutsideDomain)
    ));
    Ok(())
}

#[test]
fn errors_display_and_implement_std_error() {
    let errors = [
        SplineError::UnsupportedDegree { degree: 0 },
        SplineError::TooFewControlPoints {
            degree: 2,
            available: 1,
        },
        SplineError::KnotCount {
            expected: 6,
            actual: 5,
        },
        SplineError::NonFiniteKnot { index: 3 },
        SplineError::DecreasingKnot { index: 4 },
        SplineError::KnotMultiplicity {
            index: 6,
            multiplicity: 4,
        },
        SplineError::EmptyEndSpan { start: true },
        SplineError::NonFiniteControlPoint { index: 1 },
        SplineError::InvalidControlGrid {
            rows: 2,
            cols: 2,
            len: 3,
        },
        SplineError::NonFiniteParameter,
        SplineError::ParameterOutsideDomain,
        SplineError::InvalidSpan { span: 2 },
        SplineError::UnsupportedOrder { order: 7, max: 6 },
    ];
    for error in errors {
        let text = format!("{error}");
        assert_ne!(text, "");
        let dynamic: &dyn Error = &error;
        assert_eq!(dynamic.to_string(), text);
        assert!(dynamic.source().is_none());
        let copied = error;
        assert_eq!(copied, error);
    }
}

#[test]
fn accessors_expose_validated_data() -> Result<(), Box<dyn Error>> {
    let knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let ctrl = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0]];
    let curve = BSplineCurve::new(2, knots.clone(), ctrl.clone())?;
    assert_eq!(curve.degree(), 2);
    assert_eq!(curve.knots(), knots.as_slice());
    assert_eq!(curve.ctrl(), ctrl.as_slice());
    assert_eq!(curve.domain(), (0.0, 1.0));
    let grid = ControlGrid::new(
        2,
        2,
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
    )?;
    assert_eq!(grid.rows(), 2);
    assert_eq!(grid.cols(), 2);
    assert_eq!(grid.points().len(), 4);
    assert_eq!(grid.get(0, 1), Some([1.0, 0.0, 0.0]));
    assert_eq!(grid.get(1, 0), Some([0.0, 1.0, 0.0]));
    assert_eq!(grid.get(2, 0), None);
    assert_eq!(grid.get(0, 2), None);
    let knots = vec![0.0, 0.0, 1.0, 1.0];
    let surface = BSplineSurface::new(1, 1, knots.clone(), knots.clone(), grid)?;
    assert_eq!(surface.deg_u(), 1);
    assert_eq!(surface.deg_v(), 1);
    assert_eq!(surface.knots_u(), knots.as_slice());
    assert_eq!(surface.knots_v(), knots.as_slice());
    assert_eq!(surface.ctrl().rows(), 2);
    assert_eq!(surface.ctrl().cols(), 2);
    assert_eq!(surface.domain_u(), (0.0, 1.0));
    assert_eq!(surface.domain_v(), (0.0, 1.0));
    Ok(())
}

const FIXTURE_JSON: &str = include_str!("fixtures/bspline_scipy.json");

fn json_f64(value: &Value, label: &str) -> Result<f64, Box<dyn Error>> {
    match value.as_f64() {
        Some(number) => Ok(number),
        None => Err(format!("{label}: expected a number").into()),
    }
}

fn json_usize(value: &Value, label: &str) -> Result<usize, Box<dyn Error>> {
    let Some(number) = value.as_u64() else {
        return Err(format!("{label}: expected an unsigned integer").into());
    };
    match usize::try_from(number) {
        Ok(number) => Ok(number),
        Err(_) => Err(format!("{label}: integer out of range").into()),
    }
}

fn json_field<'a>(object: &'a Value, name: &str, label: &str) -> Result<&'a Value, Box<dyn Error>> {
    match object.get(name) {
        Some(value) => Ok(value),
        None => Err(format!("{label}: missing field `{name}`").into()),
    }
}

fn json_f64_vec(value: &Value, label: &str) -> Result<Vec<f64>, Box<dyn Error>> {
    let Some(array) = value.as_array() else {
        return Err(format!("{label}: expected an array").into());
    };
    let mut out = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        out.push(json_f64(item, &format!("{label}[{index}]"))?);
    }
    Ok(out)
}

fn json_point(value: &Value, label: &str) -> Result<[f64; 3], Box<dyn Error>> {
    let Some(array) = value.as_array() else {
        return Err(format!("{label}: expected an array").into());
    };
    if array.len() != 3 {
        return Err(format!("{label}: expected 3 coordinates, got {}", array.len()).into());
    }
    let mut point = [0.0; 3];
    for (axis, (slot, item)) in point.iter_mut().zip(array.iter()).enumerate() {
        *slot = json_f64(item, &format!("{label}[{axis}]"))?;
    }
    Ok(point)
}

fn json_points(value: &Value, label: &str) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    let Some(array) = value.as_array() else {
        return Err(format!("{label}: expected an array").into());
    };
    let mut out = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        out.push(json_point(item, &format!("{label}[{index}]"))?);
    }
    Ok(out)
}

#[test]
fn scipy_fixture_values_and_derivatives_match() -> Result<(), Box<dyn Error>> {
    let root: Value = serde_json::from_str(FIXTURE_JSON)?;
    assert_eq!(
        json_field(&root, "generator", "root")?.as_str(),
        Some("scipy")
    );
    assert_eq!(json_field(&root, "scipy", "root")?.as_str(), Some("1.18.1"));
    assert_eq!(json_field(&root, "numpy", "root")?.as_str(), Some("2.3.3"));
    assert_eq!(
        json_usize(json_field(&root, "seed", "root")?, "root.seed")?,
        20_261_214
    );
    let Some(cases) = json_field(&root, "cases", "root")?.as_array() else {
        return Err("root.cases: expected an array".into());
    };
    assert_eq!(cases.len(), 25);
    let mut checked_values = 0_usize;
    let mut checked_derivatives = 0_usize;
    for (case_index, case) in cases.iter().enumerate() {
        let label = format!("cases[{case_index}]");
        let degree = json_usize(
            json_field(case, "degree", &label)?,
            &format!("{label}.degree"),
        )?;
        let knots = json_f64_vec(
            json_field(case, "knots", &label)?,
            &format!("{label}.knots"),
        )?;
        let ctrl = json_points(
            json_field(case, "control_points", &label)?,
            &format!("{label}.control_points"),
        )?;
        let curve = BSplineCurve::new(degree, knots, ctrl)?;
        let value_u = json_f64_vec(
            json_field(case, "value_u", &label)?,
            &format!("{label}.value_u"),
        )?;
        let values = json_points(
            json_field(case, "value", &label)?,
            &format!("{label}.value"),
        )?;
        assert_eq!(value_u.len(), values.len(), "{label}: value array length");
        for (u, expected) in value_u.iter().zip(values.iter()) {
            let actual = eval_curve(&curve, *u)?;
            assert_point_abs(actual, *expected, FIXTURE_VALUE_TOL, "scipy value");
            assert_eq!(actual, eval_curve(&curve, *u)?, "scipy value repeat");
            checked_values += 1;
        }
        let deriv_u = json_f64_vec(
            json_field(case, "deriv_u", &label)?,
            &format!("{label}.deriv_u"),
        )?;
        let d1 = json_points(json_field(case, "d1", &label)?, &format!("{label}.d1"))?;
        assert_eq!(deriv_u.len(), d1.len(), "{label}: d1 array length");
        let d2 = match case.get("d2") {
            Some(value) if !value.is_null() => Some(json_points(value, &format!("{label}.d2"))?),
            _ => None,
        };
        assert_eq!(degree >= 2, d2.is_some(), "{label}: d2 presence");
        for (index, (u, expected_d1)) in deriv_u.iter().zip(d1.iter()).enumerate() {
            let derivs = eval_curve_derivs(&curve, *u, 2)?;
            assert_point_abs(
                derivs.ders[0],
                eval_curve(&curve, *u)?,
                A4_TOL,
                "scipy d0 equals point",
            );
            assert_point_abs(derivs.ders[1], *expected_d1, FIXTURE_DERIV_TOL, "scipy d1");
            if let Some(d2_values) = &d2 {
                let Some(expected_d2) = d2_values.get(index) else {
                    return Err(format!("{label}.d2: missing index {index}").into());
                };
                assert_point_abs(derivs.ders[2], *expected_d2, FIXTURE_DERIV_TOL, "scipy d2");
            }
            checked_derivatives += 1;
        }
    }
    assert!(
        checked_values > 5_000,
        "expected >5000 values, got {checked_values}"
    );
    assert_eq!(checked_derivatives, 5_000);
    Ok(())
}
