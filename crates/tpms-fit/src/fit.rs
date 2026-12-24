// SPDX-License-Identifier: Apache-2.0

//! Deterministic least-squares curve fitting with a banded solve.
//!
//! Implements algorithms A7-A10 approved in `docs/algorithms/` and decision
//! D-021 (`docs/decisions/D-021-curve-fit-contract.md`). Parameters come from
//! chord length or centripetal spacing (A7), knots follow the
//! Schoenberg-Whitney spacing rule (A8), and the endpoint-eliminated normal
//! equations are solved by banded Cholesky (A9) with a pivot-ratio guard
//! (A10). All arithmetic is scalar, non-fused `f64` in a fixed order.

use std::fmt;

use tpms_trace::{BoundaryCurve, Polyline};

use crate::bspline::{
    BSplineCurve, MAX_BASIS, MAX_DEGREE, SplineError, basis_funs_const, eval_curve_const,
    find_span_core,
};

/// A2 basis values on the crate-internal fast path for an already validated
/// degree, span and parameter (`docs/algorithms/a2-basisfuns.md`).
pub(crate) fn basis_funs_fast(
    span: usize,
    u: f64,
    degree: usize,
    knots: &[f64],
) -> Result<[f64; MAX_BASIS], SplineError> {
    let values = match degree {
        1 => basis_funs_const::<1>(span, u, knots),
        2 => basis_funs_const::<2>(span, u, knots),
        3 => basis_funs_const::<3>(span, u, knots),
        4 => basis_funs_const::<4>(span, u, knots),
        5 => basis_funs_const::<5>(span, u, knots),
        other => return Err(SplineError::UnsupportedDegree { degree: other }),
    };
    Ok(values)
}

/// A4 curve evaluation on the crate-internal fast path for a validated curve
/// and in-domain parameter (`docs/algorithms/a4-evaluate.md`).
fn eval_curve_fast(curve: &BSplineCurve, u: f64) -> Result<[f64; 3], SplineError> {
    let n = curve.ctrl().len().saturating_sub(1);
    let knots = curve.knots();
    let ctrl = curve.ctrl();
    match curve.degree() {
        1 => eval_curve_const::<1>(knots, n, ctrl, u),
        2 => eval_curve_const::<2>(knots, n, ctrl, u),
        3 => eval_curve_const::<3>(knots, n, ctrl, u),
        4 => eval_curve_const::<4>(knots, n, ctrl, u),
        5 => eval_curve_const::<5>(knots, n, ctrl, u),
        other => Err(SplineError::UnsupportedDegree { degree: other }),
    }
}

/// Default B-spline degree for [`fit_curve`] (cubic, guide section 18.2).
pub const DEFAULT_FIT_DEGREE: usize = 3;

/// Default absolute sample-error tolerance in input coordinate units.
pub const DEFAULT_FIT_TOLERANCE: f64 = 1e-3;

/// Default first control-point count tried by [`fit_curve`].
pub const DEFAULT_FIT_MIN_CONTROL_POINTS: usize = 4;

/// Default maximum control-point budget for [`fit_curve`].
pub const DEFAULT_FIT_MAX_CONTROL_POINTS: usize = 64;

/// Pipeline A10 pivot-ratio threshold: below this the factor is ill-conditioned.
const ILL_CONDITIONED_THRESHOLD: f64 = 1e-12;

/// Parameterisation rule used by [`fit_curve`] (A7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parameterization {
    /// Parameters proportional to cumulative Euclidean chord length.
    ChordLength,
    /// Parameters proportional to the square root of each chord length.
    Centripetal,
}

/// Options for [`fit_curve`] (decision D-021).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitOpts {
    /// B-spline degree in `1..=5`.
    pub degree: usize,
    /// Parameterisation rule (A7).
    pub parameterization: Parameterization,
    /// Maximum accepted Euclidean sample error, finite and strictly positive.
    pub tolerance: f64,
    /// First control-point count tried, at least `degree + 1`.
    pub min_control_points: usize,
    /// Maximum control-point budget; also capped at the point count.
    pub max_control_points: usize,
}

impl Default for FitOpts {
    fn default() -> Self {
        Self {
            degree: DEFAULT_FIT_DEGREE,
            parameterization: Parameterization::ChordLength,
            tolerance: DEFAULT_FIT_TOLERANCE,
            min_control_points: DEFAULT_FIT_MIN_CONTROL_POINTS,
            max_control_points: DEFAULT_FIT_MAX_CONTROL_POINTS,
        }
    }
}

/// Achieved result of one curve or surface fit (guide section 20).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitReport {
    /// Maximum Euclidean distance between the fitted geometry and a fitted
    /// sample point.
    pub max_error: f64,
    /// Arithmetic mean of the per-sample Euclidean distances.
    pub mean_error: f64,
    /// Number of control points in the accepted geometry: curve control
    /// points, or `rows * cols` for a surface.
    pub control_points: usize,
    /// Number of candidate fits attempted, at least one.
    pub iterations: usize,
    /// Data parameter where the maximum error was first attained; this is `u`
    /// for a surface fit and the sole curve parameter for a curve fit.
    pub worst_parameter: f64,
    /// `v` parameter where a surface maximum error was first attained; always
    /// `0.0` for a curve fit.
    pub worst_parameter_v: f64,
}

