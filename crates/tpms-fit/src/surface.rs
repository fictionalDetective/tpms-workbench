// SPDX-License-Identifier: Apache-2.0

//! Fixed-boundary tensor-product surface fit with a separable banded solve.
//!
//! Implements algorithm A11 approved in
//! `docs/algorithms/a11-fixed-boundary-surface-fit.md` and decision D-023
//! (`docs/decisions/D-023-fixed-boundary-surface-fit.md`). Boundary control
//! points are copied bitwise from the four supplied clamped unit-domain edge
//! curves; only the interior controls are solved, using two small banded
//! Cholesky factors (A9/A10) each assembled and factored once and reused for
//! every column/row and coordinate. All arithmetic is deterministic scalar,
//! non-fused `f64` in fixed loop order.

use tpms_trace::{BoundaryCurve, SampleGrid, SurfaceSpec};

use crate::bspline::{
    BSplineCurve, BSplineSurface, ControlGrid, MAX_BASIS, SplineError, eval_surface, find_span_core,
};
use crate::fit::{
    FitError, FitOpts, FitReport, band_add, banded_cholesky_factor, basis_funs_fast,
    chord_distance, f64_from_usize, validate_options,
};

/// Boundary curves of a patch in D-018/D-022 order and direction.
///
/// All four curves must be clamped to the exact unit domain `[0, 1]`, have
/// degree `FitOpts::degree`, and agree bitwise at their shared corners and in
/// paired knots/control counts: `c0`/`c1` span the `u` direction at `v = 0`
/// and `v = 1`; `d0`/`d1` span the `v` direction at `u = 0` and `u = 1`.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchEdges {
    /// `c0`: `u`-direction boundary at `v = 0`, from corner 0 to corner 1.
    pub c0: BSplineCurve,
    /// `c1`: `u`-direction boundary at `v = 1`, from corner 2 to corner 3.
    pub c1: BSplineCurve,
    /// `d0`: `v`-direction boundary at `u = 0`, from corner 0 to corner 2.
    pub d0: BSplineCurve,
    /// `d1`: `v`-direction boundary at `u = 1`, from corner 1 to corner 3.
    pub d1: BSplineCurve,
}

/// Fits a clamped tensor-product B-spline surface to a uniform sample grid
/// while holding the boundary controls at the supplied edge curves
/// (A11; `docs/algorithms/a11-fixed-boundary-surface-fit.md`, D-023).
///
/// The surface has degree `opts.degree` in both directions, knots
/// `edges.c0.knots()` in `u` and `edges.d0.knots()` in `v`, and a control grid
/// of `c0.ctrl().len()` rows by `d0.ctrl().len()` columns. Boundary controls
/// are copied bitwise from `PatchEdges`; the interior controls are the
/// separable least-squares solution. The returned [`FitReport`] evaluates the
/// fitted surface at all `nu * nv` sample-grid parameters in input units,
/// with `iterations = 1` and the first row-major worst `(u, v)`. If the
/// maximum error exceeds `opts.tolerance`, [`FitError::ToleranceNotMet`]
/// carries the achieved report and no surface is returned.
///
/// `s` is accepted for the guide section 20 signature; the single fit does
/// not read or validate the field in [`SurfaceSpec`]. Use [`crate::fit_patch_refined`]
/// for the P1-15/N5 dense-grid geometric estimator and refinement loop.
///
/// # Errors
///
/// Returns [`FitError`] for invalid [`FitOpts`], an invalid sample grid,
/// non-finite grid points, edge degree/control-count/knot/clamping/corner
/// mismatches (including bitwise `-0.0`/`0.0` differences), a B-spline
/// validation failure, a non-positive-definite or ill-conditioned A9/A10
/// banded Gram factor, non-finite residuals/right-hand sides/solutions/report
/// values, or [`FitError::ToleranceNotMet`].
pub fn fit_patch(
    g: &SampleGrid,
    edges: &PatchEdges,
    _s: &SurfaceSpec<'_>,
    o: &FitOpts,
) -> Result<(BSplineSurface, FitReport), FitError> {
    let (surface, report) = fit_patch_candidate(g, edges, o)?;
    if report.max_error <= o.tolerance {
        Ok((surface, report))
    } else {
        Err(FitError::ToleranceNotMet { report })
    }
}

