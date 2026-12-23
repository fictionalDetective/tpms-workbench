// SPDX-License-Identifier: Apache-2.0

//! Geometric fit-error estimation (N5) and bounded control-point refinement.
//!
//! Implements decision D-024 and algorithm dossiers N5 and A12. The fitted
//! surface is evaluated on a grid four times denser than the sample grid and
//! the distance estimate `abs(f(S) - level) / ||grad f(S)||` is computed at
//! every dense node. While the maximum estimate exceeds `FitOpts::tolerance`,
//! two control points are added in each direction by inserting knots into all
//! four boundary curves with Boehm's algorithm (A12) and the patch is refit.
//! The loop stops at the per-direction `FitOpts::max_control_points` budget
//! and returns `FitError::ToleranceNotMet` with the achieved report; a patch
//! that misses tolerance is never returned as `Ok`.
//!
//! All arithmetic is deterministic, non-fused scalar `f64` in fixed row-major
//! order. No `unsafe`, `unwrap`, `expect` or panicking data-dependent indexing
//! is used.

use tpms_trace::{DEFAULT_MIN_GRADIENT, SampleGrid, SurfaceSpec};

use crate::bspline::{BSplineCurve, BSplineSurface, SplineError, eval_surface};
use crate::fit::{FitError, FitOpts, FitReport, f64_from_usize, validate_options};
use crate::surface::{
    PatchEdges, fit_patch_candidate, validate_edge_corners, validate_edge_curves, validate_edges,
    validate_grid,
};

/// Hard upper bound on the number of nodes in one error-estimate grid.
pub const MAX_ERROR_ESTIMATE_SAMPLES: usize = 4_000_000;

/// Geometric error estimate of a fitted surface over a dense parameter grid.
///
/// Produced by [`estimate_patch_error`]. `max_error` and `mean_error` are the
/// maximum and arithmetic mean of `abs(f(S) - level) / ||grad f(S)||` over
/// `samples = resolution.0 * resolution.1` row-major nodes, in field
/// coordinate units. `worst_parameter` and `worst_parameter_v` locate the
/// first strict maximum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PatchErrorEstimate {
    /// Maximum per-node geometric distance estimate.
    pub max_error: f64,
    /// Arithmetic mean of the per-node geometric distance estimates.
    pub mean_error: f64,
    /// Number of dense-grid nodes evaluated (`dense_u * dense_v`).
    pub samples: usize,
    /// `u` parameter of the first row-major maximum.
    pub worst_parameter: f64,
    /// `v` parameter of the first row-major maximum.
    pub worst_parameter_v: f64,
}

/// Validates a dense estimator resolution and returns its checked node count.
fn validate_estimate_resolution(nu: usize, nv: usize) -> Result<usize, FitError> {
    if nu < 2 || nv < 2 {
        return Err(FitError::InvalidEstimateResolution { nu, nv });
    }
    let Some(count) = nu.checked_mul(nv) else {
        return Err(FitError::InvalidEstimateResolution { nu, nv });
    };
    if count > MAX_ERROR_ESTIMATE_SAMPLES {
        return Err(FitError::InvalidEstimateResolution { nu, nv });
    }
    Ok(count)
}

