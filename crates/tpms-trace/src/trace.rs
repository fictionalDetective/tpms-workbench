// SPDX-License-Identifier: Apache-2.0

//! Planar section curve tracing over a field level set.
//!
//! The tracer cuts a [`Field`](tpms_field::Field) with an axis-aligned
//! [`Plane`], defines the in-plane scalar `g(u, v) = f(plane_point(plane, (u,
//! v))) - level`, finds seeds by scanning a coarse [`Rect2`] grid for sign
//! changes, and follows the curve `g = 0` with predictor-corrector steps. Each
//! step predicts along the normalised in-plane tangent `(-g_v, g_u)`, corrects
//! with a two-dimensional Newton step, and adapts its length from the measured
//! curvature. Curves stop when they close on their seed or leave the rectangle.
//!
//! Every failure is a typed [`TraceError`]; no path panics or loops without a
//! bound. Coordinates are field coordinates: for preset fields they are the
//! phase coordinates of decision D-012, so callers map world coordinates with
//! `X = 2*pi*x/L` and scale tolerances per decision D-015.

use std::f64::consts::FRAC_PI_2;
use std::fmt;

use tpms_field::{Axis, EvalError, ScalarEvaluator};

use crate::project::{DEFAULT_MIN_GRADIENT, SurfaceSpec};

/// Default seed scan resolution `[u, v]` across the rectangle.
pub const DEFAULT_TRACE_SEED_GRID: [usize; 2] = [24, 24];

/// Default initial predictor step in field coordinates.
pub const DEFAULT_TRACE_INITIAL_STEP: f64 = 0.05;

/// Default smallest predictor step in field coordinates.
pub const DEFAULT_TRACE_MIN_STEP: f64 = 1e-5;

/// Default largest predictor step in field coordinates.
pub const DEFAULT_TRACE_MAX_STEP: f64 = 0.1;

/// Default maximum predictor steps per traced direction.
pub const DEFAULT_TRACE_MAX_STEPS: usize = 100_000;

/// Default maximum Newton corrections per predictor step or seed.
pub const DEFAULT_TRACE_MAX_CORRECTIONS: usize = 30;

/// Default maximum separation at which a curve is recognised as closed, in
/// field coordinates. This is tighter than the phase-scaled geometric
/// tolerance `2*pi * 1e-3` used when a unit cell is mapped to phase space.
pub const DEFAULT_TRACE_CLOSE_TOLERANCE: f64 = 1e-3;

/// Default maximum tangent turn per accepted step, in radians.
pub const DEFAULT_TRACE_MAX_TURN: f64 = 0.05;

/// Upper bound on either seed-grid dimension, keeping grid allocation bounded.
const MAX_SEED_GRID_SIDE: usize = 1024;

/// Maximum halvings of a predictor step before a failed step is reported.
const MAX_STEP_RETRIES: usize = 32;

/// Maximum bisection iterations on a sign-changing grid edge.
const BISECTION_STEPS: usize = 80;

/// An axis-aligned section plane in field coordinates.
///
/// For [`Axis::X`] the plane is `x = offset` and in-plane coordinates are
/// `(u, v) = (y, z)`; for [`Axis::Y`] it is `y = offset` with `(u, v) = (x, z)`;
/// for [`Axis::Z`] it is `z = offset` with `(u, v) = (x, y)`. Every traced point
/// keeps the fixed coordinate equal to `offset` exactly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// The coordinate axis normal to the plane.
    pub axis: Axis,
    /// The fixed coordinate value on the normal axis.
    pub offset: f64,
}

/// A closed axis-aligned rectangle in plane coordinates `(u, v)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect2 {
    /// Lower corner `[u_min, v_min]`.
    pub min: [f64; 2],
    /// Upper corner `[u_max, v_max]`.
    pub max: [f64; 2],
}

/// Tuning parameters for [`trace_section`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceOpts {
    /// Number of seed-scan grid intervals along `u` and `v`; each dimension
    /// must be in `1..=1024`.
    pub seed_grid: [usize; 2],
    /// Initial predictor step in field coordinates. Must lie in
    /// `[min_step, max_step]`.
    pub initial_step: f64,
    /// Smallest predictor step used while adapting or retrying.
    pub min_step: f64,
    /// Largest predictor step used while adapting or retrying.
    pub max_step: f64,
    /// Maximum predictor steps in each direction before
    /// [`TraceError::MaxStepsExceeded`].
    pub max_steps: usize,
    /// Maximum Newton corrections per predictor step and per seed.
    pub max_corrections: usize,
    /// Minimum in-plane gradient norm accepted during seeding and tracing.
    pub min_gradient: f64,
    /// Maximum distance at which a passing segment closes on its seed; closed
    /// polylines snap their final point exactly to the seed.
    pub close_tolerance: f64,
    /// Target tangent turn in radians for curvature-adapted step lengths.
    pub max_turn: f64,
}

