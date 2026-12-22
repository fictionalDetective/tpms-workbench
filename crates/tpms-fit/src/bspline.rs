// SPDX-License-Identifier: Apache-2.0

//! Deterministic B-spline core: knot-span search, basis values and
//! derivatives, and curve/surface evaluation.
//!
//! Implements algorithms A1-A4 approved in `docs/algorithms/` and decision
//! D-020 (`docs/decisions/D-020-bspline-core.md`). Hot-path kernels are
//! monomorphised over the compile-time degree `P` (1 to 5); the public
//! runtime-degree API validates inputs once and dispatches to those kernels.
//! All arithmetic is scalar, non-fused `f64` in a fixed order on fixed stack
//! arrays, so evaluation allocates nothing.

use std::fmt;

/// Highest supported B-spline degree (A1-A4, pipeline section 20).
pub const MAX_DEGREE: usize = 5;

/// Number of stack slots in the active basis window (`MAX_DEGREE + 1`).
pub const MAX_BASIS: usize = MAX_DEGREE + 1;

/// Largest supported derivative order (A3: `MAX_DEGREE + 1`).
pub const MAX_DERIV_ORDER: usize = MAX_DEGREE + 1;

/// Number of rows in a derivative table (`orders 0..=MAX_DERIV_ORDER`).
pub const MAX_DERIV_ROWS: usize = MAX_DERIV_ORDER + 1;

const DEGREE_F64: [f64; MAX_BASIS] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];

/// Typed failures of the B-spline core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplineError {
    /// Degree is outside `1..=MAX_DEGREE`.
    UnsupportedDegree {
        /// Rejected degree.
        degree: usize,
    },
    /// Control-point count is below `degree + 1`.
    TooFewControlPoints {
        /// Requested degree.
        degree: usize,
        /// Control points supplied along this direction.
        available: usize,
    },
    /// Knot vector length does not match the control-point count, or is
    /// below the minimum `2 * (degree + 1)` for a knot-only entry point.
    KnotCount {
        /// Required or minimum length.
        expected: usize,
        /// Supplied length.
        actual: usize,
    },
    /// A knot is `NaN` or infinite.
    NonFiniteKnot {
        /// Zero-based knot index.
        index: usize,
    },
    /// A knot is smaller than its predecessor.
    DecreasingKnot {
        /// Zero-based index of the first knot below its predecessor.
        index: usize,
    },
    /// A run of equal knots exceeds `degree + 1`.
    KnotMultiplicity {
        /// Zero-based index of the knot that makes the run too long.
        index: usize,
        /// Length of the equal-knot run.
        multiplicity: usize,
    },
    /// The first or last domain span has zero width.
    EmptyEndSpan {
        /// `true` for the span at the domain start, `false` at the end.
        start: bool,
    },
    /// A control point has a `NaN` or infinite coordinate.
    NonFiniteControlPoint {
        /// Zero-based flat index in row-major control-point order.
        index: usize,
    },
    /// Control-grid dimensions are empty or do not match the point count.
    InvalidControlGrid {
        /// Requested row count.
        rows: usize,
        /// Requested column count.
        cols: usize,
        /// Number of points supplied.
        len: usize,
    },
    /// The parameter is `NaN` or infinite.
    NonFiniteParameter,
    /// The parameter lies outside the spline's closed parameter domain.
    ParameterOutsideDomain,
    /// The span is out of range, empty, or does not contain the parameter
    /// under the right-open convention.
    InvalidSpan {
        /// Rejected span index.
        span: usize,
    },
    /// The requested derivative order exceeds `MAX_DERIV_ORDER`.
    UnsupportedOrder {
        /// Rejected order.
        order: usize,
        /// Largest supported order (`MAX_DERIV_ORDER`).
        max: usize,
    },
}

impl fmt::Display for SplineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedDegree { degree } => {
                write!(
                    f,
                    "unsupported B-spline degree {degree}; supported degrees are 1..={MAX_DEGREE}"
                )
            }
            Self::TooFewControlPoints { degree, available } => {
                write!(
                    f,
                    "degree {degree} needs at least {} control points, got {available}",
                    degree.saturating_add(1)
                )
            }
            Self::KnotCount { expected, actual } => {
                write!(f, "expected {expected} knots, got {actual}")
            }
            Self::NonFiniteKnot { index } => {
                write!(f, "knot at index {index} is not finite")
            }
            Self::DecreasingKnot { index } => {
                write!(f, "knot at index {index} decreases the knot vector")
            }
            Self::KnotMultiplicity {
                index,
                multiplicity,
            } => {
                write!(
                    f,
                    "knot multiplicity {multiplicity} at index {index} exceeds the supported maximum"
                )
            }
            Self::EmptyEndSpan { start } => {
                let end = if *start { "first" } else { "last" };
                write!(f, "the {end} knot span is empty")
            }
            Self::NonFiniteControlPoint { index } => {
                write!(f, "control point at index {index} is not finite")
            }
            Self::InvalidControlGrid { rows, cols, len } => {
                write!(f, "invalid control grid {rows}x{cols} with {len} points")
            }
            Self::NonFiniteParameter => write!(f, "parameter is not finite"),
            Self::ParameterOutsideDomain => {
                write!(f, "parameter lies outside the spline domain")
            }
            Self::InvalidSpan { span } => {
                write!(f, "span {span} is not valid for the parameter and knots")
            }
            Self::UnsupportedOrder { order, max } => {
                write!(f, "unsupported derivative order {order}; maximum is {max}")
            }
        }
    }
}

impl std::error::Error for SplineError {}