/// Estimates the geometric error of `surface` against the level set in `spec`
/// on a `resolution = (dense_u, dense_v)` uniform parameter grid (N5;
/// `docs/algorithms/n5-fit-error-estimator-and-refinement.md`).
///
/// At each node in row-major `(i, j)` order, with `u = i / (dense_u - 1)` and
/// `v = j / (dense_v - 1)`, the surface point `S = S(u, v)` is evaluated with
/// A4 and the estimate is `abs(f(S) - spec.level) / ||grad f(S)||`. The
/// gradient norm uses the overflow-safe `hypot` chain and must be finite and
/// at least `1e-6` (`tpms_trace::DEFAULT_MIN_GRADIENT`). The first strict
/// maximum in row-major order supplies `worst_parameter` and
/// `worst_parameter_v`; the mean is the fixed-order sum divided by
/// `dense_u * dense_v`.
///
/// `spec.tol` is not used by the estimator; it belongs to P1-13 sampling.
/// The estimate is first-order distance information, not an exact
/// nearest-point distance.
///
/// # Errors
///
/// Returns [`FitError::InvalidLevel`] when `spec.level` is not finite,
/// [`FitError::InvalidEstimateResolution`] when either side is below 2, the
/// product overflows, or the product exceeds [`MAX_ERROR_ESTIMATE_SAMPLES`],
/// [`FitError::Spline`] when surface evaluation fails,
/// [`FitError::FieldEvaluation`] when field value or gradient evaluation
/// fails, [`FitError::NonFiniteField`] when the field value, gradient or
/// gradient norm is not finite, [`FitError::DegenerateGradient`] when the
/// finite gradient norm is non-positive or below `1e-6`, and
/// [`FitError::NonFiniteError`] when a residual, error, running sum or mean is
/// not finite.
pub fn estimate_patch_error(
    surface: &BSplineSurface,
    spec: &SurfaceSpec<'_>,
    resolution: (usize, usize),
) -> Result<PatchErrorEstimate, FitError> {
    if !spec.level.is_finite() {
        return Err(FitError::InvalidLevel { level: spec.level });
    }
    let (dense_u, dense_v) = resolution;
    let count = validate_estimate_resolution(dense_u, dense_v)?;
    let Some(last_u) = dense_u.checked_sub(1) else {
        return Err(FitError::InvalidEstimateResolution {
            nu: dense_u,
            nv: dense_v,
        });
    };
    let Some(last_v) = dense_v.checked_sub(1) else {
        return Err(FitError::InvalidEstimateResolution {
            nu: dense_u,
            nv: dense_v,
        });
    };

    let mut sum = 0.0;
    let mut max_error = 0.0;
    let mut worst_u = 0.0;
    let mut worst_v = 0.0;
    for i in 0..dense_u {
        let u = f64_from_usize(i) / f64_from_usize(last_u);
        for j in 0..dense_v {
            let v = f64_from_usize(j) / f64_from_usize(last_v);
            let sample = i
                .checked_mul(dense_v)
                .and_then(|base| base.checked_add(j))
                .ok_or(FitError::IndexOverflow)?;
            let point = eval_surface(surface, u, v).map_err(FitError::Spline)?;
            let value = spec
                .field
                .eval(point)
                .map_err(|_| FitError::FieldEvaluation { sample })?;
            if !value.is_finite() {
                return Err(FitError::NonFiniteField { sample });
            }
            let gradient = spec
                .field
                .grad(point)
                .map_err(|_| FitError::FieldEvaluation { sample })?;
            let [gx, gy, gz] = gradient;
            if !gradient.iter().all(|component| component.is_finite()) {
                return Err(FitError::NonFiniteField { sample });
            }
            let gradient_norm = gx.hypot(gy).hypot(gz);
            if !gradient_norm.is_finite() {
                return Err(FitError::NonFiniteField { sample });
            }
            if gradient_norm <= 0.0 || gradient_norm < DEFAULT_MIN_GRADIENT {
                return Err(FitError::DegenerateGradient {
                    sample,
                    gradient_norm,
                });
            }
            let residual = (value - spec.level).abs();
            if !residual.is_finite() {
                return Err(FitError::NonFiniteError { sample });
            }
            let error = residual / gradient_norm;
            if !error.is_finite() {
                return Err(FitError::NonFiniteError { sample });
            }
            if error > max_error {
                max_error = error;
                worst_u = u;
                worst_v = v;
            }
            sum += error;
            if !sum.is_finite() {
                return Err(FitError::NonFiniteError { sample });
            }
        }
    }
    let mean_error = sum / f64_from_usize(count);
    if !mean_error.is_finite() {
        return Err(FitError::NonFiniteError {
            sample: count.saturating_sub(1),
        });
    }
    Ok(PatchErrorEstimate {
        max_error,
        mean_error,
        samples: count,
        worst_parameter: worst_u,
        worst_parameter_v: worst_v,
    })
}

/// Finds the strict span `U_k < u < U_{k+1}`; when `u` equals an existing
/// knot, reports that knot's span index in `InvalidSpan`.
fn find_strict_span(knots: &[f64], u: f64) -> Result<usize, SplineError> {
    let mut found: Option<usize> = None;
    let mut fallback_span = 0_usize;
    for k in 0..knots.len().saturating_sub(1) {
        let (Some(&low), Some(&high)) = (knots.get(k), knots.get(k + 1)) else {
            continue;
        };
        if low < u && u < high {
            found = Some(k);
            break;
        }
        if low.to_bits() == u.to_bits() {
            fallback_span = k;
        }
    }
    found.ok_or(SplineError::InvalidSpan {
        span: fallback_span,
    })
}