impl Default for TraceOpts {
    fn default() -> Self {
        Self {
            seed_grid: DEFAULT_TRACE_SEED_GRID,
            initial_step: DEFAULT_TRACE_INITIAL_STEP,
            min_step: DEFAULT_TRACE_MIN_STEP,
            max_step: DEFAULT_TRACE_MAX_STEP,
            max_steps: DEFAULT_TRACE_MAX_STEPS,
            max_corrections: DEFAULT_TRACE_MAX_CORRECTIONS,
            min_gradient: DEFAULT_MIN_GRADIENT,
            close_tolerance: DEFAULT_TRACE_CLOSE_TOLERANCE,
            max_turn: DEFAULT_TRACE_MAX_TURN,
        }
    }
}

/// An ordered traced polyline in field coordinates with cumulative arc lengths.
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    /// Ordered points in three-dimensional field coordinates. A closed
    /// polyline has its final point equal to its first point.
    pub points: Vec<[f64; 3]>,
    /// Cumulative Euclidean arc length at each point; parallel to `points`,
    /// starting at `0.0` and non-decreasing.
    pub arc_lengths: Vec<f64>,
    /// Whether the final point was snapped to the seed to close the curve.
    pub closed: bool,
}

impl Polyline {
    /// Returns the total arc length, or `0.0` for an empty polyline.
    pub fn total_length(&self) -> f64 {
        self.arc_lengths.last().copied().unwrap_or(0.0)
    }
}

/// Explicit failure modes of [`trace_section`].
#[derive(Debug, Clone, PartialEq)]
pub enum TraceError {
    /// Field evaluation failed, for example a missing parameter value.
    Eval(EvalError),
    /// `SurfaceSpec::level` is not finite.
    InvalidLevel,
    /// `SurfaceSpec::tol` is not finite or not positive.
    InvalidTolerance,
    /// `Plane::offset` is not finite.
    InvalidPlaneOffset {
        /// The rejected offset.
        offset: f64,
    },
    /// The rectangle bounds are non-finite, reversed or degenerate.
    InvalidRect,
    /// A trace option is out of range or inconsistent with another option.
    InvalidOptions,
    /// The field value is not finite at an evaluated point.
    NonFiniteField {
        /// The evaluated point.
        point: [f64; 3],
        /// The non-finite field value.
        value: f64,
    },
    /// `f(point) - level` is not finite although both operands are.
    NonFiniteResidual {
        /// The evaluated point.
        point: [f64; 3],
        /// The non-finite signed residual.
        residual: f64,
    },
    /// A field gradient component or its in-plane norm is not finite.
    NonFiniteGradient {
        /// The evaluated point.
        point: [f64; 3],
        /// The full three-component field gradient.
        gradient: [f64; 3],
    },
    /// A predicted, corrected or boundary point is not finite.
    NonFinitePoint {
        /// The non-finite point.
        point: [f64; 3],
    },
    /// The in-plane gradient norm is strictly below `TraceOpts::min_gradient`.
    GradientTooSmall {
        /// The point where the gradient was too small.
        point: [f64; 3],
        /// Computed in-plane gradient norm.
        gradient_norm: f64,
    },
    /// Newton correction did not reach `SurfaceSpec::tol` within its limit.
    CorrectionFailed {
        /// The last point evaluated by the correction loop.
        point: [f64; 3],
        /// Number of correction updates attempted.
        iterations: usize,
        /// Last estimated in-plane distance `|f - level| / ||grad_plane||`.
        estimated_distance: f64,
    },
    /// No acceptable predictor step could be made from the current point.
    StepFailed {
        /// The current point or the rejected corrected point.
        point: [f64; 3],
        /// Predictor step length at failure.
        step: f64,
    },
    /// A direction exceeded `TraceOpts::max_steps` without closing or exiting.
    MaxStepsExceeded {
        /// Last inside rectangle point reached.
        point: [f64; 3],
        /// Maximum number of predictor steps attempted.
        steps: usize,
    },
}

