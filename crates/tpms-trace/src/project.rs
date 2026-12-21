// SPDX-License-Identifier: Apache-2.0

//! Newton point projection onto an implicit level set with explicit failures.
//!
//! The projection follows guide section 18.4 Primitive 1:
//! `p <- p - (f(p) - c) * grad f(p) / dot(grad f(p), grad f(p))` until
//! `abs(f(p) - c) / abs(grad f(p))` is below the requested tolerance. Every
//! failure is a typed [`ProjectError`]; no path panics or loops unbounded.

use std::fmt;

use tpms_field::{EvalError, Field, ScalarEvaluator};

/// Default maximum number of Newton updates before `MaxIterations`.
pub const DEFAULT_MAX_ITERATIONS: usize = 30;

/// Default minimum gradient norm in phase units (guide section 18.2).
pub const DEFAULT_MIN_GRADIENT: f64 = 1e-6;

/// Default runaway step threshold: one quarter of a `2*pi` phase cell.
pub const DEFAULT_MAX_STEP: f64 = std::f64::consts::FRAC_PI_2;

/// Surface level set and convergence tolerance for [`project`].
#[derive(Debug, Clone, Copy)]
pub struct SurfaceSpec<'a> {
    /// Field evaluated during projection.
    pub field: &'a Field,
    /// Target level `c` in the level-set equation `f(p) = c`.
    pub level: f64,
    /// Strict upper bound on the estimated distance `|f(p) - c| / ||grad f(p)||`,
    /// in the field's coordinate units.
    pub tol: f64,
}

/// Tuning options for [`project`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectOpts {
    /// Maximum number of Newton updates. Must be greater than zero.
    pub max_iterations: usize,
    /// Minimum allowed gradient norm. Must be finite and positive.
    pub min_gradient: f64,
    /// Maximum allowed Newton step length (estimated distance). Must be finite
    /// and positive; a larger step returns [`ProjectError::Runaway`].
    pub max_step: f64,
}

impl Default for ProjectOpts {
    fn default() -> Self {
        Self {
            max_iterations: DEFAULT_MAX_ITERATIONS,
            min_gradient: DEFAULT_MIN_GRADIENT,
            max_step: DEFAULT_MAX_STEP,
        }
    }
}

/// Result of a converged projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projected {
    /// Final point satisfying `|f(point) - level| / ||grad f(point)|| < tol`.
    pub point: [f64; 3],
    /// Number of Newton updates applied; zero when the start already converged.
    pub iterations: usize,
    /// Absolute field residual `|f(point) - level|`.
    pub residual: f64,
    /// Euclidean norm of `grad f(point)` using an overflow-safe hypot norm.
    pub gradient_norm: f64,
    /// Estimated distance `residual / gradient_norm`, strictly below `tol`.
    pub estimated_distance: f64,
}