/// Typed failures of [`fit_curve`], [`crate::fit_patch`],
/// [`crate::fit_patch_refined`], [`crate::estimate_patch_error`] and their
/// A7-A11/N5 kernels.
#[derive(Debug, Clone, PartialEq)]
pub enum FitError {
    /// Fewer points were supplied than an operation requires.
    TooFewPoints {
        /// Minimum required count.
        needed: usize,
        /// Supplied count.
        available: usize,
    },
    /// A point has a `NaN` or infinite coordinate.
    NonFinitePoint {
        /// Zero-based point index.
        index: usize,
    },
    /// A consecutive chord has zero length.
    DuplicatePoint {
        /// Zero-based index of the point equal to its predecessor.
        index: usize,
    },
    /// A chord length or accumulated parameter weight is not finite.
    NonFiniteDistance {
        /// Zero-based point or segment index.
        index: usize,
    },
    /// Normalised parameters are not strictly increasing.
    NonIncreasingParameter {
        /// Zero-based parameter index.
        index: usize,
    },
    /// The requested degree is outside `1..=MAX_DEGREE`.
    UnsupportedDegree {
        /// Rejected degree.
        degree: usize,
    },
    /// The requested tolerance is not finite and strictly positive.
    InvalidTolerance {
        /// Rejected tolerance.
        tolerance: f64,
    },
    /// Control-point bounds are inconsistent or below `degree + 1`.
    InvalidControlPointBounds {
        /// Requested minimum control-point count.
        min: usize,
        /// Requested maximum control-point count.
        max: usize,
    },
    /// A checked size or index calculation overflowed.
    IndexOverflow,
    /// A parameter is `NaN` or infinite.
    NonFiniteParameter {
        /// Zero-based parameter index.
        index: usize,
    },
    /// Parameters do not span exactly `[0, 1]`.
    InvalidParameterDomain {
        /// Zero-based index of the offending endpoint.
        index: usize,
    },
    /// Parameter and point counts differ.
    InvalidParameterCount {
        /// Expected count.
        expected: usize,
        /// Supplied count.
        actual: usize,
    },
    /// A B-spline kernel rejected a validated-looking input.
    Spline(SplineError),
    /// A banded matrix has an invalid size or half-bandwidth.
    InvalidBandwidth {
        /// Row count.
        n: usize,
        /// Requested half-bandwidth.
        half_bw: usize,
    },
    /// Banded storage has the wrong number of entries.
    InvalidBandedLength {
        /// Expected entry count.
        expected: usize,
        /// Supplied entry count.
        actual: usize,
    },
    /// A banded matrix entry is `NaN` or infinite.
    NonFiniteMatrix {
        /// Zero-based row.
        row: usize,
        /// Zero-based column.
        col: usize,
    },
    /// A Cholesky pivot is non-positive or non-finite.
    NotPositiveDefinite {
        /// Zero-based row of the failed pivot.
        index: usize,
    },
    /// The A10 pivot ratio is below `1e-12`.
    IllConditioned {
        /// Computed `min_diag / max_diag` ratio.
        pivot_ratio: f64,
    },
    /// A right-hand side has the wrong length.
    InvalidRhsLength {
        /// Expected length.
        expected: usize,
        /// Supplied length.
        actual: usize,
    },
    /// A right-hand side entry is `NaN` or infinite.
    NonFiniteRhs {
        /// Zero-based entry index.
        index: usize,
    },
    /// A solved entry is `NaN` or infinite.
    NonFiniteSolution {
        /// Zero-based solution index.
        index: usize,
    },
    /// The surface sample grid has invalid dimensions, overflows, or its
    /// point count differs from `nu * nv`.
    InvalidSampleGrid {
        /// Grid sample count along `u` (rows).
        nu: usize,
        /// Grid sample count along `v` (columns).
        nv: usize,
        /// Supplied flat grid point count.
        len: usize,
    },
    /// A patch boundary curve degree differs from the requested fit degree.
    EdgeDegreeMismatch {
        /// Offending boundary curve.
        edge: BoundaryCurve,
        /// Requested surface degree (`FitOpts::degree`).
        expected: usize,
        /// Degree of the supplied curve.
        actual: usize,
    },
    /// Two opposite boundary curves have different control-point counts.
    EdgeControlCountMismatch {
        /// Offending boundary curve (the one compared against its opposite).
        edge: BoundaryCurve,
        /// Control count of the reference edge (`c0` or `d0`).
        expected: usize,
        /// Control count of the offending edge (`c1` or `d1`).
        actual: usize,
    },
    /// Two opposite boundary curves have knot vectors that differ bitwise.
    EdgeKnotMismatch {
        /// Offending boundary curve (the one compared against its opposite).
        edge: BoundaryCurve,
        /// Zero-based index of the first differing knot.
        index: usize,
    },
    /// A patch boundary curve is not clamped to the exact unit domain.
    EdgeNotClamped {
        /// Boundary curve whose knots are not clamped to `[0, 1]`.
        edge: BoundaryCurve,
    },
    /// A grid corner and an incident boundary-curve endpoint differ bitwise.
    CornerMismatch {
        /// Corner index in the D-023 order: `0=(0,0)`, `1=(1,0)`,
        /// `2=(0,1)`, `3=(1,1)`.
        corner: usize,
        /// Exact grid corner coordinate.
        expected: [f64; 3],
        /// Supplied boundary-curve endpoint coordinate.
        actual: [f64; 3],
    },
    /// A residual, accumulated right-hand side, error or report sum is not
    /// finite at a sample.
    NonFiniteError {
        /// Zero-based flat row-major sample index.
        sample: usize,
    },
    /// `SurfaceSpec::level` is not finite.
    InvalidLevel {
        /// Rejected level value.
        level: f64,
    },
    /// An error-estimate grid has a side below 2, overflows, or exceeds
    /// `MAX_ERROR_ESTIMATE_SAMPLES`.
    InvalidEstimateResolution {
        /// Requested dense-grid count along `u`.
        nu: usize,
        /// Requested dense-grid count along `v`.
        nv: usize,
    },
    /// Field value or gradient evaluation failed at a dense-grid sample.
    FieldEvaluation {
        /// Zero-based flat row-major dense-grid sample index.
        sample: usize,
    },
    /// The field value, gradient or gradient norm is not finite at a
    /// dense-grid sample.
    NonFiniteField {
        /// Zero-based flat row-major dense-grid sample index.
        sample: usize,
    },
    /// The gradient norm is non-positive or below the projection minimum
    /// `1e-6` at a dense-grid sample.
    DegenerateGradient {
        /// Zero-based flat row-major dense-grid sample index.
        sample: usize,
        /// Computed finite gradient norm.
        gradient_norm: f64,
    },
    /// Initial patch edge control counts exceed the per-direction budget.
    InitialControlPointsOverBudget {
        /// Initial `u` control count (`c0`/`c1`).
        u: usize,
        /// Initial `v` control count (`d0`/`d1`).
        v: usize,
        /// `FitOpts::max_control_points` cap per direction.
        max: usize,
    },
    /// The control-point budget was exhausted before the tolerance was met.
    ToleranceNotMet {
        /// Report of the final candidate fit.
        report: FitReport,
    },
}

fn fmt_degree(f: &mut fmt::Formatter<'_>, degree: usize) -> fmt::Result {
    write!(
        f,
        "unsupported degree {degree}; supported degrees are 1..={MAX_DEGREE}"
    )
}

fn fmt_tolerance(f: &mut fmt::Formatter<'_>, tolerance: f64) -> fmt::Result {
    write!(
        f,
        "tolerance must be finite and positive, got {tolerance:?}"
    )
}

fn fmt_domain(f: &mut fmt::Formatter<'_>, index: usize) -> fmt::Result {
    write!(
        f,
        "parameter {index} does not belong to an exact [0, 1] domain"
    )
}

fn fmt_pivot(f: &mut fmt::Formatter<'_>, index: usize) -> fmt::Result {
    write!(
        f,
        "Cholesky pivot at row {index} is not positive and finite"
    )
}

fn fmt_tolerance_not_met(f: &mut fmt::Formatter<'_>, report: &FitReport) -> fmt::Result {
    write!(
        f,
        "fit did not meet tolerance after {} iterations ({} control points, max error {:?})",
        report.iterations, report.control_points, report.max_error
    )
}

fn fmt_edge_degree(
    f: &mut fmt::Formatter<'_>,
    edge: BoundaryCurve,
    expected: usize,
    actual: usize,
) -> fmt::Result {
    write!(
        f,
        "boundary curve {edge:?} has degree {actual}, expected {expected}"
    )
}

fn fmt_edge_count(
    f: &mut fmt::Formatter<'_>,
    edge: BoundaryCurve,
    expected: usize,
    actual: usize,
) -> fmt::Result {
    write!(
        f,
        "boundary curve {edge:?} has {actual} control points, expected {expected}"
    )
}

fn fmt_edge_knot(f: &mut fmt::Formatter<'_>, edge: BoundaryCurve, index: usize) -> fmt::Result {
    write!(
        f,
        "boundary curve {edge:?} knot {index} differs from its opposite edge"
    )
}

fn fmt_corner(
    f: &mut fmt::Formatter<'_>,
    corner: usize,
    expected: [f64; 3],
    actual: [f64; 3],
) -> fmt::Result {
    write!(
        f,
        "corner {corner} mismatch: grid {expected:?} vs edge endpoint {actual:?}"
    )
}