impl fmt::Display for TraceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Eval(error) => write!(f, "field evaluation failed while tracing: {error}"),
            Self::InvalidLevel => write!(f, "surface level must be finite"),
            Self::InvalidTolerance => {
                write!(f, "trace surface tolerance must be finite and positive")
            }
            Self::InvalidPlaneOffset { offset } => {
                write!(f, "plane offset must be finite, got {offset}")
            }
            Self::InvalidRect => write!(
                f,
                "section rectangle must have finite, strictly increasing bounds"
            ),
            Self::InvalidOptions => write!(f, "trace options are invalid or inconsistent"),
            Self::NonFiniteField { point, value } => {
                write!(f, "non-finite field value {value} at point {point:?}")
            }
            Self::NonFiniteResidual { point, residual } => {
                write!(
                    f,
                    "non-finite signed residual {residual} at point {point:?}"
                )
            }
            Self::NonFiniteGradient { point, gradient } => {
                write!(f, "non-finite gradient {gradient:?} at point {point:?}")
            }
            Self::NonFinitePoint { point } => write!(f, "non-finite point {point:?}"),
            Self::GradientTooSmall {
                point,
                gradient_norm,
            } => write!(
                f,
                "in-plane gradient norm {gradient_norm:e} is below minimum at {point:?}"
            ),
            Self::CorrectionFailed {
                point,
                iterations,
                estimated_distance,
            } => write!(
                f,
                "Newton correction did not converge after {iterations} updates at {point:?} \
                 (estimated distance {estimated_distance:e})"
            ),
            Self::StepFailed { point, step } => {
                write!(
                    f,
                    "could not take a predictor step of {step:e} from {point:?}"
                )
            }
            Self::MaxStepsExceeded { point, steps } => write!(
                f,
                "trace exceeded {steps} steps near {point:?} without closing or exiting"
            ),
        }
    }
}

impl std::error::Error for TraceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Eval(error) => Some(error),
            _ => None,
        }
    }
}

/// Traces all non-degenerate section curves inside `rect` on `plane`.
///
/// Seeds are found by scanning a coarse `opts.seed_grid` over `rect` for
/// exact-zero grid points and sign changes along grid edges, bisecting each
/// sign-changing edge and correcting the result onto `g = 0`. Every seed not
/// already covered by a traced polyline becomes a new curve: the tracer runs
/// both ways from the seed, stopping at the rectangle boundary or when a
/// passing segment closes within `opts.close_tolerance` of the seed. Closed
/// polylines end exactly on their seed.
///
/// Returned polylines are ordered deterministically by the scan order of their
/// first seed. Each point satisfies
/// `|f(point) - level| / ||grad_plane f(point)|| < spec.tol`, and every point
/// keeps the plane's normal coordinate equal to `plane.offset` exactly.
pub fn trace_section(
    s: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    o: &TraceOpts,
) -> Result<Vec<Polyline>, TraceError> {
    validate(s, plane, rect, o)?;
    let mut evaluator = ScalarEvaluator::new();
    let seeds = find_seeds(s, plane, rect, o, &mut evaluator)?;
    let cover_tolerance = (o.max_step * o.max_turn / 4.0)
        .max(o.close_tolerance)
        .max(s.tol);

    let mut traced: Vec<PlaneCurve> = Vec::new();
    for seed in seeds {
        if seed_is_covered(seed, &traced, cover_tolerance) {
            continue;
        }
        if let Some(curve) = trace_curve_from_seed(s, plane, rect, o, &mut evaluator, seed)? {
            traced.push(curve);
        }
    }

    Ok(traced
        .into_iter()
        .map(|curve| build_polyline(plane, &curve.points, curve.closed))
        .collect())
}

/// Validates configuration before evaluating the field.
fn validate(
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
) -> Result<(), TraceError> {
    if !spec.level.is_finite() {
        return Err(TraceError::InvalidLevel);
    }
    if !spec.tol.is_finite() || spec.tol <= 0.0 {
        return Err(TraceError::InvalidTolerance);
    }
    if !plane.offset.is_finite() {
        return Err(TraceError::InvalidPlaneOffset {
            offset: plane.offset,
        });
    }
    let finite_rect = rect
        .min
        .iter()
        .chain(rect.max.iter())
        .all(|coordinate| coordinate.is_finite());
    if !finite_rect || rect.min[0] >= rect.max[0] || rect.min[1] >= rect.max[1] {
        return Err(TraceError::InvalidRect);
    }
    validate_opts(opts)
}

/// Validates `TraceOpts` field by field.
pub(crate) fn validate_opts(opts: &TraceOpts) -> Result<(), TraceError> {
    let grid_valid = (1..=MAX_SEED_GRID_SIDE).contains(&opts.seed_grid[0])
        && (1..=MAX_SEED_GRID_SIDE).contains(&opts.seed_grid[1]);
    let steps_positive = opts.initial_step.is_finite() && opts.initial_step > 0.0;
    let min_valid = opts.min_step.is_finite() && opts.min_step > 0.0;
    let max_valid = opts.max_step.is_finite() && opts.max_step > 0.0;
    let step_order = min_valid
        && max_valid
        && opts.min_step <= opts.max_step
        && steps_positive
        && opts.initial_step >= opts.min_step
        && opts.initial_step <= opts.max_step;
    let turn_valid = opts.max_turn.is_finite() && opts.max_turn > 0.0 && opts.max_turn < FRAC_PI_2;
    let other_valid = opts.max_steps > 0
        && opts.max_corrections > 0
        && opts.min_gradient.is_finite()
        && opts.min_gradient > 0.0
        && opts.close_tolerance.is_finite()
        && opts.close_tolerance > 0.0;
    if grid_valid && step_order && turn_valid && other_valid {
        Ok(())
    } else {
        Err(TraceError::InvalidOptions)
    }
}