/// Runs one deterministic fixed-boundary fit (A11) and evaluates the
/// sample-grid Euclidean report without applying the tolerance gate.
///
/// This is the shared candidate solver for [`fit_patch`] and the P1-15
/// refinement loop, which accepts or rejects a candidate on the dense
/// geometric estimator instead of the sample-grid Euclidean error.
pub(crate) fn fit_patch_candidate(
    g: &SampleGrid,
    edges: &PatchEdges,
    o: &FitOpts,
) -> Result<(BSplineSurface, FitReport), FitError> {
    validate_options(o)?;
    validate_grid(g)?;
    validate_edges(g, edges, o.degree)?;

    let n_u = edges.c0.ctrl().len();
    let n_v = edges.d0.ctrl().len();
    let total = n_u.checked_mul(n_v).ok_or(FitError::IndexOverflow)?;
    let knots_u = edges.c0.knots().to_vec();
    let knots_v = edges.d0.knots().to_vec();
    let geometry = FitGeometry {
        n_u,
        n_v,
        mu: n_u.checked_sub(2).ok_or(FitError::IndexOverflow)?,
        mv: n_v.checked_sub(2).ok_or(FitError::IndexOverflow)?,
        degree: o.degree,
        knots_u: &knots_u,
        knots_v: &knots_v,
        sample_last_u: g.nu.checked_sub(1).ok_or_else(|| invalid_grid(g))?,
        sample_last_v: g.nv.checked_sub(1).ok_or_else(|| invalid_grid(g))?,
    };
    let mut ctrl = vec![[0.0; 3]; total];
    copy_boundary_controls(&mut ctrl, edges, n_u, n_v)?;
    if geometry.mu > 0 && geometry.mv > 0 {
        solve_interior(g, &mut ctrl, &geometry)?;
    }

    let grid = ControlGrid::new(n_u, n_v, ctrl).map_err(FitError::Spline)?;
    let surface = BSplineSurface::new(o.degree, o.degree, knots_u, knots_v, grid)
        .map_err(FitError::Spline)?;
    let report = evaluate_surface_report(g, &surface)?;
    Ok((surface, report))
}

fn invalid_grid(g: &SampleGrid) -> FitError {
    FitError::InvalidSampleGrid {
        nu: g.nu,
        nv: g.nv,
        len: g.points.len(),
    }
}

pub(crate) fn validate_grid(g: &SampleGrid) -> Result<(), FitError> {
    if g.nu < 2 || g.nv < 2 {
        return Err(invalid_grid(g));
    }
    let Some(expected) = g.nu.checked_mul(g.nv) else {
        return Err(invalid_grid(g));
    };
    if expected != g.points.len() {
        return Err(invalid_grid(g));
    }
    for (index, point) in g.points.iter().enumerate() {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(FitError::NonFinitePoint { index });
        }
    }
    Ok(())
}

pub(crate) fn validate_edges(
    g: &SampleGrid,
    edges: &PatchEdges,
    degree: usize,
) -> Result<(), FitError> {
    validate_edge_curves(edges, degree)?;
    validate_corners(g, edges)
}