impl fmt::Display for FitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewPoints { needed, available } => {
                write!(f, "need at least {needed} points, got {available}")
            }
            Self::NonFinitePoint { index } => write!(f, "point {index} is not finite"),
            Self::DuplicatePoint { index } => {
                write!(f, "point {index} duplicates the previous point")
            }
            Self::NonFiniteDistance { index } => {
                write!(
                    f,
                    "chord or parameter weight at index {index} is not finite"
                )
            }
            Self::NonIncreasingParameter { index } => {
                write!(f, "parameter {index} is not strictly increasing")
            }
            Self::UnsupportedDegree { degree } => fmt_degree(f, *degree),
            Self::InvalidTolerance { tolerance } => fmt_tolerance(f, *tolerance),
            Self::InvalidControlPointBounds { min, max } => {
                write!(f, "invalid control-point bounds {min}..={max}")
            }
            Self::IndexOverflow => write!(f, "size or index arithmetic overflowed"),
            Self::NonFiniteParameter { index } => {
                write!(f, "parameter {index} is not finite")
            }
            Self::InvalidParameterDomain { index } => fmt_domain(f, *index),
            Self::InvalidParameterCount { expected, actual } => {
                write!(f, "expected {expected} parameters, got {actual}")
            }
            Self::Spline(error) => write!(f, "B-spline error: {error}"),
            Self::InvalidBandwidth { n, half_bw } => {
                write!(
                    f,
                    "invalid half-bandwidth {half_bw} for a {n}-row banded matrix"
                )
            }
            Self::InvalidBandedLength { expected, actual } => {
                write!(f, "expected {expected} banded entries, got {actual}")
            }
            Self::NonFiniteMatrix { row, col } => {
                write!(f, "banded matrix entry ({row}, {col}) is not finite")
            }
            Self::NotPositiveDefinite { index } => fmt_pivot(f, *index),
            Self::IllConditioned { pivot_ratio } => {
                write!(
                    f,
                    "banded system is ill-conditioned (pivot ratio {pivot_ratio:e})"
                )
            }
            Self::InvalidRhsLength { expected, actual } => {
                write!(
                    f,
                    "expected a right-hand side of length {expected}, got {actual}"
                )
            }
            Self::NonFiniteRhs { index } => {
                write!(f, "right-hand side entry {index} is not finite")
            }
            Self::NonFiniteSolution { index } => {
                write!(f, "solution entry {index} is not finite")
            }
            Self::InvalidSampleGrid { nu, nv, len } => {
                write!(f, "invalid sample grid {nu}x{nv} with {len} points")
            }
            Self::EdgeDegreeMismatch {
                edge,
                expected,
                actual,
            } => fmt_edge_degree(f, *edge, *expected, *actual),
            Self::EdgeControlCountMismatch {
                edge,
                expected,
                actual,
            } => fmt_edge_count(f, *edge, *expected, *actual),
            Self::EdgeKnotMismatch { edge, index } => fmt_edge_knot(f, *edge, *index),
            Self::EdgeNotClamped { edge } => {
                write!(f, "boundary curve {edge:?} is not clamped to [0, 1]")
            }
            Self::CornerMismatch {
                corner,
                expected,
                actual,
            } => fmt_corner(f, *corner, *expected, *actual),
            Self::NonFiniteError { sample } => {
                write!(f, "fit residual or error at sample {sample} is not finite")
            }
            other => fmt_extended_error(f, other),
        }
    }
}

/// Formats the D-023 edge/corner errors and the P1-15/D-024 refinement errors.
fn fmt_extended_error(f: &mut fmt::Formatter<'_>, error: &FitError) -> fmt::Result {
    match error {
        FitError::EdgeDegreeMismatch {
            edge,
            expected,
            actual,
        } => fmt_edge_degree(f, *edge, *expected, *actual),
        FitError::EdgeControlCountMismatch {
            edge,
            expected,
            actual,
        } => fmt_edge_count(f, *edge, *expected, *actual),
        FitError::EdgeKnotMismatch { edge, index } => fmt_edge_knot(f, *edge, *index),
        FitError::EdgeNotClamped { edge } => {
            write!(f, "boundary curve {edge:?} is not clamped to [0, 1]")
        }
        FitError::CornerMismatch {
            corner,
            expected,
            actual,
        } => fmt_corner(f, *corner, *expected, *actual),
        FitError::InvalidLevel { level } => {
            write!(f, "surface level must be finite, got {level:?}")
        }
        FitError::InvalidEstimateResolution { nu, nv } => {
            write!(
                f,
                "invalid error-estimate resolution {nu}x{nv}; both sides must be >= 2 \
                 and the product must not exceed 4,000,000"
            )
        }
        FitError::FieldEvaluation { sample } => {
            write!(f, "field evaluation failed at dense-grid sample {sample}")
        }
        FitError::NonFiniteField { sample } => {
            write!(
                f,
                "field value, gradient or gradient norm at dense-grid sample {sample} \
                 is not finite"
            )
        }
        FitError::DegenerateGradient {
            sample,
            gradient_norm,
        } => {
            write!(
                f,
                "gradient norm {gradient_norm:e} at dense-grid sample {sample} is \
                 degenerate (must be finite and at least 1e-6)"
            )
        }
        FitError::InitialControlPointsOverBudget { u, v, max } => {
            write!(
                f,
                "initial patch edges use {u}x{v} control points, over the per-direction \
                 budget of {max}"
            )
        }
        FitError::ToleranceNotMet { report } => fmt_tolerance_not_met(f, report),
        _ => write!(f, "fit error"),
    }
}

impl std::error::Error for FitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spline(error) => Some(error),
            _ => None,
        }
    }
}

/// Fits a clamped B-spline curve to a polyline with fixed end points
/// (A7-A10; `docs/algorithms/a7-parameterize.md`,
/// `docs/algorithms/a8-knot-placement.md`,
/// `docs/algorithms/a9-lsq-cholesky.md`,
/// `docs/algorithms/a10-conditioning-guard.md`).
///
/// `points` supplies the ordered data; its cached arc lengths and `closed` flag
/// are not trusted. The first and last control points are copied bitwise from
/// the first and last input points. Candidate control counts start at
/// `opts.min_control_points`, increase by two, and stop at the effective budget
/// `min(opts.max_control_points, points.points.len())`. The first candidate
/// whose maximum Euclidean sample error is at most `opts.tolerance` is
/// returned; otherwise [`FitError::ToleranceNotMet`] carries the final report.
///
/// # Errors
///
/// Returns [`FitError`] for invalid options or bounds, fewer points than
/// needed, non-finite or duplicate points, non-finite distances, a collapsed
/// parameterisation, an ill-conditioned or non-positive-definite banded
/// system, a non-finite solution, a B-spline validation failure, or a budget
/// exhausted before tolerance.
pub fn fit_curve(points: &Polyline, opts: &FitOpts) -> Result<(BSplineCurve, FitReport), FitError> {
    validate_options(opts)?;
    let data = &points.points;
    if data.len() < 2 {
        return Err(FitError::TooFewPoints {
            needed: 2,
            available: data.len(),
        });
    }
    if data.len() < opts.min_control_points {
        return Err(FitError::TooFewPoints {
            needed: opts.min_control_points,
            available: data.len(),
        });
    }

    let parameters = parameterize(data, opts.parameterization)?;
    let budget = opts.max_control_points.min(data.len());
    let mut control_points = opts.min_control_points;
    let mut iterations = 1_usize;

    loop {
        let knots = placement_knots(opts.degree, control_points, &parameters)?;
        let ctrl = solve_least_squares(opts.degree, &knots, &parameters, data)?;
        let curve = BSplineCurve::new(opts.degree, knots, ctrl).map_err(FitError::Spline)?;
        let report = evaluate_report(&curve, data, &parameters, iterations)?;
        if report.max_error <= opts.tolerance {
            return Ok((curve, report));
        }
        if control_points >= budget {
            return Err(FitError::ToleranceNotMet { report });
        }
        let next = control_points.saturating_add(2).min(budget);
        if next == control_points {
            return Err(FitError::ToleranceNotMet { report });
        }
        control_points = next;
        iterations = iterations.saturating_add(1);
    }
}