/// Validated B-spline curve with finite 3D control points.
///
/// Knots are finite and nondecreasing, knot multiplicity is at most
/// `degree + 1`, both domain end spans are non-empty, and at least
/// `degree + 1` control points are present. Construct with
/// [`BSplineCurve::new`]; these invariants hold for the lifetime of the value
/// and hot-path evaluation does not re-validate them.
#[derive(Debug, Clone, PartialEq)]
pub struct BSplineCurve {
    degree: usize,
    knots: Vec<f64>,
    ctrl: Vec<[f64; 3]>,
}

impl BSplineCurve {
    /// Validates and constructs a curve (A1-A4; `docs/algorithms/a4-evaluate.md`).
    pub fn new(degree: usize, knots: Vec<f64>, ctrl: Vec<[f64; 3]>) -> Result<Self, SplineError> {
        validate_degree(degree)?;
        if ctrl.len() < degree + 1 {
            return Err(SplineError::TooFewControlPoints {
                degree,
                available: ctrl.len(),
            });
        }
        validate_knots(degree, &knots, ctrl.len())?;
        validate_control_points(&ctrl)?;
        Ok(Self {
            degree,
            knots,
            ctrl,
        })
    }

    /// B-spline degree (`1..=MAX_DEGREE`).
    pub fn degree(&self) -> usize {
        self.degree
    }

    /// Validated nondecreasing knot vector.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }

    /// Control points in order of increasing basis index.
    pub fn ctrl(&self) -> &[[f64; 3]] {
        &self.ctrl
    }

    /// Closed parameter domain `[U_p, U_{n+1}]`.
    pub fn domain(&self) -> (f64, f64) {
        let low = self.knots.get(self.degree).copied().unwrap_or(0.0);
        let high = self.knots.get(self.ctrl.len()).copied().unwrap_or(0.0);
        (low, high)
    }
}

/// Validated row-major grid of finite 3D control points.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlGrid {
    rows: usize,
    cols: usize,
    points: Vec<[f64; 3]>,
}

impl ControlGrid {
    /// Creates a grid with `rows * cols` finite points in row-major order
    /// (pipeline section 20: flat row-major control points).
    pub fn new(rows: usize, cols: usize, points: Vec<[f64; 3]>) -> Result<Self, SplineError> {
        let Some(expected) = rows.checked_mul(cols) else {
            return Err(SplineError::InvalidControlGrid {
                rows,
                cols,
                len: points.len(),
            });
        };
        if rows == 0 || cols == 0 || points.len() != expected {
            return Err(SplineError::InvalidControlGrid {
                rows,
                cols,
                len: points.len(),
            });
        }
        validate_control_points(&points)?;
        Ok(Self { rows, cols, points })
    }

    /// Number of control rows (`u` direction).
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of control columns (`v` direction).
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Row-major control points (`rows * cols` entries).
    pub fn points(&self) -> &[[f64; 3]] {
        &self.points
    }

    /// Returns the control point at `(row, col)`, or `None` when out of range.
    pub fn get(&self, row: usize, col: usize) -> Option<[f64; 3]> {
        if row >= self.rows || col >= self.cols {
            return None;
        }
        let index = row.checked_mul(self.cols)?.checked_add(col)?;
        self.points.get(index).copied()
    }
}

/// Validated tensor-product B-spline surface.
///
/// Control points are stored row-major by `u` row and `v` column. Both knot
/// vectors satisfy the same invariants as [`BSplineCurve`], and the grid has
/// one row per `u` control point and one column per `v` control point
/// (A4; `docs/algorithms/a4-evaluate.md`).
#[derive(Debug, Clone, PartialEq)]
pub struct BSplineSurface {
    deg_u: usize,
    deg_v: usize,
    knots_u: Vec<f64>,
    knots_v: Vec<f64>,
    ctrl: ControlGrid,
}

impl BSplineSurface {
    /// Validates and constructs a tensor-product surface from both degrees,
    /// knot vectors and a finite row-major control grid
    /// (A4; `docs/algorithms/a4-evaluate.md`).
    pub fn new(
        deg_u: usize,
        deg_v: usize,
        knots_u: Vec<f64>,
        knots_v: Vec<f64>,
        ctrl: ControlGrid,
    ) -> Result<Self, SplineError> {
        validate_degree(deg_u)?;
        validate_degree(deg_v)?;
        if ctrl.rows() < deg_u + 1 {
            return Err(SplineError::TooFewControlPoints {
                degree: deg_u,
                available: ctrl.rows(),
            });
        }
        if ctrl.cols() < deg_v + 1 {
            return Err(SplineError::TooFewControlPoints {
                degree: deg_v,
                available: ctrl.cols(),
            });
        }
        validate_knots(deg_u, &knots_u, ctrl.rows())?;
        validate_knots(deg_v, &knots_v, ctrl.cols())?;
        Ok(Self {
            deg_u,
            deg_v,
            knots_u,
            knots_v,
            ctrl,
        })
    }

    /// Degree in the `u` direction (`1..=MAX_DEGREE`).
    pub fn deg_u(&self) -> usize {
        self.deg_u
    }

    /// Degree in the `v` direction (`1..=MAX_DEGREE`).
    pub fn deg_v(&self) -> usize {
        self.deg_v
    }

    /// Validated nondecreasing `u` knot vector.
    pub fn knots_u(&self) -> &[f64] {
        &self.knots_u
    }

    /// Validated nondecreasing `v` knot vector.
    pub fn knots_v(&self) -> &[f64] {
        &self.knots_v
    }

    /// Row-major control grid.
    pub fn ctrl(&self) -> &ControlGrid {
        &self.ctrl
    }