/// Maps plane coordinates `(u, v)` to three-dimensional field coordinates.
pub(crate) fn plane_point(plane: Plane, uv: [f64; 2]) -> [f64; 3] {
    let [u, v] = uv;
    match plane.axis {
        Axis::X => [plane.offset, u, v],
        Axis::Y => [u, plane.offset, v],
        Axis::Z => [u, v, plane.offset],
    }
}

/// Evaluates `f(plane_point) - level`, checking finiteness.
fn eval_plane_residual(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    uv: [f64; 2],
) -> Result<f64, TraceError> {
    let point = plane_point(plane, uv);
    let value = spec
        .field
        .eval_with(evaluator, point)
        .map_err(TraceError::Eval)?;
    if !value.is_finite() {
        return Err(TraceError::NonFiniteField { point, value });
    }
    let residual = value - spec.level;
    if !residual.is_finite() {
        return Err(TraceError::NonFiniteResidual { point, residual });
    }
    Ok(residual)
}

/// A sampled in-plane residual, gradient and safe norm.
pub(crate) struct PlaneSample {
    pub(crate) residual: f64,
    pub(crate) gradient: [f64; 2],
    pub(crate) gradient_norm: f64,
    pub(crate) point: [f64; 3],
}

/// Evaluates `g`, its in-plane gradient and checks both for finiteness and
/// minimum norm.
pub(crate) fn sample_plane(
    spec: &SurfaceSpec<'_>,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    uv: [f64; 2],
) -> Result<PlaneSample, TraceError> {
    let point = plane_point(plane, uv);
    let residual = eval_plane_residual(spec, evaluator, plane, uv)?;
    let gradient3 = spec
        .field
        .grad_with(evaluator, point)
        .map_err(TraceError::Eval)?;
    if !gradient3.iter().all(|component| component.is_finite()) {
        return Err(TraceError::NonFiniteGradient {
            point,
            gradient: gradient3,
        });
    }
    let [gx, gy, gz] = gradient3;
    let gradient = match plane.axis {
        Axis::X => [gy, gz],
        Axis::Y => [gx, gz],
        Axis::Z => [gx, gy],
    };
    let gradient_norm = gradient[0].hypot(gradient[1]);
    if !gradient_norm.is_finite() {
        return Err(TraceError::NonFiniteGradient {
            point,
            gradient: gradient3,
        });
    }
    if gradient_norm < opts.min_gradient {
        return Err(TraceError::GradientTooSmall {
            point,
            gradient_norm,
        });
    }
    Ok(PlaneSample {
        residual,
        gradient,
        gradient_norm,
        point,
    })
}

/// Returns the unit tangent `(-g_v, g_u) / ||grad g||`.
pub(crate) fn plane_tangent(sample: &PlaneSample) -> [f64; 2] {
    [
        -sample.gradient[1] / sample.gradient_norm,
        sample.gradient[0] / sample.gradient_norm,
    ]
}

/// Two-dimensional Newton correction of a plane point onto `g = 0`.
fn correct_2d(
    spec: &SurfaceSpec<'_>,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    start: [f64; 2],
) -> Result<[f64; 2], TraceError> {
    let mut point = start;
    if !point.iter().all(|coordinate| coordinate.is_finite()) {
        return Err(TraceError::NonFinitePoint {
            point: plane_point(plane, point),
        });
    }
    let mut last_estimate = f64::NAN;
    for iteration in 0..=opts.max_corrections {
        let sample = sample_plane(spec, opts, evaluator, plane, point)?;
        let estimated = sample.residual.abs() / sample.gradient_norm;
        if !estimated.is_finite() {
            return Err(TraceError::CorrectionFailed {
                point: sample.point,
                iterations: iteration,
                estimated_distance: estimated,
            });
        }
        if estimated < spec.tol {
            return Ok(point);
        }
        last_estimate = estimated;
        if iteration == opts.max_corrections {
            break;
        }
        let signed = sample.residual / sample.gradient_norm;
        let unit = [
            sample.gradient[0] / sample.gradient_norm,
            sample.gradient[1] / sample.gradient_norm,
        ];
        let next = [point[0] - signed * unit[0], point[1] - signed * unit[1]];
        if !next.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(TraceError::NonFinitePoint {
                point: plane_point(plane, next),
            });
        }
        point = next;
    }
    Err(TraceError::CorrectionFailed {
        point: plane_point(plane, point),
        iterations: opts.max_corrections,
        estimated_distance: last_estimate,
    })
}