/// Returns `knots` with `u` inserted after `knots[k]`.
fn insert_knot_value(knots: &[f64], k: usize, u: f64) -> Result<Vec<f64>, SplineError> {
    let Some(capacity) = knots.len().checked_add(1) else {
        return Err(SplineError::InvalidSpan { span: k });
    };
    let Some(head) = knots.get(..=k) else {
        return Err(SplineError::InvalidSpan { span: k });
    };
    let Some(tail) = knots.get(k + 1..) else {
        return Err(SplineError::InvalidSpan { span: k });
    };
    let mut new_knots = Vec::with_capacity(capacity);
    new_knots.extend_from_slice(head);
    new_knots.push(u);
    new_knots.extend_from_slice(tail);
    Ok(new_knots)
}

/// Applies the A12 Boehm control-point formula for span `k` and knot `u`.
fn insert_knot_controls(
    p: usize,
    k: usize,
    u: f64,
    knots: &[f64],
    ctrl: &[[f64; 3]],
) -> Result<Vec<[f64; 3]>, SplineError> {
    let Some(head_end) = k.checked_sub(p) else {
        return Err(SplineError::InvalidSpan { span: k });
    };
    let Some(new_len) = ctrl.len().checked_add(1) else {
        return Err(SplineError::InvalidSpan { span: k });
    };
    let mut new_ctrl = vec![[0.0; 3]; new_len];
    for i in 0..=head_end {
        let Some(&point) = ctrl.get(i) else {
            return Err(SplineError::TooFewControlPoints {
                degree: p,
                available: ctrl.len(),
            });
        };
        let Some(slot) = new_ctrl.get_mut(i) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        *slot = point;
    }
    for i in (head_end + 1)..=k {
        let Some(prev_idx) = i.checked_sub(1) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        let Some(up_idx) = i.checked_add(p) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        let (Some(&u_i), Some(&u_up)) = (knots.get(i), knots.get(up_idx)) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        let denominator = u_up - u_i;
        if !denominator.is_finite() || denominator <= 0.0 {
            return Err(SplineError::InvalidSpan { span: k });
        }
        let alpha = (u - u_i) / denominator;
        if !alpha.is_finite() {
            return Err(SplineError::InvalidSpan { span: k });
        }
        let (Some(&p_i), Some(&p_prev)) = (ctrl.get(i), ctrl.get(prev_idx)) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        let mut blended = [0.0; 3];
        for coordinate in 0..3 {
            let (Some(&current), Some(&previous), Some(current_slot)) = (
                p_i.get(coordinate),
                p_prev.get(coordinate),
                blended.get_mut(coordinate),
            ) else {
                return Err(SplineError::InvalidSpan { span: k });
            };
            let value = alpha * current + (1.0 - alpha) * previous;
            if !value.is_finite() {
                return Err(SplineError::NonFiniteControlPoint { index: i });
            }
            *current_slot = value;
        }
        let Some(slot) = new_ctrl.get_mut(i) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        *slot = blended;
    }
    for i in (k + 1)..=ctrl.len() {
        let Some(prev_idx) = i.checked_sub(1) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        let Some(&point) = ctrl.get(prev_idx) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        let Some(slot) = new_ctrl.get_mut(i) else {
            return Err(SplineError::InvalidSpan { span: k });
        };
        *slot = point;
    }
    Ok(new_ctrl)
}

/// Boehm single-knot insertion (A12;
/// `docs/algorithms/a12-boehm-knot-insertion.md`).
///
/// Inserts `u` into a validated clamped unit-domain curve and returns the new
/// curve with one additional control point. `u` must lie strictly inside
/// `(0, 1)` and strictly inside one existing distinct-knot span.
pub(crate) fn insert_knot(curve: &BSplineCurve, u: f64) -> Result<BSplineCurve, SplineError> {
    if !u.is_finite() {
        return Err(SplineError::NonFiniteParameter);
    }
    if u <= 0.0 || u >= 1.0 {
        return Err(SplineError::ParameterOutsideDomain);
    }
    let p = curve.degree();
    let knots = curve.knots();
    let ctrl = curve.ctrl();
    let k = find_strict_span(knots, u)?;
    if k < p {
        return Err(SplineError::InvalidSpan { span: k });
    }
    let new_knots = insert_knot_value(knots, k, u)?;
    let new_ctrl = insert_knot_controls(p, k, u, knots, ctrl)?;
    BSplineCurve::new(p, new_knots, new_ctrl)
}