    /// Closed parameter domain `[U_p, U_{n+1}]` in the `u` direction.
    pub fn domain_u(&self) -> (f64, f64) {
        let low = self.knots_u.get(self.deg_u).copied().unwrap_or(0.0);
        let high = self.knots_u.get(self.ctrl.rows()).copied().unwrap_or(0.0);
        (low, high)
    }

    /// Closed parameter domain `[V_q, V_{m+1}]` in the `v` direction.
    pub fn domain_v(&self) -> (f64, f64) {
        let low = self.knots_v.get(self.deg_v).copied().unwrap_or(0.0);
        let high = self.knots_v.get(self.ctrl.cols()).copied().unwrap_or(0.0);
        (low, high)
    }
}

/// Curve derivatives returned by [`eval_curve_derivs`]
/// (A3/A4; `docs/algorithms/a3-dersbasisfuns.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveDerivs {
    /// `ders[row]` is the `row`-th derivative vector; rows above the
    /// requested order or above the curve degree are zero.
    pub ders: [[f64; 3]; MAX_DERIV_ROWS],
}

/// Surface point and first partial derivatives from
/// [`eval_surface_first_derivs`] (A4; `docs/algorithms/a4-evaluate.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceFirstDerivs {
    /// Surface position `S(u, v)`.
    pub point: [f64; 3],
    /// Partial derivative with respect to `u`.
    pub du: [f64; 3],
    /// Partial derivative with respect to `v`.
    pub dv: [f64; 3],
}

fn required_knot(knots: &[f64], index: usize) -> Result<f64, SplineError> {
    match knots.get(index) {
        Some(&value) => Ok(value),
        None => Err(SplineError::KnotCount {
            expected: index.saturating_add(1),
            actual: knots.len(),
        }),
    }
}

fn validate_degree(degree: usize) -> Result<(), SplineError> {
    if (1..=MAX_DEGREE).contains(&degree) {
        Ok(())
    } else {
        Err(SplineError::UnsupportedDegree { degree })
    }
}

fn validate_order(order: usize) -> Result<(), SplineError> {
    if order <= MAX_DERIV_ORDER {
        Ok(())
    } else {
        Err(SplineError::UnsupportedOrder {
            order,
            max: MAX_DERIV_ORDER,
        })
    }
}

fn validate_control_points(points: &[[f64; 3]]) -> Result<(), SplineError> {
    for (index, point) in points.iter().enumerate() {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(SplineError::NonFiniteControlPoint { index });
        }
    }
    Ok(())
}

/// Checks knot finiteness, order, multiplicity and non-empty end spans for a
/// vector whose length has already been matched to `n_ctrl`.
fn check_knots(degree: usize, knots: &[f64], n_ctrl: usize) -> Result<(), SplineError> {
    let mut run_start = 0_usize;
    let mut previous: Option<f64> = None;
    for (index, &knot) in knots.iter().enumerate() {
        if !knot.is_finite() {
            return Err(SplineError::NonFiniteKnot { index });
        }
        if let Some(prev) = previous {
            match knot.partial_cmp(&prev) {
                Some(std::cmp::Ordering::Less) => {
                    return Err(SplineError::DecreasingKnot { index });
                }
                Some(std::cmp::Ordering::Equal) => {
                    let multiplicity = index.saturating_sub(run_start).saturating_add(1);
                    if multiplicity > degree + 1 {
                        return Err(SplineError::KnotMultiplicity {
                            index,
                            multiplicity,
                        });
                    }
                }
                Some(std::cmp::Ordering::Greater) => {
                    run_start = index;
                }
                None => return Err(SplineError::NonFiniteKnot { index }),
            }
        }
        previous = Some(knot);
    }
    let start_low = required_knot(knots, degree)?;
    let start_high = required_knot(knots, degree + 1)?;
    if start_low >= start_high {
        return Err(SplineError::EmptyEndSpan { start: true });
    }
    let last_index = n_ctrl.saturating_sub(1);
    let end_low = required_knot(knots, last_index)?;
    let end_high = required_knot(knots, last_index + 1)?;
    if end_low >= end_high {
        return Err(SplineError::EmptyEndSpan { start: false });
    }
    Ok(())
}

fn validate_knots(degree: usize, knots: &[f64], n_ctrl: usize) -> Result<(), SplineError> {
    let expected = n_ctrl + degree + 1;
    if knots.len() != expected {
        return Err(SplineError::KnotCount {
            expected,
            actual: knots.len(),
        });
    }
    check_knots(degree, knots, n_ctrl)
}

/// Validates a knot-only entry point and returns the implied control count.
fn validate_knots_only(degree: usize, knots: &[f64]) -> Result<usize, SplineError> {
    let minimum = 2 * (degree + 1);
    if knots.len() < minimum {
        return Err(SplineError::KnotCount {
            expected: minimum,
            actual: knots.len(),
        });
    }
    let n_ctrl = knots.len() - degree - 1;
    check_knots(degree, knots, n_ctrl)?;
    Ok(n_ctrl)
}

fn validate_parameter(
    knots: &[f64],
    degree: usize,
    n_ctrl: usize,
    u: f64,
) -> Result<(), SplineError> {
    if !u.is_finite() {
        return Err(SplineError::NonFiniteParameter);
    }
    let low = required_knot(knots, degree)?;
    let high = required_knot(knots, n_ctrl)?;
    if u < low || u > high {
        return Err(SplineError::ParameterOutsideDomain);
    }
    Ok(())
}