/// Fits an ordered polyline with caller-supplied degree and clamped knot
/// vector (A13; `docs/algorithms/a13-fixed-knot-curve-fit.md`, D-026).
///
/// `points` supplies the ordered data; its cached arc lengths and `closed` flag
/// are not trusted. The control-point count is implied by the knots:
/// `controls = knots.len() - degree - 1`, and must lie in
/// `[degree + 1, points.points.len()]`. The first and last control points are
/// copied bitwise from the first and last input points, while the supplied
/// knots are copied bitwise into the returned [`BSplineCurve`]. The returned
/// [`FitReport`] evaluates that curve at the A7 data parameters with
/// `iterations = 1`.
///
/// # Errors
///
/// Returns [`FitError`] for an unsupported degree, fewer than two points, a
/// knot count implying too few or too many controls, non-finite or duplicate
/// points, non-finite distances, a collapsed parameterisation, invalid knot
/// vectors rejected by [`BSplineCurve::new`], an ill-conditioned or
/// non-positive-definite A9/A10 banded system, or a non-finite solution or
/// report value.
pub fn fit_curve_fixed_knots(
    points: &Polyline,
    degree: usize,
    knots: &[f64],
    parameterization: Parameterization,
) -> Result<(BSplineCurve, FitReport), FitError> {
    if !(1..=MAX_DEGREE).contains(&degree) {
        return Err(FitError::UnsupportedDegree { degree });
    }
    let data = &points.points;
    if data.len() < 2 {
        return Err(FitError::TooFewPoints {
            needed: 2,
            available: data.len(),
        });
    }
    let minimum = degree.saturating_add(1);
    let control_points = match knots.len().checked_sub(minimum) {
        Some(count) if count >= minimum => count,
        Some(count) => {
            return Err(FitError::TooFewPoints {
                needed: minimum,
                available: count,
            });
        }
        None => {
            return Err(FitError::Spline(SplineError::KnotCount {
                expected: minimum,
                actual: knots.len(),
            }));
        }
    };
    if control_points > data.len() {
        return Err(FitError::TooFewPoints {
            needed: control_points,
            available: data.len(),
        });
    }
    let parameters = parameterize(data, parameterization)?;
    let probe = vec![[0.0; 3]; control_points];
    BSplineCurve::new(degree, knots.to_vec(), probe).map_err(FitError::Spline)?;
    let ctrl = solve_least_squares(degree, knots, &parameters, data)?;
    let curve = BSplineCurve::new(degree, knots.to_vec(), ctrl).map_err(FitError::Spline)?;
    let report = evaluate_report(&curve, data, &parameters, 1)?;
    Ok((curve, report))
}

pub(crate) fn validate_options(opts: &FitOpts) -> Result<(), FitError> {
    if !(1..=MAX_DEGREE).contains(&opts.degree) {
        return Err(FitError::UnsupportedDegree {
            degree: opts.degree,
        });
    }
    if !opts.tolerance.is_finite() || opts.tolerance <= 0.0 {
        return Err(FitError::InvalidTolerance {
            tolerance: opts.tolerance,
        });
    }
    if opts.min_control_points < opts.degree + 1
        || opts.max_control_points < opts.min_control_points
    {
        return Err(FitError::InvalidControlPointBounds {
            min: opts.min_control_points,
            max: opts.max_control_points,
        });
    }
    Ok(())
}

/// A7: chord-length or centripetal parameters on `[0, 1]`
/// (`docs/algorithms/a7-parameterize.md`).
pub(crate) fn parameterize(
    points: &[[f64; 3]],
    kind: Parameterization,
) -> Result<Vec<f64>, FitError> {
    if points.len() < 2 {
        return Err(FitError::TooFewPoints {
            needed: 2,
            available: points.len(),
        });
    }
    for (index, point) in points.iter().enumerate() {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(FitError::NonFinitePoint { index });
        }
    }

    let mut parameters = Vec::with_capacity(points.len());
    parameters.push(0.0);
    let mut total = 0.0;
    for (index, pair) in points.windows(2).enumerate() {
        let point_index = index.saturating_add(1);
        let chord = chord_distance(pair[0], pair[1]);
        if !chord.is_finite() {
            return Err(FitError::NonFiniteDistance { index: point_index });
        }
        if chord == 0.0 {
            return Err(FitError::DuplicatePoint { index: point_index });
        }
        let weight = match kind {
            Parameterization::ChordLength => chord,
            Parameterization::Centripetal => chord.sqrt(),
        };
        if !weight.is_finite() || weight <= 0.0 {
            return Err(FitError::NonFiniteDistance { index: point_index });
        }
        total += weight;
        if !total.is_finite() || total <= 0.0 {
            return Err(FitError::NonFiniteDistance { index: point_index });
        }
        parameters.push(total);
    }

    let last_index = points.len().saturating_sub(1);
    let mut previous = 0.0;
    for (index, value) in parameters.iter_mut().enumerate().take(last_index).skip(1) {
        let normalized = *value / total;
        if !normalized.is_finite() || normalized <= previous {
            return Err(FitError::NonIncreasingParameter { index });
        }
        if normalized >= 1.0 {
            return Err(FitError::NonIncreasingParameter { index: last_index });
        }
        *value = normalized;
        previous = normalized;
    }
    if let Some(last) = parameters.last_mut() {
        if previous >= 1.0 {
            return Err(FitError::NonIncreasingParameter { index: last_index });
        }
        *last = 1.0;
    }
    Ok(parameters)
}

/// A8: clamped Schoenberg-Whitney knots for `control_points` controls
/// (`docs/algorithms/a8-knot-placement.md`).
pub(crate) fn placement_knots(
    degree: usize,
    control_points: usize,
    parameters: &[f64],
) -> Result<Vec<f64>, FitError> {
    if !(1..=MAX_DEGREE).contains(&degree) {
        return Err(FitError::UnsupportedDegree { degree });
    }
    let minimum = degree.saturating_add(1);
    if control_points < minimum {
        return Err(FitError::TooFewPoints {
            needed: minimum,
            available: control_points,
        });
    }
    if parameters.len() < control_points {
        return Err(FitError::TooFewPoints {
            needed: control_points,
            available: parameters.len(),
        });
    }
    validate_parameters(parameters)?;

    let count = parameters.len();
    let spans = control_points.saturating_sub(degree);
    let knot_count = control_points
        .checked_add(degree)
        .and_then(|value| value.checked_add(1))
        .ok_or(FitError::IndexOverflow)?;
    let mut knots = vec![0.0; knot_count];
    for knot in knots.iter_mut().skip(control_points) {
        *knot = 1.0;
    }

    let mut previous = None;
    for j in 1..spans {
        let numerator = j.checked_mul(count).ok_or(FitError::IndexOverflow)?;
        let parameter_index = numerator / spans;
        let Some(&value) = parameters.get(parameter_index) else {
            return Err(FitError::IndexOverflow);
        };
        if previous.is_some_and(|prior| value <= prior) {
            return Err(FitError::NonIncreasingParameter {
                index: degree.saturating_add(j),
            });
        }
        previous = Some(value);
        let knot_index = degree.saturating_add(j);
        let Some(knot) = knots.get_mut(knot_index) else {
            return Err(FitError::IndexOverflow);
        };
        *knot = value;
    }
    Ok(knots)
}

fn validate_parameters(parameters: &[f64]) -> Result<(), FitError> {
    if parameters.len() < 2 {
        return Err(FitError::TooFewPoints {
            needed: 2,
            available: parameters.len(),
        });
    }
    let mut previous = None;
    for (index, &value) in parameters.iter().enumerate() {
        if !value.is_finite() {
            return Err(FitError::NonFiniteParameter { index });
        }
        if previous.is_some_and(|prior| value <= prior) {
            return Err(FitError::NonIncreasingParameter { index });
        }
        previous = Some(value);
    }
    let first = parameters.first().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;
    let last_index = parameters.len().saturating_sub(1);
    let last = parameters.last().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;
    if first != 0.0 {
        return Err(FitError::InvalidParameterDomain { index: 0 });
    }
    if last.to_bits() != 1.0_f64.to_bits() {
        return Err(FitError::InvalidParameterDomain { index: last_index });
    }
    Ok(())
}

