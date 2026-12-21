// SPDX-License-Identifier: Apache-2.0

//! Newton projection of parametric grids onto the level set.
//!
//! P1-06 provides typed, panic-free Newton point projection via [`project`],
//! [`SurfaceSpec`], [`ProjectOpts`], [`Projected`] and [`ProjectError`]. Section
//! curve tracing and layout construction follow in P1-07 and later tasks.

mod project;

pub use project::{
    DEFAULT_MAX_ITERATIONS, DEFAULT_MAX_STEP, DEFAULT_MIN_GRADIENT, ProjectError, ProjectOpts,
    Projected, SurfaceSpec, project,
};