fn validate_span(
    span: usize,
    degree: usize,
    knots: &[f64],
    n_ctrl: usize,
    u: f64,
) -> Result<(), SplineError> {
    let n = n_ctrl.saturating_sub(1);
    if span < degree || span > n {
        return Err(SplineError::InvalidSpan { span });
    }
    if span != find_span_core(knots, degree, n, u) {
        return Err(SplineError::InvalidSpan { span });
    }
    let lower = required_knot(knots, span)?;
    let upper = required_knot(knots, span + 1)?;
    if lower >= upper {
        return Err(SplineError::InvalidSpan { span });
    }
    Ok(())
}

macro_rules! dispatch_degree {
    ($degree:expr, $kernel:ident $(, $arg:expr)*) => {
        match $degree {
            1 => $kernel::<1>($($arg),*),
            2 => $kernel::<2>($($arg),*),
            3 => $kernel::<3>($($arg),*),
            4 => $kernel::<4>($($arg),*),
            5 => $kernel::<5>($($arg),*),
            other => return Err(SplineError::UnsupportedDegree { degree: other }),
        }
    };
}

macro_rules! dispatch_surface {
    ($deg_u:expr, $deg_v:expr, $kernel:ident $(, $arg:expr)*) => {
        match ($deg_u, $deg_v) {
            (1, 1) => $kernel::<1, 1>($($arg),*),
            (1, 2) => $kernel::<1, 2>($($arg),*),
            (1, 3) => $kernel::<1, 3>($($arg),*),
            (1, 4) => $kernel::<1, 4>($($arg),*),
            (1, 5) => $kernel::<1, 5>($($arg),*),
            (2, 1) => $kernel::<2, 1>($($arg),*),
            (2, 2) => $kernel::<2, 2>($($arg),*),
            (2, 3) => $kernel::<2, 3>($($arg),*),
            (2, 4) => $kernel::<2, 4>($($arg),*),
            (2, 5) => $kernel::<2, 5>($($arg),*),
            (3, 1) => $kernel::<3, 1>($($arg),*),
            (3, 2) => $kernel::<3, 2>($($arg),*),
            (3, 3) => $kernel::<3, 3>($($arg),*),
            (3, 4) => $kernel::<3, 4>($($arg),*),
            (3, 5) => $kernel::<3, 5>($($arg),*),
            (4, 1) => $kernel::<4, 1>($($arg),*),
            (4, 2) => $kernel::<4, 2>($($arg),*),
            (4, 3) => $kernel::<4, 3>($($arg),*),
            (4, 4) => $kernel::<4, 4>($($arg),*),
            (4, 5) => $kernel::<4, 5>($($arg),*),
            (5, 1) => $kernel::<5, 1>($($arg),*),
            (5, 2) => $kernel::<5, 2>($($arg),*),
            (5, 3) => $kernel::<5, 3>($($arg),*),
            (5, 4) => $kernel::<5, 4>($($arg),*),
            (5, 5) => $kernel::<5, 5>($($arg),*),
            (other_u, other_v) => {
                return Err(SplineError::UnsupportedDegree {
                    degree: other_u.max(other_v),
                });
            }
        }
    };
}

/// Finds the knot span containing `u`
/// (A1; `docs/algorithms/a1-find-span.md`).
///
/// Implements Piegl-Tiller Algorithm A2.1 with exact right-open comparisons:
/// the returned span `k` satisfies `U[k] <= u < U[k+1]` for `u < U[n+1]`,
/// and `u == U[n+1]` returns the last non-empty span `n`. This knot-only
/// entry validates degree, knots and parameter on every call; validated
/// curves and surfaces use the internal fast path.
pub fn find_span(degree: usize, knots: &[f64], u: f64) -> Result<usize, SplineError> {
    validate_degree(degree)?;
    let n_ctrl = validate_knots_only(degree, knots)?;
    validate_parameter(knots, degree, n_ctrl, u)?;
    let n = n_ctrl - 1;
    Ok(dispatch_degree!(degree, find_span_const, knots, n, u))
}

/// Computes the `degree + 1` non-zero B-spline basis values at `u` in the
/// given `span` (A2; `docs/algorithms/a2-basisfuns.md`).
///
/// `values[r]` is the basis function for control point `span - degree + r`;
/// slots above `degree` are zero. This validated entry checks the degree,
/// knots, parameter and span, then dispatches to the const-generic kernel.
/// The values are finite, non-negative and sum to one within `1e-13`.
pub fn basis_funs(
    span: usize,
    u: f64,
    degree: usize,
    knots: &[f64],
) -> Result<[f64; MAX_BASIS], SplineError> {
    validate_degree(degree)?;
    let n_ctrl = validate_knots_only(degree, knots)?;
    validate_parameter(knots, degree, n_ctrl, u)?;
    validate_span(span, degree, knots, n_ctrl, u)?;
    Ok(dispatch_degree!(degree, basis_funs_const, span, u, knots))
}

/// Computes basis values and their derivatives up to `order` at `u` in the
/// given `span` (A3; `docs/algorithms/a3-dersbasisfuns.md`).
///
/// `ders[row][r]` is the `row`-th derivative of the basis function for
/// control point `span - degree + r`; row 0 matches [`basis_funs`] and rows
/// above `degree` are exactly zero. Orders up to [`MAX_DERIV_ORDER`] are
/// supported; a larger request returns [`SplineError::UnsupportedOrder`].
pub fn basis_derivatives(
    span: usize,
    u: f64,
    degree: usize,
    order: usize,
    knots: &[f64],
) -> Result<[[f64; MAX_BASIS]; MAX_DERIV_ROWS], SplineError> {
    validate_degree(degree)?;
    validate_order(order)?;
    let n_ctrl = validate_knots_only(degree, knots)?;
    validate_parameter(knots, degree, n_ctrl, u)?;
    validate_span(span, degree, knots, n_ctrl, u)?;
    Ok(dispatch_degree!(
        degree,
        basis_derivatives_const,
        span,
        u,
        knots,
        order
    ))
}