/// Validates common degree, paired control counts and bitwise knots, and
/// exact clamped `[0, 1]` knots for the four supplied edge curves.
pub(crate) fn validate_edge_curves(edges: &PatchEdges, degree: usize) -> Result<(), FitError> {
    let curves = [
        (BoundaryCurve::C0, &edges.c0),
        (BoundaryCurve::C1, &edges.c1),
        (BoundaryCurve::D0, &edges.d0),
        (BoundaryCurve::D1, &edges.d1),
    ];

    for (edge, curve) in curves {
        if curve.degree() != degree {
            return Err(FitError::EdgeDegreeMismatch {
                edge,
                expected: degree,
                actual: curve.degree(),
            });
        }
    }

    let control_counts = [
        (
            BoundaryCurve::C1,
            edges.c0.ctrl().len(),
            edges.c1.ctrl().len(),
        ),
        (
            BoundaryCurve::D1,
            edges.d0.ctrl().len(),
            edges.d1.ctrl().len(),
        ),
    ];
    for (edge, expected, actual) in control_counts {
        if actual != expected {
            return Err(FitError::EdgeControlCountMismatch {
                edge,
                expected,
                actual,
            });
        }
    }

    check_knots_pair(BoundaryCurve::C1, &edges.c1, &edges.c0)?;
    check_knots_pair(BoundaryCurve::D1, &edges.d1, &edges.d0)?;

    for (edge, curve) in curves {
        if !is_clamped_to_unit(curve) {
            return Err(FitError::EdgeNotClamped { edge });
        }
    }
    Ok(())
}

/// Compares the shared edge endpoints bitwise without consulting a sample
/// grid: `c0`/`c1` endpoints are `expected`, `d0`/`d1` endpoints are
/// `actual`, in corner order `0=(0,0)`, `1=(1,0)`, `2=(0,1)`, `3=(1,1)`.
pub(crate) fn validate_edge_corners(edges: &PatchEdges) -> Result<(), FitError> {
    let pairs = [
        (
            0_usize,
            first_control(&edges.c0)?,
            first_control(&edges.d0)?,
        ),
        (1, last_control(&edges.c0)?, first_control(&edges.d1)?),
        (2, first_control(&edges.c1)?, last_control(&edges.d0)?),
        (3, last_control(&edges.c1)?, last_control(&edges.d1)?),
    ];
    for (corner, expected, actual) in pairs {
        if !same_point_bits(expected, actual) {
            return Err(FitError::CornerMismatch {
                corner,
                expected,
                actual,
            });
        }
    }
    Ok(())
}

fn check_knots_pair(
    edge: BoundaryCurve,
    actual: &BSplineCurve,
    reference: &BSplineCurve,
) -> Result<(), FitError> {
    let actual_knots = actual.knots();
    let reference_knots = reference.knots();
    let max_len = actual_knots.len().max(reference_knots.len());
    for index in 0..max_len {
        match (actual_knots.get(index), reference_knots.get(index)) {
            (Some(left), Some(right)) if left.to_bits() == right.to_bits() => {}
            _ => return Err(FitError::EdgeKnotMismatch { edge, index }),
        }
    }
    Ok(())
}

fn is_clamped_to_unit(curve: &BSplineCurve) -> bool {
    let Some(count) = curve.degree().checked_add(1) else {
        return false;
    };
    let knots = curve.knots();
    let Some(last_start) = knots.len().checked_sub(count) else {
        return false;
    };
    let zero = 0.0_f64.to_bits();
    let one = 1.0_f64.to_bits();
    for index in 0..count {
        let Some(&low) = knots.get(index) else {
            return false;
        };
        if low.to_bits() != zero {
            return false;
        }
        let Some(last_index) = last_start.checked_add(index) else {
            return false;
        };
        let Some(&high) = knots.get(last_index) else {
            return false;
        };
        if high.to_bits() != one {
            return false;
        }
    }
    true
}

fn grid_point(g: &SampleGrid, i: usize, j: usize) -> Result<[f64; 3], FitError> {
    g.point(i, j).ok_or_else(|| invalid_grid(g))
}

fn first_control(curve: &BSplineCurve) -> Result<[f64; 3], FitError> {
    curve
        .ctrl()
        .first()
        .copied()
        .ok_or(FitError::Spline(SplineError::TooFewControlPoints {
            degree: curve.degree(),
            available: curve.ctrl().len(),
        }))
}

