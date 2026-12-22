// SPDX-License-Identifier: Apache-2.0

//! B-spline fitting and error estimation.
//!
//! P1-11 provides the deterministic B-spline core (A1-A4, decision D-020):
//! [`BSplineCurve`], [`BSplineSurface`], [`ControlGrid`], [`find_span`],
//! [`basis_funs`], [`basis_derivatives`], [`eval_curve`],
//! [`eval_curve_derivs`], [`eval_surface`], [`eval_surface_first_derivs`],
//! [`CurveDerivs`], [`SurfaceFirstDerivs`] and [`SplineError`].

pub mod bspline;

pub use bspline::{
    BSplineCurve, BSplineSurface, ControlGrid, CurveDerivs, MAX_BASIS, MAX_DEGREE, MAX_DERIV_ORDER,
    MAX_DERIV_ROWS, SplineError, SurfaceFirstDerivs, basis_derivatives, basis_funs, eval_curve,
    eval_curve_derivs, eval_surface, eval_surface_first_derivs, find_span,
};