/// Evaluates a validated curve at `u`
/// (A4, Algorithm A3.1; `docs/algorithms/a4-evaluate.md`).
///
/// Finds the span (A1), computes the basis values (A2) and contracts the
/// active control window in fixed order without allocating. The parameter is
/// checked for finiteness and domain membership on every call.
pub fn eval_curve(curve: &BSplineCurve, u: f64) -> Result<[f64; 3], SplineError> {
    validate_parameter(curve.knots(), curve.degree(), curve.ctrl().len(), u)?;
    let n = curve.ctrl().len().saturating_sub(1);
    dispatch_degree!(
        curve.degree(),
        eval_curve_const,
        curve.knots(),
        n,
        curve.ctrl(),
        u
    )
}

/// Evaluates a validated curve and its derivatives up to `order` at `u`
/// (A3/A4; `docs/algorithms/a3-dersbasisfuns.md`,
/// `docs/algorithms/a4-evaluate.md`).
///
/// `ders[0]` is the curve point; `ders[row]` is the `row`-th derivative.
/// Rows above `order` or above the curve degree are zero. Orders up to
/// [`MAX_DERIV_ORDER`] are supported.
pub fn eval_curve_derivs(
    curve: &BSplineCurve,
    u: f64,
    order: usize,
) -> Result<CurveDerivs, SplineError> {
    validate_order(order)?;
    validate_parameter(curve.knots(), curve.degree(), curve.ctrl().len(), u)?;
    let n = curve.ctrl().len().saturating_sub(1);
    dispatch_degree!(
        curve.degree(),
        eval_curve_derivs_const,
        curve.knots(),
        n,
        curve.ctrl(),
        u,
        order
    )
}

/// Evaluates a validated tensor-product surface at `(u, v)`
/// (A4, Algorithm A3.5; `docs/algorithms/a4-evaluate.md`).
///
/// Both parameters are checked for finiteness and domain membership on every
/// call. Evaluation uses stack basis arrays and slices the active control
/// rows and columns without allocating.
pub fn eval_surface(surface: &BSplineSurface, u: f64, v: f64) -> Result<[f64; 3], SplineError> {
    validate_parameter(surface.knots_u(), surface.deg_u(), surface.ctrl().rows(), u)?;
    validate_parameter(surface.knots_v(), surface.deg_v(), surface.ctrl().cols(), v)?;
    let n_u = surface.ctrl().rows().saturating_sub(1);
    let n_v = surface.ctrl().cols().saturating_sub(1);
    dispatch_surface!(
        surface.deg_u(),
        surface.deg_v(),
        eval_surface_const,
        surface.knots_u(),
        n_u,
        surface.knots_v(),
        n_v,
        surface.ctrl(),
        u,
        v
    )
}

/// Evaluates a validated surface position and first partial derivatives at
/// `(u, v)` (A3/A4; `docs/algorithms/a3-dersbasisfuns.md`,
/// `docs/algorithms/a4-evaluate.md`).
///
/// Accumulates `point`, `du` and `dv` in the same active control-block loop
/// with fixed order and no allocation. Rows and columns above the active
/// spans are not touched.
pub fn eval_surface_first_derivs(
    surface: &BSplineSurface,
    u: f64,
    v: f64,
) -> Result<SurfaceFirstDerivs, SplineError> {
    validate_parameter(surface.knots_u(), surface.deg_u(), surface.ctrl().rows(), u)?;
    validate_parameter(surface.knots_v(), surface.deg_v(), surface.ctrl().cols(), v)?;
    let n_u = surface.ctrl().rows().saturating_sub(1);
    let n_v = surface.ctrl().cols().saturating_sub(1);
    dispatch_surface!(
        surface.deg_u(),
        surface.deg_v(),
        eval_surface_first_derivs_const,
        surface.knots_u(),
        n_u,
        surface.knots_v(),
        n_v,
        surface.ctrl(),
        u,
        v
    )
}

fn knot_as_f64(index: usize) -> f64 {
    DEGREE_F64.get(index).copied().unwrap_or(0.0)
}

/// A1 binary span search with exact right-open comparisons and upper-end rule
/// (`docs/algorithms/a1-find-span.md`, Piegl-Tiller Algorithm A2.1).
pub(crate) fn find_span_core(knots: &[f64], degree: usize, n: usize, u: f64) -> usize {
    let high_knot = knots.get(n + 1).copied().unwrap_or(u);
    if u >= high_knot {
        return n;
    }
    let low_knot = knots.get(degree).copied().unwrap_or(u);
    if u <= low_knot {
        return degree;
    }
    let mut low = degree;
    let mut high = n + 1;
    let mut mid = low + (high - low) / 2;
    loop {
        let Some(&mid_low) = knots.get(mid) else {
            return mid;
        };
        let Some(&mid_high) = knots.get(mid + 1) else {
            return mid;
        };
        if u < mid_low || u >= mid_high {
            if u < mid_low {
                high = mid;
            } else {
                low = mid;
            }
            mid = low + (high - low) / 2;
        } else {
            return mid;
        }
    }
}

fn find_span_const<const P: usize>(knots: &[f64], n: usize, u: f64) -> usize {
    find_span_core(knots, P, n, u)
}