/// Explicit failure modes of [`project`].
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectError {
    /// Field evaluation failed, for example a missing parameter value.
    Eval(EvalError),
    /// `SurfaceSpec::level` is not finite.
    InvalidLevel,
    /// `SurfaceSpec::tol` is not finite or not positive.
    InvalidTolerance,
    /// `ProjectOpts::max_iterations` is zero.
    InvalidMaxIterations,
    /// `ProjectOpts::min_gradient` is not finite or not positive.
    InvalidMinGradient,
    /// `ProjectOpts::max_step` is not finite or not positive.
    InvalidMaxStep,
    /// The start point has a non-finite coordinate.
    InvalidStart {
        /// The rejected start point.
        point: [f64; 3],
    },
    /// The field value is not finite at the current iterate.
    NonFiniteField {
        /// Zero-based iteration index where the failure was detected.
        iteration: usize,
        /// The non-finite field value.
        value: f64,
    },
    /// `f(point) - level` is not finite even though both operands are.
    NonFiniteResidual {
        /// Zero-based iteration index where the failure was detected.
        iteration: usize,
        /// The non-finite signed residual.
        residual: f64,
    },
    /// A gradient component or its norm is not finite.
    NonFiniteGradient {
        /// Zero-based iteration index where the failure was detected.
        iteration: usize,
        /// The gradient at the current iterate.
        gradient: [f64; 3],
    },
    /// The gradient norm is strictly below `ProjectOpts::min_gradient`.
    GradientTooSmall {
        /// Zero-based iteration index where the failure was detected.
        iteration: usize,
        /// Point at which the gradient was too small.
        point: [f64; 3],
        /// Computed gradient norm.
        gradient_norm: f64,
    },
    /// The Newton step is strictly larger than `ProjectOpts::max_step`.
    Runaway {
        /// Zero-based iteration index where the failure was detected.
        iteration: usize,
        /// Point from which the oversized step would be taken.
        point: [f64; 3],
        /// Estimated step length `|f(point) - level| / ||grad f(point)||`.
        step_length: f64,
        /// Configured runaway threshold.
        max_step: f64,
    },
    /// The Newton update produced a non-finite point.
    NonFiniteIterate {
        /// Zero-based iteration index where the failure was detected.
        iteration: usize,
        /// The non-finite updated point.
        point: [f64; 3],
    },
    /// The iteration limit was reached without meeting the tolerance.
    MaxIterations {
        /// Maximum number of updates that were attempted.
        iterations: usize,
        /// Last evaluated point.
        point: [f64; 3],
        /// Estimated distance at the last evaluated point.
        estimated_distance: f64,
    },
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Eval(error) => write!(f, "field evaluation failed: {error}"),
            Self::InvalidLevel => write!(f, "surface level must be finite"),
            Self::InvalidTolerance => {
                write!(f, "projection tolerance must be finite and positive")
            }
            Self::InvalidMaxIterations => {
                write!(f, "projection max_iterations must be greater than zero")
            }
            Self::InvalidMinGradient => {
                write!(f, "projection min_gradient must be finite and positive")
            }
            Self::InvalidMaxStep => {
                write!(f, "projection max_step must be finite and positive")
            }
            Self::InvalidStart { point } => {
                write!(f, "projection start point {point:?} must be finite")
            }
            Self::NonFiniteField { iteration, value } => {
                write!(f, "non-finite field value {value} at iteration {iteration}")
            }
            Self::NonFiniteResidual {
                iteration,
                residual,
            } => {
                write!(
                    f,
                    "non-finite signed residual {residual} at iteration {iteration}"
                )
            }
            Self::NonFiniteGradient {
                iteration,
                gradient,
            } => {
                write!(
                    f,
                    "non-finite gradient {gradient:?} at iteration {iteration}"
                )
            }
            Self::GradientTooSmall {
                iteration,
                point,
                gradient_norm,
            } => {
                write!(
                    f,
                    "gradient norm {gradient_norm:e} below minimum at iteration {iteration} \
                     (point {point:?})"
                )
            }
            Self::Runaway {
                iteration,
                point,
                step_length,
                max_step,
            } => {
                write!(
                    f,
                    "Newton step {step_length:e} exceeds maximum {max_step:e} at iteration \
                     {iteration} (point {point:?})"
                )
            }
            Self::NonFiniteIterate { iteration, point } => {
                write!(
                    f,
                    "non-finite Newton iterate {point:?} at iteration {iteration}"
                )
            }
            Self::MaxIterations {
                iterations,
                point,
                estimated_distance,
            } => {
                write!(
                    f,
                    "projection did not converge in {iterations} iterations \
                     (estimated distance {estimated_distance:e} at {point:?})"
                )
            }
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Eval(error) => Some(error),
            _ => None,
        }
    }
}

