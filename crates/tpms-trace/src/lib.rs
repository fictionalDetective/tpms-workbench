// SPDX-License-Identifier: Apache-2.0

//! Newton projection of parametric grids onto the level set, and planar
//! section curve tracing.
//!
//! P1-06 provides typed, panic-free Newton point projection via [`project`],
//! [`SurfaceSpec`], [`ProjectOpts`], [`Projected`] and [`ProjectError`]. P1-07
//! adds planar section tracing via [`trace_section`], [`Plane`], [`Rect2`],
//! [`TraceOpts`], [`Polyline`] and [`TraceError`]. P1-08 adds periodic
//! cut-plane layout construction via [`build_layout`], [`Cell`], [`LayoutOpts`],
//! [`Layout`], [`LayoutVertex`], [`LayoutEdge`], [`Dart`], [`LayoutFace`] and
//! [`LayoutError`].

mod layout;
mod project;
mod trace;

pub use layout::{
    Cell, DEFAULT_LAYOUT_LINE_SCAN, DEFAULT_LAYOUT_VERTEX_TOLERANCE, Dart, Layout, LayoutEdge,
    LayoutError, LayoutFace, LayoutOpts, LayoutVertex, build_layout,
};
pub use project::{
    DEFAULT_MAX_ITERATIONS, DEFAULT_MAX_STEP, DEFAULT_MIN_GRADIENT, ProjectError, ProjectOpts,
    Projected, SurfaceSpec, project,
};
pub use trace::{
    DEFAULT_TRACE_CLOSE_TOLERANCE, DEFAULT_TRACE_INITIAL_STEP, DEFAULT_TRACE_MAX_CORRECTIONS,
    DEFAULT_TRACE_MAX_STEP, DEFAULT_TRACE_MAX_STEPS, DEFAULT_TRACE_MAX_TURN,
    DEFAULT_TRACE_MIN_STEP, DEFAULT_TRACE_SEED_GRID, Plane, Polyline, Rect2, TraceError, TraceOpts,
    trace_section,
};