/// A2 basis values for a const-generic degree on fixed stack arrays
/// (`docs/algorithms/a2-basisfuns.md`, Piegl-Tiller Algorithm A2.2).
pub(crate) fn basis_funs_const<const P: usize>(
    span: usize,
    u: f64,
    knots: &[f64],
) -> [f64; MAX_BASIS] {
    let mut values = [0.0; MAX_BASIS];
    let mut left = [0.0; MAX_BASIS];
    let mut right = [0.0; MAX_BASIS];
    if let Some(first) = values.first_mut() {
        *first = 1.0;
    }
    for j in 1..=P {
        let right_knot = knots.get(span + j).copied().unwrap_or(u);
        let left_knot = knots.get(span + 1 - j).copied().unwrap_or(u);
        if let Some(slot) = right.get_mut(j) {
            *slot = right_knot - u;
        }
        if let Some(slot) = left.get_mut(j) {
            *slot = u - left_knot;
        }
        let mut saved = 0.0;
        for r in 0..j {
            let right_value = right.get(r + 1).copied().unwrap_or(0.0);
            let left_value = left.get(j - r).copied().unwrap_or(0.0);
            let denom = right_value + left_value;
            let current = values.get(r).copied().unwrap_or(0.0);
            let temp = if denom == 0.0 { 0.0 } else { current / denom };
            if let Some(slot) = values.get_mut(r) {
                *slot = saved + right_value * temp;
            }
            saved = left_value * temp;
        }
        if let Some(slot) = values.get_mut(j) {
            *slot = saved;
        }
    }
    values
}

fn ndu_at(ndu: &[[f64; MAX_BASIS]; MAX_BASIS], row: i32, col: i32) -> f64 {
    let Ok(row) = usize::try_from(row) else {
        return 0.0;
    };
    let Ok(col) = usize::try_from(col) else {
        return 0.0;
    };
    ndu.get(row)
        .and_then(|line| line.get(col))
        .copied()
        .unwrap_or(0.0)
}

fn coefficient_at(coefficients: &[[f64; MAX_BASIS]; 2], row: usize, col: usize) -> f64 {
    coefficients
        .get(row)
        .and_then(|line| line.get(col))
        .copied()
        .unwrap_or(0.0)
}

fn set_coefficient(coefficients: &mut [[f64; MAX_BASIS]; 2], row: usize, col: usize, value: f64) {
    if let Some(cell) = coefficients.get_mut(row).and_then(|line| line.get_mut(col)) {
        *cell = value;
    }
}

/// Builds the divided-difference coefficients for one basis function and
/// stores `ders[k][basis_index]` for `k = 1..=max_order`
/// (`docs/algorithms/a3-dersbasisfuns.md`, Algorithm A2.3).
fn fill_derivative_column<const P: usize>(
    ndu: &[[f64; MAX_BASIS]; MAX_BASIS],
    basis_index: usize,
    max_order: usize,
    ders: &mut [[f64; MAX_BASIS]; MAX_DERIV_ROWS],
) {
    let degree = i32::try_from(P).unwrap_or(0);
    let r = i32::try_from(basis_index).unwrap_or(0);
    let mut coefficients = [[0.0; MAX_BASIS]; 2];
    set_coefficient(&mut coefficients, 0, 0, 1.0);
    let mut source = 0_usize;
    let mut target = 1_usize;
    for k_usize in 1..=max_order {
        let k = i32::try_from(k_usize).unwrap_or(0);
        let reduced_r = r - k;
        let reduced_p = degree - k;
        let mut accumulator = 0.0;
        if r >= k {
            let denom = ndu_at(ndu, reduced_p + 1, reduced_r);
            let factor = if denom == 0.0 {
                0.0
            } else {
                coefficient_at(&coefficients, source, 0) / denom
            };
            set_coefficient(&mut coefficients, target, 0, factor);
            accumulator = factor * ndu_at(ndu, reduced_r, reduced_p);
        }
        let j_min = if reduced_r >= -1 { 1 } else { -reduced_r };
        let j_max = if r - 1 <= reduced_p {
            k - 1
        } else {
            degree - r
        };
        if j_min <= j_max {
            for j in j_min..=j_max {
                let Ok(j_index) = usize::try_from(j) else {
                    continue;
                };
                let denom = ndu_at(ndu, reduced_p + 1, reduced_r + j);
                let current = coefficient_at(&coefficients, source, j_index);
                let previous = if j_index == 0 {
                    0.0
                } else {
                    coefficient_at(&coefficients, source, j_index - 1)
                };
                let factor = if denom == 0.0 {
                    0.0
                } else {
                    (current - previous) / denom
                };
                set_coefficient(&mut coefficients, target, j_index, factor);
                accumulator += factor * ndu_at(ndu, reduced_r + j, reduced_p);
            }
        }
        if r <= reduced_p {
            let denom = ndu_at(ndu, reduced_p + 1, r);
            let previous_order = usize::try_from(k - 1).unwrap_or(0);
            let previous = coefficient_at(&coefficients, source, previous_order);
            let factor = if denom == 0.0 { 0.0 } else { -previous / denom };
            set_coefficient(&mut coefficients, target, k_usize, factor);
            accumulator += factor * ndu_at(ndu, r, reduced_p);
        }
        if let Some(cell) = ders
            .get_mut(k_usize)
            .and_then(|line| line.get_mut(basis_index))
        {
            *cell = accumulator;
        }
        std::mem::swap(&mut source, &mut target);
    }
}

/// Completes the A2.3 derivative table from the `ndu` triangle and scales
/// each derivative row by the falling factorial of the degree
/// (`docs/algorithms/a3-dersbasisfuns.md`).
fn finish_derivative_rows<const P: usize>(
    ndu: &[[f64; MAX_BASIS]; MAX_BASIS],
    max_order: usize,
    ders: &mut [[f64; MAX_BASIS]; MAX_DERIV_ROWS],
) {
    if max_order == 0 {
        return;
    }
    for basis_index in 0..=P {
        fill_derivative_column::<P>(ndu, basis_index, max_order, ders);
    }
    let degree = knot_as_f64(P);
    let mut falling = degree;
    for k in 1..=max_order {
        if let Some(row) = ders.get_mut(k) {
            for cell in row.iter_mut().take(P + 1) {
                *cell *= falling;
            }
        }
        falling *= degree - knot_as_f64(k);
    }
}

