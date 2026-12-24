// SPDX-License-Identifier: Apache-2.0

//! B-spline fitting and error estimation.
//!
//! P1-11 provides the deterministic B-spline core (A1-A4, decision D-020):
//! [`BSplineCurve`], [`BSplineSurface`], [`ControlGrid`], [`find_span`],
//! [`basis_funs`], [`basis_derivatives`], [`eval_curve`],
//! [`eval_curve_derivs`], [`eval_surface`], [`eval_surface_first_derivs`],
//! [`CurveDerivs`], [`SurfaceFirstDerivs`] and [`SplineError`].
//!
//! P1-12 adds deterministic curve fitting (A7-A10, decision D-021):
//! [`fit_curve`], [`FitOpts`], [`FitReport`], [`FitError`] and
//! [`Parameterization`]. P1-17 adds the A13 fixed-knot entry point
//! [`fit_curve_fixed_knots`] for shared-edge skin fitting (D-026).
//!
//! P1-14 adds fixed-boundary surface fitting (A11, decision D-023):
//! [`fit_patch`] and [`PatchEdges`].
//!
//! P1-15 adds the dense-grid geometric error estimator and bounded refinement
//! loop (N5/A12, decision D-024): [`estimate_patch_error`],
//! [`PatchErrorEstimate`], [`MAX_ERROR_ESTIMATE_SAMPLES`],
//! [`refine_patch_edges`] and [`fit_patch_refined`].

pub mod bspline;
pub mod fit;
pub mod refine;
pub mod surface;

pub use bspline::{
    BSplineCurve, BSplineSurface, ControlGrid, CurveDerivs, MAX_BASIS, MAX_DEGREE, MAX_DERIV_ORDER,
    MAX_DERIV_ROWS, SplineError, SurfaceFirstDerivs, basis_derivatives, basis_funs, eval_curve,
    eval_curve_derivs, eval_surface, eval_surface_first_derivs, find_span,
};
pub use fit::{
    DEFAULT_FIT_DEGREE, DEFAULT_FIT_MAX_CONTROL_POINTS, DEFAULT_FIT_MIN_CONTROL_POINTS,
    DEFAULT_FIT_TOLERANCE, FitError, FitOpts, FitReport, Parameterization, fit_curve,
    fit_curve_fixed_knots,
};
pub use refine::{
    MAX_ERROR_ESTIMATE_SAMPLES, PatchErrorEstimate, estimate_patch_error, fit_patch_refined,
    refine_patch_edges,
};
pub use surface::{PatchEdges, fit_patch};