fn last_control(curve: &BSplineCurve) -> Result<[f64; 3], FitError> {
    curve
        .ctrl()
        .last()
        .copied()
        .ok_or(FitError::Spline(SplineError::TooFewControlPoints {
            degree: curve.degree(),
            available: curve.ctrl().len(),
        }))
}

fn same_point_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn validate_corners(g: &SampleGrid, edges: &PatchEdges) -> Result<(), FitError> {
    let Some(last_i) = g.nu.checked_sub(1) else {
        return Err(invalid_grid(g));
    };
    let Some(last_j) = g.nv.checked_sub(1) else {
        return Err(invalid_grid(g));
    };
    let p00 = grid_point(g, 0, 0)?;
    let p10 = grid_point(g, last_i, 0)?;
    let p01 = grid_point(g, 0, last_j)?;
    let p11 = grid_point(g, last_i, last_j)?;

    let c0_first = first_control(&edges.c0)?;
    let c0_last = last_control(&edges.c0)?;
    let c1_first = first_control(&edges.c1)?;
    let c1_last = last_control(&edges.c1)?;
    let d0_first = first_control(&edges.d0)?;
    let d0_last = last_control(&edges.d0)?;
    let d1_first = first_control(&edges.d1)?;
    let d1_last = last_control(&edges.d1)?;

    let cases = [
        (0_usize, p00, [c0_first, d0_first]),
        (1, p10, [c0_last, d1_first]),
        (2, p01, [c1_first, d0_last]),
        (3, p11, [c1_last, d1_last]),
    ];
    for (corner, expected, endpoints) in cases {
        for actual in endpoints {
            if !same_point_bits(expected, actual) {
                return Err(FitError::CornerMismatch {
                    corner,
                    expected,
                    actual,
                });
            }
        }
    }
    Ok(())
}

fn copy_boundary_controls(
    ctrl: &mut [[f64; 3]],
    edges: &PatchEdges,
    n_u: usize,
    n_v: usize,
) -> Result<(), FitError> {
    let last_col = n_v.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    let last_row_base = n_u
        .checked_sub(1)
        .and_then(|row| row.checked_mul(n_v))
        .ok_or(FitError::IndexOverflow)?;

    for (i, &point) in edges.c0.ctrl().iter().enumerate() {
        let index = i.checked_mul(n_v).ok_or(FitError::IndexOverflow)?;
        let Some(slot) = ctrl.get_mut(index) else {
            return Err(FitError::IndexOverflow);
        };
        *slot = point;
    }
    for (i, &point) in edges.c1.ctrl().iter().enumerate() {
        let index = i
            .checked_mul(n_v)
            .and_then(|base| base.checked_add(last_col))
            .ok_or(FitError::IndexOverflow)?;
        let Some(slot) = ctrl.get_mut(index) else {
            return Err(FitError::IndexOverflow);
        };
        *slot = point;
    }
    for (j, &point) in edges.d0.ctrl().iter().enumerate() {
        let Some(slot) = ctrl.get_mut(j) else {
            return Err(FitError::IndexOverflow);
        };
        *slot = point;
    }
    for (j, &point) in edges.d1.ctrl().iter().enumerate() {
        let index = last_row_base
            .checked_add(j)
            .ok_or(FitError::IndexOverflow)?;
        let Some(slot) = ctrl.get_mut(index) else {
            return Err(FitError::IndexOverflow);
        };
        *slot = point;
    }
    Ok(())
}

fn uniform_parameter(index: usize, last_index: usize) -> f64 {
    f64_from_usize(index) / f64_from_usize(last_index)
}

struct FitGeometry<'a> {
    n_u: usize,
    n_v: usize,
    mu: usize,
    mv: usize,
    degree: usize,
    knots_u: &'a [f64],
    knots_v: &'a [f64],
    sample_last_u: usize,
    sample_last_v: usize,
}

struct GramMatrix {
    half_bw: usize,
    lower: Vec<f64>,
}