/// A3 basis derivatives for a const-generic degree on fixed stack arrays
/// (`docs/algorithms/a3-dersbasisfuns.md`, Piegl-Tiller Algorithm A2.3).
pub(crate) fn basis_derivatives_const<const P: usize>(
    span: usize,
    u: f64,
    knots: &[f64],
    order: usize,
) -> [[f64; MAX_BASIS]; MAX_DERIV_ROWS] {
    let mut ders = [[0.0; MAX_BASIS]; MAX_DERIV_ROWS];
    let mut ndu = [[0.0; MAX_BASIS]; MAX_BASIS];
    let mut left = [0.0; MAX_BASIS];
    let mut right = [0.0; MAX_BASIS];
    if let Some(cell) = ndu.first_mut().and_then(|line| line.first_mut()) {
        *cell = 1.0;
    }
    for j in 1..=P {
        let right_knot = knots.get(span + j).copied().unwrap_or(u);
        let left_knot = knots.get(span + 1 - j).copied().unwrap_or(u);
        if let Some(slot) = right.get_mut(j) {
            *slot = right_knot - u;
        }
        if let Some(slot) = left.get_mut(j) {
            *slot = u - left_knot;
        }
        let mut saved = 0.0;
        for r in 0..j {
            let right_value = right.get(r + 1).copied().unwrap_or(0.0);
            let left_value = left.get(j - r).copied().unwrap_or(0.0);
            let denom = right_value + left_value;
            if let Some(cell) = ndu.get_mut(j).and_then(|line| line.get_mut(r)) {
                *cell = denom;
            }
            let previous = ndu
                .get(r)
                .and_then(|line| line.get(j - 1))
                .copied()
                .unwrap_or(0.0);
            let temp = if denom == 0.0 { 0.0 } else { previous / denom };
            if let Some(cell) = ndu.get_mut(r).and_then(|line| line.get_mut(j)) {
                *cell = saved + right_value * temp;
            }
            saved = left_value * temp;
        }
        if let Some(cell) = ndu.get_mut(j).and_then(|line| line.get_mut(j)) {
            *cell = saved;
        }
    }
    for r in 0..=P {
        let value = ndu
            .get(r)
            .and_then(|line| line.get(P))
            .copied()
            .unwrap_or(0.0);
        if let Some(cell) = ders.first_mut().and_then(|line| line.get_mut(r)) {
            *cell = value;
        }
    }
    let max_order = order.min(P);
    finish_derivative_rows::<P>(&ndu, max_order, &mut ders);
    ders
}

/// A4 curve point evaluation for a const-generic degree, slicing the active
/// control window once (`docs/algorithms/a4-evaluate.md`, Algorithm A3.1).
pub(crate) fn eval_curve_const<const P: usize>(
    knots: &[f64],
    n: usize,
    ctrl: &[[f64; 3]],
    u: f64,
) -> Result<[f64; 3], SplineError> {
    let span = find_span_const::<P>(knots, n, u);
    let basis = basis_funs_const::<P>(span, u, knots);
    let Some(start) = span.checked_sub(P) else {
        return Err(SplineError::InvalidSpan { span });
    };
    let Some(window) = ctrl.get(start..=span) else {
        return Err(SplineError::InvalidSpan { span });
    };
    let Some(weights) = basis.get(..=P) else {
        return Err(SplineError::InvalidSpan { span });
    };
    let mut point = [0.0; 3];
    for (&weight, &control) in weights.iter().zip(window.iter()) {
        for (slot, &coordinate) in point.iter_mut().zip(control.iter()) {
            *slot += weight * coordinate;
        }
    }
    Ok(point)
}

/// A3/A4 curve derivative evaluation for a const-generic degree
/// (`docs/algorithms/a3-dersbasisfuns.md`, `docs/algorithms/a4-evaluate.md`).
fn eval_curve_derivs_const<const P: usize>(
    knots: &[f64],
    n: usize,
    ctrl: &[[f64; 3]],
    u: f64,
    order: usize,
) -> Result<CurveDerivs, SplineError> {
    let span = find_span_const::<P>(knots, n, u);
    let basis = basis_derivatives_const::<P>(span, u, knots, order);
    let Some(start) = span.checked_sub(P) else {
        return Err(SplineError::InvalidSpan { span });
    };
    let Some(window) = ctrl.get(start..=span) else {
        return Err(SplineError::InvalidSpan { span });
    };
    let mut out = CurveDerivs {
        ders: [[0.0; 3]; MAX_DERIV_ROWS],
    };
    let max_row = order.min(P);
    for row in 0..=max_row {
        let Some(weights_row) = basis.get(row) else {
            return Err(SplineError::InvalidSpan { span });
        };
        let Some(weights) = weights_row.get(..=P) else {
            return Err(SplineError::InvalidSpan { span });
        };
        let Some(out_row) = out.ders.get_mut(row) else {
            return Err(SplineError::InvalidSpan { span });
        };
        for (&weight, &control) in weights.iter().zip(window.iter()) {
            for (slot, &coordinate) in out_row.iter_mut().zip(control.iter()) {
                *slot += weight * coordinate;
            }
        }
    }
    Ok(out)
}