/// A9: endpoint-constrained least-squares solve for the interior controls
/// (`docs/algorithms/a9-lsq-cholesky.md`).
pub(crate) fn solve_least_squares(
    degree: usize,
    knots: &[f64],
    parameters: &[f64],
    points: &[[f64; 3]],
) -> Result<Vec<[f64; 3]>, FitError> {
    let control_points = validated_control_count(degree, knots, parameters, points)?;
    let first = points.first().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;
    let last = points.last().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;
    let mut ctrl = vec![[0.0; 3]; control_points];
    if let Some(slot) = ctrl.first_mut() {
        *slot = first;
    }
    if let Some(slot) = ctrl.last_mut() {
        *slot = last;
    }

    let interior = control_points.saturating_sub(2);
    if interior == 0 {
        enforce_planar_coordinates(&mut ctrl, points);
        return Ok(ctrl);
    }

    let half_bw = degree.min(interior.saturating_sub(1));
    let (matrix, rhs) =
        assemble_normal_equations(degree, knots, parameters, points, control_points, half_bw)?;
    let factor = banded_cholesky_factor(interior, half_bw, &matrix)?;
    solve_interior_coordinates(&factor, &rhs, &mut ctrl, interior)?;
    enforce_planar_coordinates(&mut ctrl, points);
    Ok(ctrl)
}

fn validated_control_count(
    degree: usize,
    knots: &[f64],
    parameters: &[f64],
    points: &[[f64; 3]],
) -> Result<usize, FitError> {
    if !(1..=MAX_DEGREE).contains(&degree) {
        return Err(FitError::UnsupportedDegree { degree });
    }
    if points.len() < 2 {
        return Err(FitError::TooFewPoints {
            needed: 2,
            available: points.len(),
        });
    }
    if parameters.len() != points.len() {
        return Err(FitError::InvalidParameterCount {
            expected: points.len(),
            actual: parameters.len(),
        });
    }
    validate_parameters(parameters)?;
    let control_points =
        knots
            .len()
            .checked_sub(degree.saturating_add(1))
            .ok_or(FitError::Spline(SplineError::KnotCount {
                expected: degree.saturating_add(1),
                actual: knots.len(),
            }))?;
    let minimum = degree.saturating_add(1);
    if control_points < minimum {
        return Err(FitError::TooFewPoints {
            needed: minimum,
            available: control_points,
        });
    }
    if control_points > points.len() {
        return Err(FitError::TooFewPoints {
            needed: control_points,
            available: points.len(),
        });
    }
    Ok(control_points)
}

/// Assembles the lower-banded normal matrix and RHS of the interior controls
/// (A9, `docs/algorithms/a9-lsq-cholesky.md`).
fn assemble_normal_equations(
    degree: usize,
    knots: &[f64],
    parameters: &[f64],
    points: &[[f64; 3]],
    control_points: usize,
    half_bw: usize,
) -> Result<(Vec<f64>, Vec<[f64; 3]>), FitError> {
    let n = control_points.saturating_sub(1);
    let interior = control_points.saturating_sub(2);
    let stride = half_bw.checked_add(1).ok_or(FitError::IndexOverflow)?;
    let matrix_len = interior
        .checked_mul(stride)
        .ok_or(FitError::IndexOverflow)?;
    let mut matrix = vec![0.0; matrix_len];
    let mut rhs = vec![[0.0; 3]; interior];
    let first = points.first().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;
    let last = points.last().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;

    for i in 1..points.len().saturating_sub(1) {
        let point = points.get(i).copied().ok_or(FitError::TooFewPoints {
            needed: i.saturating_add(1),
            available: points.len(),
        })?;
        let u = parameters
            .get(i)
            .copied()
            .ok_or(FitError::NonFiniteParameter { index: i })?;
        let span = find_span_core(knots, degree, n, u);
        let basis = basis_funs_fast(span, u, degree, knots).map_err(FitError::Spline)?;
        let active_start = span
            .checked_sub(degree)
            .ok_or(FitError::Spline(SplineError::InvalidSpan { span }))?;

        let mut target = point;
        for (r, &weight) in basis.iter().take(degree.saturating_add(1)).enumerate() {
            let global = active_start.saturating_add(r);
            if global == 0 {
                for (slot, &coordinate) in target.iter_mut().zip(first.iter()) {
                    *slot -= weight * coordinate;
                }
            } else if global == n {
                for (slot, &coordinate) in target.iter_mut().zip(last.iter()) {
                    *slot -= weight * coordinate;
                }
            }
        }

        for (r, &row_weight) in basis.iter().take(degree.saturating_add(1)).enumerate() {
            let global = active_start.saturating_add(r);
            if global == 0 || global > n.saturating_sub(1) {
                continue;
            }
            let row = global.saturating_sub(1);
            let Some(rhs_row) = rhs.get_mut(row) else {
                return Err(FitError::IndexOverflow);
            };
            for (slot, &coordinate) in rhs_row.iter_mut().zip(target.iter()) {
                *slot += row_weight * coordinate;
            }

            for (s, &column_weight) in basis.iter().take(degree.saturating_add(1)).enumerate() {
                let column_global = active_start.saturating_add(s);
                if column_global == 0
                    || column_global > n.saturating_sub(1)
                    || column_global > global
                {
                    continue;
                }
                let column = column_global.saturating_sub(1);
                let delta = row.saturating_sub(column);
                if delta > half_bw {
                    return Err(FitError::InvalidBandwidth {
                        n: interior,
                        half_bw,
                    });
                }
                band_add(&mut matrix, row, delta, stride, row_weight * column_weight)?;
            }
        }
    }
    Ok((matrix, rhs))
}

fn solve_interior_coordinates(
    factor: &BandedCholesky,
    rhs: &[[f64; 3]],
    ctrl: &mut [[f64; 3]],
    interior: usize,
) -> Result<(), FitError> {
    let mut work = vec![0.0; interior];
    for coordinate in 0..3 {
        for (slot, row) in work.iter_mut().zip(rhs.iter()) {
            *slot = row.get(coordinate).copied().unwrap_or(0.0);
        }
        factor.solve(&mut work)?;
        for (index, &value) in work.iter().enumerate() {
            if !value.is_finite() {
                return Err(FitError::NonFiniteSolution { index });
            }
            let control_index = index.saturating_add(1);
            let Some(control) = ctrl.get_mut(control_index) else {
                return Err(FitError::IndexOverflow);
            };
            if let Some(slot) = control.get_mut(coordinate) {
                *slot = value;
            }
        }
    }
    Ok(())
}

fn enforce_planar_coordinates(ctrl: &mut [[f64; 3]], points: &[[f64; 3]]) {
    let Some(first) = points.first() else {
        return;
    };
    for coordinate in 0..3 {
        let Some(&value) = first.get(coordinate) else {
            continue;
        };
        if points
            .iter()
            .all(|point| point.get(coordinate).copied() == Some(value))
        {
            for control in ctrl.iter_mut() {
                if let Some(slot) = control.get_mut(coordinate) {
                    *slot = value;
                }
            }
        }
    }
}

/// A10-guarded banded Cholesky factor of a symmetric positive-definite matrix
/// (`docs/algorithms/a9-lsq-cholesky.md`,
/// `docs/algorithms/a10-conditioning-guard.md`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BandedCholesky {
    n: usize,
    half_bw: usize,
    lower: Vec<f64>,
}