fn assemble_gram(
    sample_count: usize,
    sample_last: usize,
    knots: &[f64],
    degree: usize,
    control_count: usize,
) -> Result<GramMatrix, FitError> {
    let interior = control_count
        .checked_sub(2)
        .ok_or(FitError::IndexOverflow)?;
    let half_bw = degree.min(interior.saturating_sub(1));
    let stride = half_bw.checked_add(1).ok_or(FitError::IndexOverflow)?;
    let len = interior
        .checked_mul(stride)
        .ok_or(FitError::IndexOverflow)?;
    let mut lower = vec![0.0; len];
    if interior == 0 {
        return Ok(GramMatrix { half_bw, lower });
    }
    let last_control = control_count
        .checked_sub(1)
        .ok_or(FitError::IndexOverflow)?;
    for sample in 0..sample_count {
        let parameter = uniform_parameter(sample, sample_last);
        let span = find_span_core(knots, degree, last_control, parameter);
        let basis = basis_funs_fast(span, parameter, degree, knots).map_err(FitError::Spline)?;
        let active_start = span
            .checked_sub(degree)
            .ok_or(FitError::Spline(SplineError::InvalidSpan { span }))?;
        for r in 0..=degree {
            let Some(&row_weight) = basis.get(r) else {
                return Err(FitError::Spline(SplineError::InvalidSpan { span }));
            };
            let Some(global_row) = active_start.checked_add(r) else {
                return Err(FitError::IndexOverflow);
            };
            if global_row == 0 || global_row >= last_control {
                continue;
            }
            let row = global_row.checked_sub(1).ok_or(FitError::IndexOverflow)?;
            for s in 0..=degree {
                let Some(&col_weight) = basis.get(s) else {
                    return Err(FitError::Spline(SplineError::InvalidSpan { span }));
                };
                let Some(global_col) = active_start.checked_add(s) else {
                    return Err(FitError::IndexOverflow);
                };
                if global_col == 0 || global_col >= last_control || global_col > global_row {
                    continue;
                }
                let col = global_col.checked_sub(1).ok_or(FitError::IndexOverflow)?;
                let delta = row.checked_sub(col).ok_or(FitError::IndexOverflow)?;
                if delta > half_bw {
                    return Err(FitError::InvalidBandwidth {
                        n: interior,
                        half_bw,
                    });
                }
                band_add(&mut lower, row, delta, stride, row_weight * col_weight)?;
            }
        }
    }
    Ok(GramMatrix { half_bw, lower })
}