/// A rectangle side used for boundary exit correction.
#[derive(Debug, Clone, Copy)]
enum PlaneBoundary {
    UMin,
    UMax,
    VMin,
    VMax,
}

/// Clips a corrected outside point back to the rectangle boundary and solves
/// `g = 0` along that boundary.
fn clip_exit(
    spec: &SurfaceSpec<'_>,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    rect: Rect2,
    inside: [f64; 2],
    outside: [f64; 2],
) -> Result<[f64; 2], TraceError> {
    let delta = [outside[0] - inside[0], outside[1] - inside[1]];
    let mut best_t = f64::INFINITY;
    let mut best_side = None;
    if delta[0] > 0.0 {
        let t = (rect.max[0] - inside[0]) / delta[0];
        if t < best_t {
            best_t = t;
            best_side = Some(PlaneBoundary::UMax);
        }
    } else if delta[0] < 0.0 {
        let t = (rect.min[0] - inside[0]) / delta[0];
        if t < best_t {
            best_t = t;
            best_side = Some(PlaneBoundary::UMin);
        }
    }
    if delta[1] > 0.0 {
        let t = (rect.max[1] - inside[1]) / delta[1];
        if t < best_t {
            best_t = t;
            best_side = Some(PlaneBoundary::VMax);
        }
    } else if delta[1] < 0.0 {
        let t = (rect.min[1] - inside[1]) / delta[1];
        if t < best_t {
            best_t = t;
            best_side = Some(PlaneBoundary::VMin);
        }
    }
    let Some(side) = best_side else {
        return Err(TraceError::StepFailed {
            point: plane_point(plane, outside),
            step: 0.0,
        });
    };
    let t = best_t.clamp(0.0, 1.0);
    let candidate = match side {
        PlaneBoundary::UMin => [rect.min[0], inside[1] + t * delta[1]],
        PlaneBoundary::UMax => [rect.max[0], inside[1] + t * delta[1]],
        PlaneBoundary::VMin => [inside[0] + t * delta[0], rect.min[1]],
        PlaneBoundary::VMax => [inside[0] + t * delta[0], rect.max[1]],
    };
    correct_on_boundary(spec, opts, evaluator, plane, side, candidate)
}

/// Solves `g = 0` on one fixed rectangle side with one-dimensional Newton.
fn correct_on_boundary(
    spec: &SurfaceSpec<'_>,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    side: PlaneBoundary,
    start: [f64; 2],
) -> Result<[f64; 2], TraceError> {
    let mut point = start;
    let mut last_estimate = f64::NAN;
    for iteration in 0..=opts.max_corrections {
        let sample = sample_plane(spec, opts, evaluator, plane, point)?;
        let estimated = sample.residual.abs() / sample.gradient_norm;
        if !estimated.is_finite() {
            return Err(TraceError::CorrectionFailed {
                point: sample.point,
                iterations: iteration,
                estimated_distance: estimated,
            });
        }
        if estimated < spec.tol {
            return Ok(point);
        }
        last_estimate = estimated;
        if iteration == opts.max_corrections {
            break;
        }
        let derivative = match side {
            PlaneBoundary::UMin | PlaneBoundary::UMax => sample.gradient[1],
            PlaneBoundary::VMin | PlaneBoundary::VMax => sample.gradient[0],
        };
        if !derivative.is_finite() || derivative.abs() < opts.min_gradient {
            return Err(TraceError::CorrectionFailed {
                point: sample.point,
                iterations: iteration,
                estimated_distance: estimated,
            });
        }
        let delta = sample.residual / derivative;
        if !delta.is_finite() {
            return Err(TraceError::CorrectionFailed {
                point: sample.point,
                iterations: iteration,
                estimated_distance: estimated,
            });
        }
        let next = match side {
            PlaneBoundary::UMin | PlaneBoundary::UMax => [point[0], point[1] - delta],
            PlaneBoundary::VMin | PlaneBoundary::VMax => [point[0] - delta, point[1]],
        };
        if !next.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(TraceError::NonFinitePoint {
                point: plane_point(plane, next),
            });
        }
        point = next;
    }
    Err(TraceError::CorrectionFailed {
        point: plane_point(plane, point),
        iterations: opts.max_corrections,
        estimated_distance: last_estimate,
    })
}