/// A4 surface point evaluation for const-generic degrees, slicing each active
/// control row once (`docs/algorithms/a4-evaluate.md`, Algorithm A3.5).
fn eval_surface_const<const PU: usize, const PV: usize>(
    knots_u: &[f64],
    n_u: usize,
    knots_v: &[f64],
    n_v: usize,
    grid: &ControlGrid,
    u: f64,
    v: f64,
) -> Result<[f64; 3], SplineError> {
    let span_u = find_span_const::<PU>(knots_u, n_u, u);
    let span_v = find_span_const::<PV>(knots_v, n_v, v);
    let basis_u = basis_funs_const::<PU>(span_u, u, knots_u);
    let basis_v = basis_funs_const::<PV>(span_v, v, knots_v);
    let Some(start_u) = span_u.checked_sub(PU) else {
        return Err(SplineError::InvalidSpan { span: span_u });
    };
    let Some(start_v) = span_v.checked_sub(PV) else {
        return Err(SplineError::InvalidSpan { span: span_v });
    };
    let Some(weights_u) = basis_u.get(..=PU) else {
        return Err(SplineError::InvalidSpan { span: span_u });
    };
    let Some(weights_v) = basis_v.get(..=PV) else {
        return Err(SplineError::InvalidSpan { span: span_v });
    };
    let cols = grid.cols();
    let points = grid.points();
    let mut point = [0.0; 3];
    for (row_offset, &weight_u) in weights_u.iter().enumerate() {
        let Some(row_index) = start_u.checked_add(row_offset) else {
            return Err(SplineError::InvalidSpan { span: span_u });
        };
        let Some(row_start) = row_index
            .checked_mul(cols)
            .and_then(|base| base.checked_add(start_v))
        else {
            return Err(SplineError::InvalidSpan { span: span_v });
        };
        let Some(row_end) = row_start.checked_add(weights_v.len()) else {
            return Err(SplineError::InvalidSpan { span: span_v });
        };
        let Some(row) = points.get(row_start..row_end) else {
            return Err(SplineError::InvalidSpan { span: span_u });
        };
        for (&weight_v, &control) in weights_v.iter().zip(row.iter()) {
            let weight = weight_u * weight_v;
            for (slot, &coordinate) in point.iter_mut().zip(control.iter()) {
                *slot += weight * coordinate;
            }
        }
    }
    Ok(point)
}

/// A3/A4 surface position and first derivatives for const-generic degrees
/// (`docs/algorithms/a3-dersbasisfuns.md`, `docs/algorithms/a4-evaluate.md`).
fn eval_surface_first_derivs_const<const PU: usize, const PV: usize>(
    knots_u: &[f64],
    n_u: usize,
    knots_v: &[f64],
    n_v: usize,
    grid: &ControlGrid,
    u: f64,
    v: f64,
) -> Result<SurfaceFirstDerivs, SplineError> {
    let span_u = find_span_const::<PU>(knots_u, n_u, u);
    let span_v = find_span_const::<PV>(knots_v, n_v, v);
    let ders_u = basis_derivatives_const::<PU>(span_u, u, knots_u, 1);
    let ders_v = basis_derivatives_const::<PV>(span_v, v, knots_v, 1);
    let Some(start_u) = span_u.checked_sub(PU) else {
        return Err(SplineError::InvalidSpan { span: span_u });
    };
    let Some(start_v) = span_v.checked_sub(PV) else {
        return Err(SplineError::InvalidSpan { span: span_v });
    };
    let Some(horizontal_row) = ders_u.first().and_then(|row| row.get(..=PU)) else {
        return Err(SplineError::InvalidSpan { span: span_u });
    };
    let Some(horizontal_slope) = ders_u.get(1).and_then(|row| row.get(..=PU)) else {
        return Err(SplineError::InvalidSpan { span: span_u });
    };
    let Some(vertical_row) = ders_v.first().and_then(|row| row.get(..=PV)) else {
        return Err(SplineError::InvalidSpan { span: span_v });
    };
    let Some(vertical_slope) = ders_v.get(1).and_then(|row| row.get(..=PV)) else {
        return Err(SplineError::InvalidSpan { span: span_v });
    };
    let cols = grid.cols();
    let points = grid.points();
    let mut out = SurfaceFirstDerivs {
        point: [0.0; 3],
        du: [0.0; 3],
        dv: [0.0; 3],
    };
    for (row_offset, (&u0, &u1)) in horizontal_row
        .iter()
        .zip(horizontal_slope.iter())
        .enumerate()
    {
        let Some(row_index) = start_u.checked_add(row_offset) else {
            return Err(SplineError::InvalidSpan { span: span_u });
        };
        let Some(row_start) = row_index
            .checked_mul(cols)
            .and_then(|base| base.checked_add(start_v))
        else {
            return Err(SplineError::InvalidSpan { span: span_v });
        };
        let Some(row_end) = row_start.checked_add(vertical_row.len()) else {
            return Err(SplineError::InvalidSpan { span: span_v });
        };
        let Some(row) = points.get(row_start..row_end) else {
            return Err(SplineError::InvalidSpan { span: span_u });
        };
        for ((&v0, &v1), &control) in vertical_row
            .iter()
            .zip(vertical_slope.iter())
            .zip(row.iter())
        {
            let point_weight = u0 * v0;
            let du_weight = u1 * v0;
            let dv_term = u0 * v1;
            for (slot, &coordinate) in out.point.iter_mut().zip(control.iter()) {
                *slot += point_weight * coordinate;
            }
            for (slot, &coordinate) in out.du.iter_mut().zip(control.iter()) {
                *slot += du_weight * coordinate;
            }
            for (slot, &coordinate) in out.dv.iter_mut().zip(control.iter()) {
                *slot += dv_term * coordinate;
            }
        }
    }
    Ok(out)
}