fn solve_interior(
    g: &SampleGrid,
    ctrl: &mut [[f64; 3]],
    geometry: &FitGeometry<'_>,
) -> Result<(), FitError> {
    let mu = geometry.mu;
    let mv = geometry.mv;
    let gram_u = assemble_gram(
        g.nu,
        geometry.sample_last_u,
        geometry.knots_u,
        geometry.degree,
        geometry.n_u,
    )?;
    let gram_v = assemble_gram(
        g.nv,
        geometry.sample_last_v,
        geometry.knots_v,
        geometry.degree,
        geometry.n_v,
    )?;
    let factor_u = banded_cholesky_factor(mu, gram_u.half_bw, &gram_u.lower)?;
    let factor_v = banded_cholesky_factor(mv, gram_v.half_bw, &gram_v.lower)?;

    let rhs_len = mu.checked_mul(mv).ok_or(FitError::IndexOverflow)?;
    let mut rhs = vec![[0.0; 3]; rhs_len];
    accumulate_rhs(g, ctrl, &mut rhs, geometry)?;

    let mut intermediate = vec![[0.0; 3]; rhs_len];
    let mut work_u = vec![0.0; mu];
    let mut work_v = vec![0.0; mv];
    let mut scratch_u = vec![0.0; mu];
    let mut scratch_v = vec![0.0; mv];

    for coordinate in 0..3 {
        for b in 0..mv {
            for (a, slot) in work_u.iter_mut().enumerate() {
                let index = a
                    .checked_mul(mv)
                    .and_then(|base| base.checked_add(b))
                    .ok_or(FitError::IndexOverflow)?;
                let value = rhs
                    .get(index)
                    .and_then(|point| point.get(coordinate))
                    .copied()
                    .ok_or(FitError::IndexOverflow)?;
                *slot = value;
            }
            factor_u.solve_with_scratch(&mut work_u, &mut scratch_u)?;
            for (a, &value) in work_u.iter().enumerate() {
                let index = a
                    .checked_mul(mv)
                    .and_then(|base| base.checked_add(b))
                    .ok_or(FitError::IndexOverflow)?;
                let Some(point) = intermediate.get_mut(index) else {
                    return Err(FitError::IndexOverflow);
                };
                let Some(slot) = point.get_mut(coordinate) else {
                    continue;
                };
                *slot = value;
            }
        }
        for a in 0..mu {
            for (b, slot) in work_v.iter_mut().enumerate() {
                let index = a
                    .checked_mul(mv)
                    .and_then(|base| base.checked_add(b))
                    .ok_or(FitError::IndexOverflow)?;
                let value = intermediate
                    .get(index)
                    .and_then(|point| point.get(coordinate))
                    .copied()
                    .ok_or(FitError::IndexOverflow)?;
                *slot = value;
            }
            factor_v.solve_with_scratch(&mut work_v, &mut scratch_v)?;
            let row_base = a
                .checked_add(1)
                .and_then(|row| row.checked_mul(geometry.n_v))
                .ok_or(FitError::IndexOverflow)?;
            for (b, &value) in work_v.iter().enumerate() {
                let index = b
                    .checked_add(1)
                    .and_then(|col| row_base.checked_add(col))
                    .ok_or(FitError::IndexOverflow)?;
                let Some(control) = ctrl.get_mut(index) else {
                    return Err(FitError::IndexOverflow);
                };
                let Some(slot) = control.get_mut(coordinate) else {
                    continue;
                };
                *slot = value;
            }
        }
    }
    Ok(())
}

struct ActiveAxis<'a> {
    span: usize,
    start: usize,
    values: &'a [f64; MAX_BASIS],
}

fn accumulate_rhs(
    grid: &SampleGrid,
    ctrl: &[[f64; 3]],
    rhs: &mut [[f64; 3]],
    geometry: &FitGeometry<'_>,
) -> Result<(), FitError> {
    let last_ctrl_u = geometry.n_u.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    let last_ctrl_v = geometry.n_v.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    for i in 0..grid.nu {
        let u_param = uniform_parameter(i, geometry.sample_last_u);
        let span_u = find_span_core(geometry.knots_u, geometry.degree, last_ctrl_u, u_param);
        let basis_u = basis_funs_fast(span_u, u_param, geometry.degree, geometry.knots_u)
            .map_err(FitError::Spline)?;
        let start_u = span_u
            .checked_sub(geometry.degree)
            .ok_or(FitError::Spline(SplineError::InvalidSpan { span: span_u }))?;
        let axis_u = ActiveAxis {
            span: span_u,
            start: start_u,
            values: &basis_u,
        };
        for j in 0..grid.nv {
            let v_param = uniform_parameter(j, geometry.sample_last_v);
            let span_v = find_span_core(geometry.knots_v, geometry.degree, last_ctrl_v, v_param);
            let basis_v = basis_funs_fast(span_v, v_param, geometry.degree, geometry.knots_v)
                .map_err(FitError::Spline)?;
            let start_v = span_v
                .checked_sub(geometry.degree)
                .ok_or(FitError::Spline(SplineError::InvalidSpan { span: span_v }))?;
            let axis_v = ActiveAxis {
                span: span_v,
                start: start_v,
                values: &basis_v,
            };
            let sample_index = i
                .checked_mul(grid.nv)
                .and_then(|base| base.checked_add(j))
                .ok_or(FitError::IndexOverflow)?;
            let Some(&sample) = grid.points.get(sample_index) else {
                return Err(invalid_grid(grid));
            };
            let residual = sample_residual(ctrl, geometry, &axis_u, &axis_v, sample, sample_index)?;
            accumulate_interior_rhs(rhs, &residual, sample_index, geometry, &axis_u, &axis_v)?;
        }
    }
    Ok(())
}