/// Computes one grid coordinate by interpolation with exact endpoints.
fn grid_coordinate(min: f64, max: f64, index: usize, steps: usize) -> Result<f64, TraceError> {
    if index == 0 {
        return Ok(min);
    }
    if index == steps {
        return Ok(max);
    }
    let steps32 = u32::try_from(steps).map_err(|_| TraceError::InvalidOptions)?;
    let index32 = u32::try_from(index).map_err(|_| TraceError::InvalidOptions)?;
    let fraction = f64::from(index32) / f64::from(steps32);
    Ok(min + (max - min) * fraction)
}

/// Returns whether `g0` and `g1` strictly straddle zero.
fn sign_change(g0: f64, g1: f64) -> bool {
    (g0 < 0.0 && g1 > 0.0) || (g0 > 0.0 && g1 < 0.0)
}

/// Bisects a grid edge whose endpoints strictly straddle zero.
fn bisect_edge(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    mut a: [f64; 2],
    mut b: [f64; 2],
    mut ga: f64,
) -> Result<[f64; 2], TraceError> {
    for _ in 0..BISECTION_STEPS {
        let width = (b[0] - a[0]).hypot(b[1] - a[1]);
        if width <= spec.tol {
            break;
        }
        let mid = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
        let gm = eval_plane_residual(spec, evaluator, plane, mid)?;
        if gm == 0.0 {
            return Ok(mid);
        }
        if (ga < 0.0) == (gm < 0.0) {
            a = mid;
            ga = gm;
        } else {
            b = mid;
        }
    }
    let _ = ga;
    Ok([f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])])
}

/// Samples `g` on the seed grid.
fn scan_grid(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
) -> Result<Vec<Vec<f64>>, TraceError> {
    let [nx, ny] = opts.seed_grid;
    let mut values = Vec::with_capacity(ny.saturating_add(1));
    for j in 0..=ny {
        let v = grid_coordinate(rect.min[1], rect.max[1], j, ny)?;
        let mut row = Vec::with_capacity(nx.saturating_add(1));
        for i in 0..=nx {
            let u = grid_coordinate(rect.min[0], rect.max[0], i, nx)?;
            row.push(eval_plane_residual(spec, evaluator, plane, [u, v])?);
        }
        values.push(row);
    }
    Ok(values)
}

/// Collects exact-zero vertices and sign-changing edge roots in scan order.
fn collect_raw_seeds(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
    values: &[Vec<f64>],
) -> Result<Vec<[f64; 2]>, TraceError> {
    let [nx, ny] = opts.seed_grid;
    let mut us = Vec::with_capacity(nx.saturating_add(1));
    for i in 0..=nx {
        us.push(grid_coordinate(rect.min[0], rect.max[0], i, nx)?);
    }
    let mut vs = Vec::with_capacity(ny.saturating_add(1));
    for j in 0..=ny {
        vs.push(grid_coordinate(rect.min[1], rect.max[1], j, ny)?);
    }
    let mut raw = Vec::new();
    for (j, row) in values.iter().enumerate() {
        let Some(&v) = vs.get(j) else {
            return Err(TraceError::InvalidOptions);
        };
        for (i, &g) in row.iter().enumerate() {
            let Some(&u) = us.get(i) else {
                return Err(TraceError::InvalidOptions);
            };
            if g == 0.0 {
                raw.push([u, v]);
            }
        }
    }
    for (j, row) in values.iter().enumerate() {
        let Some(&v) = vs.get(j) else {
            return Err(TraceError::InvalidOptions);
        };
        for (i, pair) in row.windows(2).enumerate() {
            let [g0, g1] = pair else {
                continue;
            };
            if sign_change(*g0, *g1) {
                let (Some(&u0), Some(&u1)) = (us.get(i), us.get(i + 1)) else {
                    return Err(TraceError::InvalidOptions);
                };
                raw.push(bisect_edge(spec, evaluator, plane, [u0, v], [u1, v], *g0)?);
            }
        }
    }
    for j in 0..ny {
        let (Some(row0), Some(row1), Some(&v0), Some(&v1)) =
            (values.get(j), values.get(j + 1), vs.get(j), vs.get(j + 1))
        else {
            return Err(TraceError::InvalidOptions);
        };
        for i in 0..=nx {
            let (Some(&g0), Some(&g1), Some(&u)) = (row0.get(i), row1.get(i), us.get(i)) else {
                return Err(TraceError::InvalidOptions);
            };
            if sign_change(g0, g1) {
                raw.push(bisect_edge(spec, evaluator, plane, [u, v0], [u, v1], g0)?);
            }
        }
    }
    Ok(raw)
}