/// Factors a symmetric positive-definite banded matrix stored as its lower
/// triangle, row-major with `half_bw + 1` entries per row, and applies the A10
/// pivot-ratio guard (`docs/algorithms/a9-lsq-cholesky.md`,
/// `docs/algorithms/a10-conditioning-guard.md`).
pub(crate) fn banded_cholesky_factor(
    n: usize,
    half_bw: usize,
    lower_band: &[f64],
) -> Result<BandedCholesky, FitError> {
    if n == 0 || half_bw >= n {
        return Err(FitError::InvalidBandwidth { n, half_bw });
    }
    let stride = half_bw.checked_add(1).ok_or(FitError::IndexOverflow)?;
    let expected = n.checked_mul(stride).ok_or(FitError::IndexOverflow)?;
    if lower_band.len() != expected {
        return Err(FitError::InvalidBandedLength {
            expected,
            actual: lower_band.len(),
        });
    }
    let mut lower = vec![0.0; expected];
    for i in 0..n {
        let j_start = i.saturating_sub(half_bw);
        for j in j_start..=i {
            let delta = i.saturating_sub(j);
            let matrix_entry = band_get(lower_band, i, delta, stride)?;
            if !matrix_entry.is_finite() {
                return Err(FitError::NonFiniteMatrix { row: i, col: j });
            }
            let mut sum = matrix_entry;
            for k in j_start..j {
                let left = band_get(&lower, i, i.saturating_sub(k), stride)?;
                let right = band_get(&lower, j, j.saturating_sub(k), stride)?;
                sum -= left * right;
            }
            if i == j {
                if !sum.is_finite() || sum <= 0.0 {
                    return Err(FitError::NotPositiveDefinite { index: i });
                }
                let diagonal = sum.sqrt();
                if !diagonal.is_finite() || diagonal <= 0.0 {
                    return Err(FitError::NotPositiveDefinite { index: i });
                }
                band_set(&mut lower, i, 0, stride, diagonal)?;
            } else {
                let diagonal = band_get(&lower, j, 0, stride)?;
                if !diagonal.is_finite() || diagonal <= 0.0 {
                    return Err(FitError::NotPositiveDefinite { index: j });
                }
                let value = sum / diagonal;
                if !value.is_finite() {
                    return Err(FitError::NotPositiveDefinite { index: i });
                }
                band_set(&mut lower, i, delta, stride, value)?;
            }
        }
    }

    let mut min_diagonal = f64::INFINITY;
    let mut max_diagonal: f64 = 0.0;
    for i in 0..n {
        let diagonal = band_get(&lower, i, 0, stride)?;
        if !diagonal.is_finite() || diagonal <= 0.0 {
            return Err(FitError::NotPositiveDefinite { index: i });
        }
        min_diagonal = min_diagonal.min(diagonal);
        max_diagonal = max_diagonal.max(diagonal);
    }
    if !max_diagonal.is_finite() || max_diagonal <= 0.0 || !min_diagonal.is_finite() {
        return Err(FitError::NotPositiveDefinite { index: 0 });
    }
    let pivot_ratio = min_diagonal / max_diagonal;
    if !pivot_ratio.is_finite() || pivot_ratio < ILL_CONDITIONED_THRESHOLD {
        return Err(FitError::IllConditioned { pivot_ratio });
    }
    Ok(BandedCholesky { n, half_bw, lower })
}

impl BandedCholesky {
    /// Solves one right-hand side, allocating the forward-substitution
    /// scratch vector for callers that do not reuse a buffer.
    pub(crate) fn solve(&self, rhs: &mut [f64]) -> Result<(), FitError> {
        let mut intermediate = vec![0.0; self.n];
        self.solve_with_scratch(rhs, &mut intermediate)
    }