fn sample_residual(
    ctrl: &[[f64; 3]],
    geometry: &FitGeometry<'_>,
    axis_u: &ActiveAxis<'_>,
    axis_v: &ActiveAxis<'_>,
    sample: [f64; 3],
    sample_index: usize,
) -> Result<[f64; 3], FitError> {
    let fixed = fixed_boundary_value(ctrl, geometry, axis_u, axis_v)?;
    let mut residual = [0.0; 3];
    for coordinate in 0..3 {
        let Some(&grid_value) = sample.get(coordinate) else {
            continue;
        };
        let Some(&fixed_value) = fixed.get(coordinate) else {
            continue;
        };
        let value = grid_value - fixed_value;
        if !value.is_finite() {
            return Err(FitError::NonFiniteError {
                sample: sample_index,
            });
        }
        if let Some(slot) = residual.get_mut(coordinate) {
            *slot = value;
        }
    }
    Ok(residual)
}

fn fixed_boundary_value(
    ctrl: &[[f64; 3]],
    geometry: &FitGeometry<'_>,
    axis_u: &ActiveAxis<'_>,
    axis_v: &ActiveAxis<'_>,
) -> Result<[f64; 3], FitError> {
    let last_ctrl_u = geometry.n_u.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    let last_ctrl_v = geometry.n_v.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    let mut fixed = [0.0; 3];
    for r in 0..=geometry.degree {
        let Some(&weight_u) = axis_u.values.get(r) else {
            return Err(FitError::Spline(SplineError::InvalidSpan {
                span: axis_u.span,
            }));
        };
        let control_u = axis_u.start.checked_add(r).ok_or(FitError::IndexOverflow)?;
        if control_u > last_ctrl_u {
            return Err(FitError::Spline(SplineError::InvalidSpan {
                span: axis_u.span,
            }));
        }
        let on_u_boundary = control_u == 0 || control_u == last_ctrl_u;
        for s in 0..=geometry.degree {
            let Some(&weight_v) = axis_v.values.get(s) else {
                return Err(FitError::Spline(SplineError::InvalidSpan {
                    span: axis_v.span,
                }));
            };
            let control_v = axis_v.start.checked_add(s).ok_or(FitError::IndexOverflow)?;
            if control_v > last_ctrl_v {
                return Err(FitError::Spline(SplineError::InvalidSpan {
                    span: axis_v.span,
                }));
            }
            if !on_u_boundary && control_v != 0 && control_v != last_ctrl_v {
                continue;
            }
            let control_index = control_u
                .checked_mul(geometry.n_v)
                .and_then(|base| base.checked_add(control_v))
                .ok_or(FitError::IndexOverflow)?;
            let Some(&control) = ctrl.get(control_index) else {
                return Err(FitError::IndexOverflow);
            };
            let weight = weight_u * weight_v;
            for coordinate in 0..3 {
                let Some(&value) = control.get(coordinate) else {
                    continue;
                };
                if let Some(slot) = fixed.get_mut(coordinate) {
                    *slot += weight * value;
                }
            }
        }
    }
    Ok(fixed)
}