/// Projects raw seeds onto the section curve and deduplicates identical roots.
fn find_seeds(
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
) -> Result<Vec<[f64; 2]>, TraceError> {
    let values = scan_grid(spec, evaluator, plane, rect, opts)?;
    let raw = collect_raw_seeds(spec, evaluator, plane, rect, opts, &values)?;
    let dedup_tolerance = (spec.tol * 4.0).max(1e-12);
    let mut seeds: Vec<[f64; 2]> = Vec::new();
    for candidate in raw {
        let projected = correct_2d(spec, opts, evaluator, plane, candidate)?;
        if !point_in_rect(rect, projected) {
            continue;
        }
        let duplicate = seeds
            .iter()
            .any(|seed| distance2d(*seed, projected) <= dedup_tolerance);
        if !duplicate {
            seeds.push(projected);
        }
    }
    Ok(seeds)
}

/// Returns whether `point` is inside or on the rectangle.
fn point_in_rect(rect: Rect2, point: [f64; 2]) -> bool {
    point[0] >= rect.min[0]
        && point[0] <= rect.max[0]
        && point[1] >= rect.min[1]
        && point[1] <= rect.max[1]
}

/// Euclidean distance in plane coordinates.
fn distance2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Distance from `p` to the segment `a..=b` in plane coordinates.
fn distance_point_segment2d(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 {
        return distance2d(a, p);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    let closest = [a[0] + t * dx, a[1] + t * dy];
    distance2d(closest, p)
}

/// Returns whether the segment `a..=b` passes within `tolerance` of `p`.
fn segment_near_point(a: [f64; 2], b: [f64; 2], p: [f64; 2], tolerance: f64) -> bool {
    distance_point_segment2d(p, a, b) <= tolerance
}

/// Returns whether a seed lies on an already traced polyline.
fn seed_is_covered(seed: [f64; 2], traced: &[PlaneCurve], tolerance: f64) -> bool {
    traced.iter().any(|curve| {
        curve.points.windows(2).any(|segment| {
            let [a, b] = segment else {
                return false;
            };
            distance_point_segment2d(seed, *a, *b) <= tolerance
        })
    })
}

/// Result of one accepted predictor-corrector step.
pub(crate) struct StepOutcome {
    pub(crate) point: [f64; 2],
    pub(crate) tangent: [f64; 2],
    pub(crate) chord: f64,
    pub(crate) turn: f64,
    pub(crate) used_step: f64,
}

/// Returns whether an error can be retried with a smaller predictor step.
fn is_recoverable(error: &TraceError) -> bool {
    !matches!(
        error,
        TraceError::Eval(_)
            | TraceError::InvalidLevel
            | TraceError::InvalidTolerance
            | TraceError::InvalidPlaneOffset { .. }
            | TraceError::InvalidRect
            | TraceError::InvalidOptions
    )
}

/// Attempts one predictor-corrector step at a fixed `step` length.
fn attempt_step(
    spec: &SurfaceSpec<'_>,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    current: [f64; 2],
    direction: [f64; 2],
    step: f64,
) -> Result<StepOutcome, TraceError> {
    let predicted = [
        current[0] + step * direction[0],
        current[1] + step * direction[1],
    ];
    if !predicted.iter().all(|coordinate| coordinate.is_finite()) {
        return Err(TraceError::NonFinitePoint {
            point: plane_point(plane, predicted),
        });
    }
    let corrected = correct_2d(spec, opts, evaluator, plane, predicted)?;
    let chord = distance2d(current, corrected);
    if !chord.is_finite() || chord <= 0.0 {
        return Err(TraceError::StepFailed {
            point: plane_point(plane, corrected),
            step,
        });
    }
    let sample = sample_plane(spec, opts, evaluator, plane, corrected)?;
    let raw_tangent = plane_tangent(&sample);
    let dot = raw_tangent[0] * direction[0] + raw_tangent[1] * direction[1];
    let (tangent, oriented_dot) = if dot < 0.0 {
        ([-raw_tangent[0], -raw_tangent[1]], -dot)
    } else {
        (raw_tangent, dot)
    };
    let turn = oriented_dot.clamp(-1.0, 1.0).acos();
    if turn > opts.max_turn * 4.0 {
        return Err(TraceError::StepFailed {
            point: plane_point(plane, corrected),
            step,
        });
    }
    Ok(StepOutcome {
        point: corrected,
        tangent,
        chord,
        turn,
        used_step: step,
    })
}

/// Retries a predictor step with halved lengths down to `min_step`.
pub(crate) fn take_step(
    spec: &SurfaceSpec<'_>,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    current: [f64; 2],
    direction: [f64; 2],
    requested_step: f64,
) -> Result<StepOutcome, TraceError> {
    let mut step = requested_step.clamp(opts.min_step, opts.max_step);
    let mut last_error = None;
    for _ in 0..=MAX_STEP_RETRIES {
        match attempt_step(spec, opts, evaluator, plane, current, direction, step) {
            Ok(outcome) => return Ok(outcome),
            Err(error) if is_recoverable(&error) => {
                last_error = Some(error);
                if step <= opts.min_step {
                    break;
                }
                step = (step * 0.5).max(opts.min_step);
            }
            Err(error) => return Err(error),
        }
    }
    match last_error {
        Some(error) => Err(error),
        None => Err(TraceError::StepFailed {
            point: plane_point(plane, current),
            step,
        }),
    }
}

/// A traced planar curve in `(u, v)` coordinates before 3D conversion.
struct PlaneCurve {
    points: Vec<[f64; 2]>,
    closed: bool,
}

/// Traces one direction from `seed`, stopping at closure or rectangle exit.
fn trace_direction(
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    seed: [f64; 2],
    seed_tangent: [f64; 2],
) -> Result<PlaneCurve, TraceError> {
    let mut points = vec![seed];
    let mut current = seed;
    let mut tangent = seed_tangent;
    let mut step = opts.initial_step;
    for _ in 0..opts.max_steps {
        let outcome = take_step(spec, opts, evaluator, plane, current, tangent, step)?;
        let next = outcome.point;
        if !point_in_rect(rect, next) {
            let boundary = clip_exit(spec, opts, evaluator, plane, rect, current, next)?;
            let last = points.last().copied();
            if last != Some(boundary) {
                points.push(boundary);
            }
            return Ok(PlaneCurve {
                points,
                closed: false,
            });
        }
        if points.len() >= 2 {
            let alignment =
                outcome.tangent[0] * seed_tangent[0] + outcome.tangent[1] * seed_tangent[1];
            if alignment > 0.5 && segment_near_point(current, next, seed, opts.close_tolerance) {
                points.push(seed);
                return Ok(PlaneCurve {
                    points,
                    closed: true,
                });
            }
        }
        points.push(next);
        current = next;
        tangent = outcome.tangent;
        let curvature = if outcome.chord > 0.0 {
            outcome.turn / outcome.chord
        } else {
            0.0
        };
        let target = if curvature > 1e-12 {
            (opts.max_turn / curvature).clamp(opts.min_step, opts.max_step)
        } else {
            opts.max_step
        };
        step = (0.7 * outcome.used_step + 0.3 * target).clamp(opts.min_step, opts.max_step);
    }
    Err(TraceError::MaxStepsExceeded {
        point: plane_point(plane, current),
        steps: opts.max_steps,
    })
}

/// Traces both directions from a seed and joins open halves.
fn trace_curve_from_seed(
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    seed: [f64; 2],
) -> Result<Option<PlaneCurve>, TraceError> {
    let sample = sample_plane(spec, opts, evaluator, plane, seed)?;
    let tangent = plane_tangent(&sample);
    let forward = trace_direction(spec, plane, rect, opts, evaluator, seed, tangent)?;
    if forward.closed {
        return Ok(Some(forward));
    }
    let backward_tangent = [-tangent[0], -tangent[1]];
    let backward = trace_direction(spec, plane, rect, opts, evaluator, seed, backward_tangent)?;
    if backward.closed {
        return Ok(Some(backward));
    }
    let mut combined = Vec::with_capacity(
        backward
            .points
            .len()
            .saturating_add(forward.points.len().saturating_sub(1)),
    );
    combined.extend(backward.points.iter().rev().copied());
    if let Some((_, rest)) = forward.points.split_first() {
        combined.extend(rest.iter().copied());
    }
    if combined.len() < 2 {
        Ok(None)
    } else {
        Ok(Some(PlaneCurve {
            points: combined,
            closed: false,
        }))
    }
}

/// Converts plane points into the public 3D polyline with arc lengths.
pub(crate) fn build_polyline(plane: Plane, points: &[[f64; 2]], closed: bool) -> Polyline {
    let mut out_points = Vec::with_capacity(points.len());
    let mut arc_lengths = Vec::with_capacity(points.len());
    let mut total = 0.0;
    let mut previous: Option<[f64; 3]> = None;
    for &uv in points {
        let point = plane_point(plane, uv);
        if let Some(prev) = previous {
            let [x, y, z] = point;
            let [px, py, pz] = prev;
            total += (x - px).hypot(y - py).hypot(z - pz);
        }
        out_points.push(point);
        arc_lengths.push(total);
        previous = Some(point);
    }
    Polyline {
        points: out_points,
        arc_lengths,
        closed,
    }
}