/// Finds the midpoint of the widest distinct-knot span in `(0, 1)`; the
/// lowest span index wins a width tie.
fn widest_span_midpoint(curve: &BSplineCurve) -> Result<f64, SplineError> {
    let knots = curve.knots();
    let mut best: Option<(f64, usize)> = None;
    let mut best_width = 0.0;
    for k in 0..knots.len().saturating_sub(1) {
        let (Some(&low), Some(&high)) = (knots.get(k), knots.get(k + 1)) else {
            continue;
        };
        if low < 0.0 || low > 1.0 || high > 1.0 || high <= low {
            continue;
        }
        let width = high - low;
        if width > best_width {
            best_width = width;
            best = Some((low, k));
        }
    }
    let Some((low, span)) = best else {
        return Err(SplineError::InvalidSpan { span: 0 });
    };
    let Some(&high) = knots.get(span + 1) else {
        return Err(SplineError::InvalidSpan { span });
    };
    let mid = low + (high - low) / 2.0;
    if !mid.is_finite() || mid <= low || mid >= high {
        return Err(SplineError::InvalidSpan { span });
    }
    Ok(mid)
}

/// Inserts the same two knots into a paired edge curve pair, raising the
/// shared control count by two while keeping both knot vectors bit-identical.
fn refine_curve_pair(
    first: &BSplineCurve,
    second: &BSplineCurve,
) -> Result<(BSplineCurve, BSplineCurve), FitError> {
    let mut a = first.clone();
    let mut b = second.clone();
    for _ in 0..2 {
        let u = widest_span_midpoint(&a).map_err(FitError::Spline)?;
        a = insert_knot(&a, u).map_err(FitError::Spline)?;
        b = insert_knot(&b, u).map_err(FitError::Spline)?;
    }
    Ok((a, b))
}

/// Refines all four patch edge curves by two control points per direction
/// (A12; `docs/algorithms/a12-boehm-knot-insertion.md`).
///
/// Validates common degree, paired bitwise knot vectors and control counts,
/// exact `[0, 1]` clamping and bitwise shared corners with the D-023 edge
/// errors, then inserts two deterministic widest-span midpoint knots into
/// `c0`/`c1` (identical knots) and two into `d0`/`d1` (identical knots). The
/// first and last control points of every curve and the shared corners are
/// unchanged bitwise. Two calls starting from bitwise-identical edges return
/// bit-identical results, and refining the same shared curve for two
/// neighbours keeps their copies bit-identical.
///
/// # Errors
///
/// Returns [`FitError::EdgeDegreeMismatch`],
/// [`FitError::EdgeControlCountMismatch`], [`FitError::EdgeKnotMismatch`],
/// [`FitError::EdgeNotClamped`] or [`FitError::CornerMismatch`] for invalid
/// edge inputs, and [`FitError::Spline`] if Boehm insertion or curve
/// validation fails.
pub fn refine_patch_edges(edges: &PatchEdges) -> Result<PatchEdges, FitError> {
    let degree = edges.c0.degree();
    validate_edge_curves(edges, degree)?;
    validate_edge_corners(edges)?;
    let (c0, c1) = refine_curve_pair(&edges.c0, &edges.c1)?;
    let (d0, d1) = refine_curve_pair(&edges.d0, &edges.d1)?;
    Ok(PatchEdges { c0, c1, d0, d1 })
}