/// Projects `start` onto the level set using Newton iteration.
///
/// The iteration is `p <- p - (f(p) - c) * grad(p) / ||grad(p)||^2`, evaluated
/// as the signed estimated distance times the normalised gradient, with
/// convergence when
/// `|f(p) - c| / ||grad(p)|| < spec.tol`. Configuration is checked before
/// evaluation; failures return typed [`ProjectError`] values in this order:
/// evaluation errors, non-finite field/residual/gradient, gradient below the
/// minimum, convergence, runaway step, iteration limit, and non-finite update.
///
/// The projection operates in the field's coordinate units. Preset fields are
/// in phase coordinates (decision D-012), so the caller maps world points with
/// `X = 2*pi*x/L` and scales tolerances accordingly.
pub fn project(
    spec: &SurfaceSpec<'_>,
    start: [f64; 3],
    opts: &ProjectOpts,
) -> Result<Projected, ProjectError> {
    validate(spec, start, opts)?;

    let mut evaluator = ScalarEvaluator::new();
    let mut point = start;
    let mut iteration = 0;
    loop {
        let value = spec
            .field
            .eval_with(&mut evaluator, point)
            .map_err(ProjectError::Eval)?;
        if !value.is_finite() {
            return Err(ProjectError::NonFiniteField { iteration, value });
        }

        let signed_residual = value - spec.level;
        if !signed_residual.is_finite() {
            return Err(ProjectError::NonFiniteResidual {
                iteration,
                residual: signed_residual,
            });
        }

        let gradient = spec
            .field
            .grad_with(&mut evaluator, point)
            .map_err(ProjectError::Eval)?;
        if !gradient.iter().all(|component| component.is_finite()) {
            return Err(ProjectError::NonFiniteGradient {
                iteration,
                gradient,
            });
        }

        let [gx, gy, gz] = gradient;
        let gradient_norm = gx.hypot(gy).hypot(gz);
        if !gradient_norm.is_finite() {
            return Err(ProjectError::NonFiniteGradient {
                iteration,
                gradient,
            });
        }
        if gradient_norm < opts.min_gradient {
            return Err(ProjectError::GradientTooSmall {
                iteration,
                point,
                gradient_norm,
            });
        }

        let residual = signed_residual.abs();
        let signed_distance = signed_residual / gradient_norm;
        let estimated_distance = signed_distance.abs();
        if !estimated_distance.is_finite() {
            return Err(ProjectError::Runaway {
                iteration,
                point,
                step_length: estimated_distance,
                max_step: opts.max_step,
            });
        }
        if estimated_distance < spec.tol {
            return Ok(Projected {
                point,
                iterations: iteration,
                residual,
                gradient_norm,
                estimated_distance,
            });
        }
        if estimated_distance > opts.max_step {
            return Err(ProjectError::Runaway {
                iteration,
                point,
                step_length: estimated_distance,
                max_step: opts.max_step,
            });
        }
        if iteration == opts.max_iterations {
            return Err(ProjectError::MaxIterations {
                iterations: iteration,
                point,
                estimated_distance,
            });
        }

        let unit = [gx / gradient_norm, gy / gradient_norm, gz / gradient_norm];
        let next = [
            point[0] - signed_distance * unit[0],
            point[1] - signed_distance * unit[1],
            point[2] - signed_distance * unit[2],
        ];
        if !next.iter().all(|component| component.is_finite()) {
            return Err(ProjectError::NonFiniteIterate {
                iteration,
                point: next,
            });
        }
        point = next;
        iteration += 1;
    }
}

/// Validates configuration and the start point before evaluating the field.
fn validate(
    spec: &SurfaceSpec<'_>,
    start: [f64; 3],
    opts: &ProjectOpts,
) -> Result<(), ProjectError> {
    if !spec.level.is_finite() {
        return Err(ProjectError::InvalidLevel);
    }
    if !spec.tol.is_finite() || spec.tol <= 0.0 {
        return Err(ProjectError::InvalidTolerance);
    }
    if opts.max_iterations == 0 {
        return Err(ProjectError::InvalidMaxIterations);
    }
    if !opts.min_gradient.is_finite() || opts.min_gradient <= 0.0 {
        return Err(ProjectError::InvalidMinGradient);
    }
    if !opts.max_step.is_finite() || opts.max_step <= 0.0 {
        return Err(ProjectError::InvalidMaxStep);
    }
    if !start.iter().all(|component| component.is_finite()) {
        return Err(ProjectError::InvalidStart { point: start });
    }
    Ok(())
}