    /// Solves one right-hand side using a caller-owned scratch buffer of
    /// length `n`, allowing repeated solves to reuse the factor and workspace.
    pub(crate) fn solve_with_scratch(
        &self,
        rhs: &mut [f64],
        intermediate: &mut [f64],
    ) -> Result<(), FitError> {
        if rhs.len() != self.n {
            return Err(FitError::InvalidRhsLength {
                expected: self.n,
                actual: rhs.len(),
            });
        }
        if intermediate.len() != self.n {
            return Err(FitError::InvalidRhsLength {
                expected: self.n,
                actual: intermediate.len(),
            });
        }
        let stride = self.half_bw.checked_add(1).ok_or(FitError::IndexOverflow)?;
        for i in 0..self.n {
            let mut sum = rhs.get(i).copied().ok_or(FitError::InvalidRhsLength {
                expected: self.n,
                actual: rhs.len(),
            })?;
            if !sum.is_finite() {
                return Err(FitError::NonFiniteRhs { index: i });
            }
            let k_start = i.saturating_sub(self.half_bw);
            for k in k_start..i {
                let left = band_get(&self.lower, i, i.saturating_sub(k), stride)?;
                let value = intermediate
                    .get(k)
                    .copied()
                    .ok_or(FitError::IndexOverflow)?;
                sum -= left * value;
            }
            let diagonal = band_get(&self.lower, i, 0, stride)?;
            let value = sum / diagonal;
            if !value.is_finite() {
                return Err(FitError::NonFiniteSolution { index: i });
            }
            if let Some(slot) = intermediate.get_mut(i) {
                *slot = value;
            }
        }

        for i in (0..self.n).rev() {
            let mut sum = intermediate
                .get(i)
                .copied()
                .ok_or(FitError::IndexOverflow)?;
            let k_end = i.saturating_add(self.half_bw).min(self.n.saturating_sub(1));
            if i < k_end {
                for k in i.saturating_add(1)..=k_end {
                    let left = band_get(&self.lower, k, k.saturating_sub(i), stride)?;
                    let value = rhs.get(k).copied().ok_or(FitError::InvalidRhsLength {
                        expected: self.n,
                        actual: rhs.len(),
                    })?;
                    sum -= left * value;
                }
            }
            let diagonal = band_get(&self.lower, i, 0, stride)?;
            let value = sum / diagonal;
            if !value.is_finite() {
                return Err(FitError::NonFiniteSolution { index: i });
            }
            if let Some(slot) = rhs.get_mut(i) {
                *slot = value;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn pivot_ratio(&self) -> f64 {
        let stride = self.half_bw.saturating_add(1);
        let mut min_diagonal = f64::INFINITY;
        let mut max_diagonal: f64 = 0.0;
        for i in 0..self.n {
            let diagonal = self
                .lower
                .get(i.saturating_mul(stride))
                .copied()
                .unwrap_or(0.0);
            min_diagonal = min_diagonal.min(diagonal);
            max_diagonal = max_diagonal.max(diagonal);
        }
        if max_diagonal > 0.0 {
            min_diagonal / max_diagonal
        } else {
            0.0
        }
    }
}

fn band_index(row: usize, offset: usize, stride: usize) -> Result<usize, FitError> {
    row.checked_mul(stride)
        .and_then(|base| base.checked_add(offset))
        .ok_or(FitError::IndexOverflow)
}

fn band_get(data: &[f64], row: usize, offset: usize, stride: usize) -> Result<f64, FitError> {
    let index = band_index(row, offset, stride)?;
    data.get(index)
        .copied()
        .ok_or(FitError::InvalidBandedLength {
            expected: index.saturating_add(1),
            actual: data.len(),
        })
}

pub(crate) fn band_add(
    data: &mut [f64],
    row: usize,
    offset: usize,
    stride: usize,
    value: f64,
) -> Result<(), FitError> {
    let index = band_index(row, offset, stride)?;
    let Some(slot) = data.get_mut(index) else {
        return Err(FitError::InvalidBandedLength {
            expected: index.saturating_add(1),
            actual: data.len(),
        });
    };
    *slot += value;
    Ok(())
}

fn band_set(
    data: &mut [f64],
    row: usize,
    offset: usize,
    stride: usize,
    value: f64,
) -> Result<(), FitError> {
    let index = band_index(row, offset, stride)?;
    let Some(slot) = data.get_mut(index) else {
        return Err(FitError::InvalidBandedLength {
            expected: index.saturating_add(1),
            actual: data.len(),
        });
    };
    *slot = value;
    Ok(())
}

fn evaluate_report(
    curve: &BSplineCurve,
    points: &[[f64; 3]],
    parameters: &[f64],
    iterations: usize,
) -> Result<FitReport, FitError> {
    if points.len() != parameters.len() {
        return Err(FitError::InvalidParameterCount {
            expected: points.len(),
            actual: parameters.len(),
        });
    }
    let mut sum = 0.0;
    let mut max_error = 0.0;
    let mut worst_parameter = parameters.first().copied().ok_or(FitError::TooFewPoints {
        needed: 2,
        available: 0,
    })?;
    for (index, (point, &parameter)) in points.iter().zip(parameters).enumerate() {
        let fitted = eval_curve_fast(curve, parameter).map_err(FitError::Spline)?;
        let error = chord_distance(fitted, *point);
        if !error.is_finite() {
            return Err(FitError::NonFiniteDistance { index });
        }
        if error > max_error {
            max_error = error;
            worst_parameter = parameter;
        }
        sum += error;
    }
    let mean_error = sum / f64_from_usize(points.len());
    Ok(FitReport {
        max_error,
        mean_error,
        control_points: curve.ctrl().len(),
        iterations,
        worst_parameter,
        worst_parameter_v: 0.0,
    })
}

pub(crate) fn chord_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let mut deltas = [0.0; 3];
    let mut scale = 0.0;
    for ((slot, &left), &right) in deltas.iter_mut().zip(a.iter()).zip(b.iter()) {
        let delta = right - left;
        if !delta.is_finite() {
            return f64::INFINITY;
        }
        let magnitude = delta.abs();
        *slot = magnitude;
        if magnitude > scale {
            scale = magnitude;
        }
    }
    if scale == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    for delta in deltas {
        let ratio = delta / scale;
        sum += ratio * ratio;
    }
    scale * sum.sqrt()
}

pub(crate) fn f64_from_usize(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bspline::{MAX_BASIS, eval_curve};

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

        fn point(&mut self) -> [f64; 3] {
            [
                self.range(-4.0, 4.0),
                self.range(-4.0, 4.0),
                self.range(-4.0, 4.0),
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

    fn assert_point_close(actual: [f64; 3], expected: [f64; 3], tolerance: f64, label: &str) {
        for (axis, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
            assert_close(a, e, tolerance, &format!("{label}[{axis}]"));
        }
    }

    fn seeded_parameters(count: usize) -> Vec<f64> {
        let mut rng = SplitMix64::new(20_261_222);
        let mut values: Vec<f64> = (0..count).map(|_| rng.range(0.0, 1.0)).collect();
        values.sort_by(f64::total_cmp);
        if let Some(first) = values.first_mut() {
            *first = 0.0;
        }
        if let Some(last) = values.last_mut() {
            *last = 1.0;
        }
        values
    }

    fn chord_parameters_oracle(points: &[[f64; 3]]) -> Vec<f64> {
        let mut cumulative = Vec::with_capacity(points.len());
        cumulative.push(0.0);
        let mut total = 0.0;
        for pair in points.windows(2) {
            total += chord_distance(pair[0], pair[1]);
            cumulative.push(total);
        }
        for value in &mut cumulative {
            *value /= total;
        }
        if let Some(last) = cumulative.last_mut() {
            *last = 1.0;
        }
        cumulative
    }

    fn dense_cholesky_solve(matrix: &[Vec<f64>], rhs: &[f64]) -> Vec<f64> {
        let n = matrix.len();
        let mut lower = vec![vec![0.0; n]; n];
        for i in 0..n {
            for j in 0..=i {
                let mut sum = matrix[i][j];
                for k in 0..j {
                    sum -= lower[i][k] * lower[j][k];
                }
                if i == j {
                    lower[i][j] = sum.sqrt();
                } else {
                    lower[i][j] = sum / lower[j][j];
                }
            }
        }
        let mut y = vec![0.0; n];
        for i in 0..n {
            let mut sum = rhs[i];
            for k in 0..i {
                sum -= lower[i][k] * y[k];
            }
            y[i] = sum / lower[i][i];
        }
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let mut sum = y[i];
            for k in i + 1..n {
                sum -= lower[k][i] * x[k];
            }
            x[i] = sum / lower[i][i];
        }
        x
    }

    fn banded_spd(rng: &mut SplitMix64, n: usize, half_bw: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
        let stride = half_bw + 1;
        let mut b = vec![0.0; n * stride];
        for i in 0..n {
            for delta in 0..=half_bw.min(i) {
                let value = if delta == 0 {
                    1.5 + rng.range(0.0, 1.0)
                } else {
                    rng.range(-0.8, 0.8)
                };
                b[i * stride + delta] = value;
            }
        }
        let mut lower = vec![0.0; n * stride];
        for i in 0..n {
            for delta in 0..=half_bw.min(i) {
                let j = i - delta;
                let mut sum = 0.0;
                for k in i.saturating_sub(half_bw)..=j {
                    let left = b[i * stride + (i - k)];
                    let right = b[j * stride + (j - k)];
                    sum += left * right;
                }
                lower[i * stride + delta] = sum;
            }
        }
        let mut dense = vec![vec![0.0; n]; n];
        for i in 0..n {
            for delta in 0..=half_bw.min(i) {
                let j = i - delta;
                let value = lower[i * stride + delta];
                dense[i][j] = value;
                dense[j][i] = value;
            }
        }
        (lower, dense)
    }

    fn normal_equations_residual(
        degree: usize,
        knots: &[f64],
        parameters: &[f64],
        points: &[[f64; 3]],
        ctrl: &[[f64; 3]],
    ) -> f64 {
        let n_ctrl = ctrl.len();
        let n = n_ctrl - 1;
        let last_point = points[points.len() - 1];
        let interior = n_ctrl - 2;
        let mut matrix = vec![vec![0.0; interior]; interior];
        let mut rhs = vec![[0.0; 3]; interior];
        for i in 1..points.len() - 1 {
            let span = find_span_core(knots, degree, n, parameters[i]);
            let basis =
                basis_funs_fast(span, parameters[i], degree, knots).expect("validated test basis");
            let active_start = span - degree;
            let mut target = points[i];
            for (r, &weight) in basis.iter().take(degree + 1).enumerate() {
                let global = active_start + r;
                if global == 0 {
                    for (slot, &coordinate) in target.iter_mut().zip(points[0].iter()) {
                        *slot -= weight * coordinate;
                    }
                } else if global == n {
                    for (slot, &coordinate) in target.iter_mut().zip(last_point.iter()) {
                        *slot -= weight * coordinate;
                    }
                }
            }
            for (r, &row_weight) in basis.iter().take(degree + 1).enumerate() {
                let row_global = active_start + r;
                if row_global == 0 || row_global >= n {
                    continue;
                }
                let row = row_global - 1;
                for (slot, &coordinate) in rhs[row].iter_mut().zip(target.iter()) {
                    *slot += row_weight * coordinate;
                }
                for (s, &column_weight) in basis.iter().take(degree + 1).enumerate() {
                    let column_global = active_start + s;
                    if column_global == 0 || column_global >= n {
                        continue;
                    }
                    let column = column_global - 1;
                    matrix[row][column] += row_weight * column_weight;
                }
            }
        }
        let mut max_residual: f64 = 0.0;
        let mut max_rhs: f64 = 0.0;
        for row in 0..interior {
            for coordinate in 0..3 {
                let mut value = rhs[row][coordinate];
                max_rhs = max_rhs.max(value.abs());
                for column in 0..interior {
                    value -= matrix[row][column] * ctrl[column + 1][coordinate];
                }
                max_residual = max_residual.max(value.abs());
            }
        }
        max_residual / max_rhs.max(1.0)
    }

    #[test]
    fn parameterisation_matches_the_naive_oracle() {
        let mut rng = SplitMix64::new(20_261_222);
        for count in [2, 3, 7, 31, 97] {
            let points: Vec<[f64; 3]> = (0..count).map(|_| rng.point()).collect();
            let expected = chord_parameters_oracle(&points);
            let actual =
                parameterize(&points, Parameterization::ChordLength).expect("chord parameters");
            assert_eq!(actual.len(), expected.len());
            for (index, (&a, &e)) in actual.iter().zip(&expected).enumerate() {
                assert_close(a, e, 1e-14, &format!("parameter {index}"));
            }
            assert_eq!(actual.first().copied(), Some(0.0));
            assert_eq!(actual.last().copied(), Some(1.0));
        }
    }

    #[test]
    fn knot_placement_matches_the_oracle_and_covers_every_span() {
        for degree in 1..=5 {
            for control_points in degree + 1..=20 {
                let parameters = seeded_parameters(41);
                let knots = placement_knots(degree, control_points, &parameters)
                    .expect("valid knot placement");
                assert_eq!(knots.len(), control_points + degree + 1);
                let spans = control_points - degree;
                for j in 1..spans {
                    let index = (j * parameters.len()) / spans;
                    assert_eq!(knots[degree + j], parameters[index]);
                }
                for knot in knots.iter().take(degree + 1) {
                    assert_eq!(*knot, 0.0);
                }
                for knot in knots.iter().skip(control_points) {
                    assert_eq!(*knot, 1.0);
                }
                for k in degree..control_points {
                    let count = parameters
                        .iter()
                        .filter(|&&u| knots[k] <= u && u < knots[k + 1])
                        .count();
                    assert!(count >= 1, "empty span {k} for degree {degree}");
                }
            }
        }
    }

    #[test]
    fn knot_placement_rejects_invalid_parameters() {
        let mut repeated = seeded_parameters(17);
        repeated[4] = repeated[3];
        assert_eq!(
            placement_knots(3, 8, &repeated),
            Err(FitError::NonIncreasingParameter { index: 4 })
        );
        assert_eq!(
            placement_knots(3, 8, &[0.25, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 1.0]),
            Err(FitError::InvalidParameterDomain { index: 0 })
        );
        assert_eq!(
            placement_knots(1, 4, &[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.9]),
            Err(FitError::InvalidParameterDomain { index: 7 })
        );
    }

    #[test]
    fn banded_cholesky_matches_a_dense_cholesky_oracle() {
        let mut rng = SplitMix64::new(20_261_222);
        for n in [1_usize, 2, 3, 7, 16, 31, 64] {
            for half_bw in 0..=5.min(n - 1) {
                let (lower, dense) = banded_spd(&mut rng, n, half_bw);
                let factor = banded_cholesky_factor(n, half_bw, &lower).expect("seeded SPD matrix");
                let rhs: Vec<f64> = (0..n).map(|_| rng.range(-1.0, 1.0)).collect();
                let expected = dense_cholesky_solve(&dense, &rhs);
                let mut actual = rhs.clone();
                factor.solve(&mut actual).expect("banded solve");
                for (index, (&a, &e)) in actual.iter().zip(&expected).enumerate() {
                    assert_close(a, e, 1e-12, &format!("n={n} bw={half_bw} x{index}"));
                }
                assert!(factor.pivot_ratio() >= ILL_CONDITIONED_THRESHOLD);
            }
        }
    }

    #[test]
    fn conditioning_guard_rejects_singular_and_ill_conditioned_systems() {
        let singular = vec![1.0, 0.0, 1.0, 1.0];
        assert!(matches!(
            banded_cholesky_factor(2, 1, &singular),
            Err(FitError::NotPositiveDefinite { .. })
        ));
        let indefinite = vec![1.0, -1.0];
        assert!(matches!(
            banded_cholesky_factor(2, 0, &indefinite),
            Err(FitError::NotPositiveDefinite { .. })
        ));
        let ill_conditioned = vec![1.0, 1e-26];
        match banded_cholesky_factor(2, 0, &ill_conditioned) {
            Err(FitError::IllConditioned { pivot_ratio }) => {
                assert!(pivot_ratio < ILL_CONDITIONED_THRESHOLD);
            }
            other => panic!("unexpected factor result: {other:?}"),
        }
        let moderate = vec![4.0, 0.0, 3.0, 1.0];
        assert!(banded_cholesky_factor(2, 1, &moderate).is_ok());
    }

    #[test]
    fn banded_kernel_rejects_bad_shapes_and_non_finite_values() {
        assert_eq!(
            banded_cholesky_factor(0, 0, &[]),
            Err(FitError::InvalidBandwidth { n: 0, half_bw: 0 })
        );
        assert_eq!(
            banded_cholesky_factor(2, 2, &[0.0; 6]),
            Err(FitError::InvalidBandwidth { n: 2, half_bw: 2 })
        );
        assert_eq!(
            banded_cholesky_factor(2, 1, &[1.0, 0.0, 1.0]),
            Err(FitError::InvalidBandedLength {
                expected: 4,
                actual: 3
            })
        );
        assert!(matches!(
            banded_cholesky_factor(2, 1, &[f64::NAN, 0.0, 1.0, 1.0]),
            Err(FitError::NonFiniteMatrix { .. })
        ));
        let factor = banded_cholesky_factor(2, 1, &[4.0, 0.0, 3.0, 1.0]).expect("moderate matrix");
        let mut wrong = vec![1.0; 3];
        assert_eq!(
            factor.solve(&mut wrong),
            Err(FitError::InvalidRhsLength {
                expected: 2,
                actual: 3
            })
        );
        let mut non_finite = vec![f64::NAN, 1.0];
        assert_eq!(
            factor.solve(&mut non_finite),
            Err(FitError::NonFiniteRhs { index: 0 })
        );
    }

    #[test]
    fn data_sampled_from_a_spline_is_recovered() {
        let mut rng = SplitMix64::new(20_261_222);
        for degree in 1..=5 {
            let control_points = degree + 5;
            let parameters = seeded_parameters(41);
            let knots =
                placement_knots(degree, control_points, &parameters).expect("valid knot placement");
            let target: Vec<[f64; 3]> = (0..control_points).map(|_| rng.point()).collect();
            let target_curve =
                BSplineCurve::new(degree, knots.clone(), target.clone()).expect("target curve");
            let points: Vec<[f64; 3]> = parameters
                .iter()
                .map(|&u| eval_curve(&target_curve, u).expect("target evaluation"))
                .collect();
            let fitted = solve_least_squares(degree, &knots, &parameters, &points)
                .expect("least-squares solve");
            for (index, (&actual, &expected)) in fitted.iter().zip(&target).enumerate() {
                assert_point_close(
                    actual,
                    expected,
                    1e-10,
                    &format!("degree {degree} control {index}"),
                );
            }
            let residual = normal_equations_residual(degree, &knots, &parameters, &points, &fitted);
            assert!(
                residual <= 1e-12,
                "degree {degree} normal residual {residual:e}"
            );
        }
    }

    #[test]
    fn solve_rejects_inconsistent_parameter_counts() {
        let points = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let knots = vec![0.0, 0.0, 0.5, 1.0, 1.0];
        assert_eq!(
            solve_least_squares(1, &knots, &[0.0, 1.0], &points),
            Err(FitError::InvalidParameterCount {
                expected: 3,
                actual: 2
            })
        );
    }

    #[test]
    fn max_basis_is_at_least_degree_plus_one() {
        const {
            assert!(MAX_BASIS > MAX_DEGREE);
        }
    }
}