/// Fits a patch and refines its control counts until the dense geometric
/// error estimate meets `opts.tolerance` or the control-point budget is
/// exhausted (N5/A12; `docs/algorithms/n5-fit-error-estimator-and-refinement.md`,
/// D-024).
///
/// Starting from the supplied `edges`, each candidate is fitted with the same
/// fixed-boundary A11 solver as [`crate::fit_patch`] and evaluated with
/// [`estimate_patch_error`] on the four-times-denser grid
/// `(4*(g.nu - 1) + 1, 4*(g.nv - 1) + 1)`. The returned [`FitReport`] carries
/// the dense estimate (`max_error`, `mean_error`, `worst_parameter`,
/// `worst_parameter_v`), the candidate's `control_points = n_u * n_v`, and
/// `iterations` equal to the number of candidate fits attempted. A candidate
/// is accepted only when `max_error <= opts.tolerance`. Otherwise, if adding
/// two control points in either direction would exceed
/// `opts.max_control_points`, the call returns
/// [`FitError::ToleranceNotMet`] with the final candidate's achieved report;
/// a bad patch is never returned as `Ok`. Otherwise [`refine_patch_edges`]
/// inserts the next two knots per direction and the loop refits.
///
/// `opts.max_control_points` is a per-direction cap, and the initial edge
/// counts must already fit inside it. `opts.min_control_points`,
/// `opts.parameterization` and `spec.tol` are validated or accepted by the
/// existing option rules but do not change the supplied-edge starting counts
/// or the tolerance; the supplied edges are authoritative and
/// `opts.tolerance` is `eps`.
///
/// # Errors
///
/// Returns [`FitError`] for invalid options, grid, edges, `spec.level`, the
/// derived dense resolution, or initial edge counts over budget, any A11
/// candidate-fit error, any estimator error, or
/// [`FitError::ToleranceNotMet`] when the budget is exhausted before the
/// dense error estimate reaches tolerance.
pub fn fit_patch_refined(
    g: &SampleGrid,
    edges: &PatchEdges,
    spec: &SurfaceSpec<'_>,
    opts: &FitOpts,
) -> Result<(BSplineSurface, FitReport), FitError> {
    validate_options(opts)?;
    validate_grid(g)?;
    validate_edges(g, edges, opts.degree)?;
    if !spec.level.is_finite() {
        return Err(FitError::InvalidLevel { level: spec.level });
    }
    let Some(last_u) = g.nu.checked_sub(1) else {
        return Err(FitError::InvalidSampleGrid {
            nu: g.nu,
            nv: g.nv,
            len: g.points.len(),
        });
    };
    let Some(last_v) = g.nv.checked_sub(1) else {
        return Err(FitError::InvalidSampleGrid {
            nu: g.nu,
            nv: g.nv,
            len: g.points.len(),
        });
    };
    let dense_u = last_u
        .checked_mul(4)
        .and_then(|value| value.checked_add(1))
        .ok_or(FitError::IndexOverflow)?;
    let dense_v = last_v
        .checked_mul(4)
        .and_then(|value| value.checked_add(1))
        .ok_or(FitError::IndexOverflow)?;
    validate_estimate_resolution(dense_u, dense_v)?;
    let initial_u = edges.c0.ctrl().len();
    let initial_v = edges.d0.ctrl().len();
    if initial_u > opts.max_control_points || initial_v > opts.max_control_points {
        return Err(FitError::InitialControlPointsOverBudget {
            u: initial_u,
            v: initial_v,
            max: opts.max_control_points,
        });
    }

    let mut current = edges.clone();
    let mut iterations = 1_usize;
    loop {
        let (surface, _sample_report) = fit_patch_candidate(g, &current, opts)?;
        let estimate = estimate_patch_error(&surface, spec, (dense_u, dense_v))?;
        let n_u = current.c0.ctrl().len();
        let n_v = current.d0.ctrl().len();
        let control_points = n_u.checked_mul(n_v).ok_or(FitError::IndexOverflow)?;
        let report = FitReport {
            max_error: estimate.max_error,
            mean_error: estimate.mean_error,
            control_points,
            iterations,
            worst_parameter: estimate.worst_parameter,
            worst_parameter_v: estimate.worst_parameter_v,
        };
        if report.max_error <= opts.tolerance {
            return Ok((surface, report));
        }
        let (Some(next_u), Some(next_v)) = (n_u.checked_add(2), n_v.checked_add(2)) else {
            return Err(FitError::ToleranceNotMet { report });
        };
        if next_u > opts.max_control_points || next_v > opts.max_control_points {
            return Err(FitError::ToleranceNotMet { report });
        }
        current = refine_patch_edges(&current)?;
        iterations = iterations.checked_add(1).ok_or(FitError::IndexOverflow)?;
    }
}