fn accumulate_interior_rhs(
    rhs: &mut [[f64; 3]],
    residual: &[f64; 3],
    sample_index: usize,
    geometry: &FitGeometry<'_>,
    axis_u: &ActiveAxis<'_>,
    axis_v: &ActiveAxis<'_>,
) -> Result<(), FitError> {
    let last_ctrl_u = geometry.n_u.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    let last_ctrl_v = geometry.n_v.checked_sub(1).ok_or(FitError::IndexOverflow)?;
    for r in 0..=geometry.degree {
        let Some(&weight_u) = axis_u.values.get(r) else {
            return Err(FitError::Spline(SplineError::InvalidSpan {
                span: axis_u.span,
            }));
        };
        let control_u = axis_u.start.checked_add(r).ok_or(FitError::IndexOverflow)?;
        if control_u == 0 || control_u >= last_ctrl_u {
            continue;
        }
        let row = control_u.checked_sub(1).ok_or(FitError::IndexOverflow)?;
        if row >= geometry.mu {
            return Err(FitError::IndexOverflow);
        }
        for s in 0..=geometry.degree {
            let Some(&weight_v) = axis_v.values.get(s) else {
                return Err(FitError::Spline(SplineError::InvalidSpan {
                    span: axis_v.span,
                }));
            };
            let control_v = axis_v.start.checked_add(s).ok_or(FitError::IndexOverflow)?;
            if control_v == 0 || control_v >= last_ctrl_v {
                continue;
            }
            let col = control_v.checked_sub(1).ok_or(FitError::IndexOverflow)?;
            if col >= geometry.mv {
                return Err(FitError::IndexOverflow);
            }
            let index = row
                .checked_mul(geometry.mv)
                .and_then(|base| base.checked_add(col))
                .ok_or(FitError::IndexOverflow)?;
            let Some(entry) = rhs.get_mut(index) else {
                return Err(FitError::IndexOverflow);
            };
            let weight = weight_u * weight_v;
            for coordinate in 0..3 {
                let Some(&value) = residual.get(coordinate) else {
                    continue;
                };
                if let Some(slot) = entry.get_mut(coordinate) {
                    let updated = *slot + weight * value;
                    if !updated.is_finite() {
                        return Err(FitError::NonFiniteError {
                            sample: sample_index,
                        });
                    }
                    *slot = updated;
                }
            }
        }
    }
    Ok(())
}

fn evaluate_surface_report(
    g: &SampleGrid,
    surface: &BSplineSurface,
) -> Result<FitReport, FitError> {
    let Some(last_u) = g.nu.checked_sub(1) else {
        return Err(invalid_grid(g));
    };
    let Some(last_v) = g.nv.checked_sub(1) else {
        return Err(invalid_grid(g));
    };
    let Some(count) = g.nu.checked_mul(g.nv) else {
        return Err(invalid_grid(g));
    };
    if count != g.points.len() {
        return Err(invalid_grid(g));
    }
    let mut sum = 0.0;
    let mut max_error = 0.0;
    let mut worst_u = 0.0;
    let mut worst_v = 0.0;
    for i in 0..g.nu {
        let u = uniform_parameter(i, last_u);
        for j in 0..g.nv {
            let v = uniform_parameter(j, last_v);
            let index = i
                .checked_mul(g.nv)
                .and_then(|base| base.checked_add(j))
                .ok_or(FitError::IndexOverflow)?;
            let Some(&point) = g.points.get(index) else {
                return Err(invalid_grid(g));
            };
            let fitted = eval_surface(surface, u, v).map_err(FitError::Spline)?;
            let error = chord_distance(fitted, point);
            if !error.is_finite() {
                return Err(FitError::NonFiniteError { sample: index });
            }
            if error > max_error {
                max_error = error;
                worst_u = u;
                worst_v = v;
            }
            sum += error;
            if !sum.is_finite() {
                return Err(FitError::NonFiniteError { sample: index });
            }
        }
    }
    let mean_error = sum / f64_from_usize(count);
    if !mean_error.is_finite() {
        return Err(FitError::NonFiniteError {
            sample: count.saturating_sub(1),
        });
    }
    Ok(FitReport {
        max_error,
        mean_error,
        control_points: surface.ctrl().points().len(),
        iterations: 1,
        worst_parameter: worst_u,
        worst_parameter_v: worst_v,
    })
}
