// SPDX-License-Identifier: Apache-2.0

//! Periodic cut-plane layout graph for one level-set cell (decision D-017).
//!
//! The builder cuts a periodic cell with the two coordinate planes `min` and
//! `min + (max - min)/2` per axis, finds vertices where the section curves on
//! those planes meet along their pairwise intersection lines, traces each
//! section-curve germ to the next vertex image with the P1-07 predictor-
//! corrector, builds the tangent-plane rotation system around `+grad f`, and
//! extracts faces as cycles of `sigma o alpha`. Every face is unwrapped by
//! lattice shifts and classified into one of the eight sub-boxes.
//!
//! Field coordinates and tolerances follow D-012/D-015/D-016: presets are in
//! phase coordinates, so callers using a physical cell map with
//! `X = 2*pi*x/L` and scale tolerances. The rotation system orders outgoing
//! darts counter-clockwise around `+grad f`; consequently face cycles run
//! clockwise viewed from `+grad f` (orientation `-1`), matching the P1-00
//! prototype and D-004.

use std::fmt;

use tpms_field::{Axis, ScalarEvaluator};

use crate::project::SurfaceSpec;
use crate::trace::{
    DEFAULT_TRACE_CLOSE_TOLERANCE, DEFAULT_TRACE_INITIAL_STEP, DEFAULT_TRACE_MAX_CORRECTIONS,
    DEFAULT_TRACE_MAX_STEP, DEFAULT_TRACE_MAX_STEPS, DEFAULT_TRACE_MAX_TURN,
    DEFAULT_TRACE_MIN_STEP, Plane, PlaneSample, Polyline, StepOutcome, TraceError, TraceOpts,
    build_polyline, plane_point, plane_tangent, sample_plane, take_step, validate_opts,
};

/// Default number of intervals scanned along each cut-plane intersection line.
pub const DEFAULT_LAYOUT_LINE_SCAN: usize = 64;

/// Default vertex-arrival, join and containment distance in field coordinates.
pub const DEFAULT_LAYOUT_VERTEX_TOLERANCE: f64 = 1e-6;

/// Upper bound on `LayoutOpts::line_scan`, keeping scans and deduplication bounded.
const MAX_LAYOUT_LINE_SCAN: usize = 1024;

/// Maximum bisection halvings on a sign-changing line interval.
const BISECTION_STEPS: usize = 80;

/// Parameter guard for the vertex-arrival projection along a trace chord.
const ARRIVAL_PARAMETER_GUARD: f64 = 1e-9;

/// Factor limiting a predictor step by the distance to the nearest vertex image.
const VERTEX_STEP_FACTOR: f64 = 0.35;

/// Fraction of `min_step` used as the vertex-approach step floor before clamping.
const VERTEX_STEP_FLOOR_FACTOR: f64 = 1e-3;

/// A periodic axis-aligned cell `[min, max)` with period `max - min` per axis.
///
/// Both corners are in field coordinates. For the preset fields (D-012) phase
/// coordinates make the natural gyroid cell `min = [0, 0, 0]`,
/// `max = [2*pi, 2*pi, 2*pi]`. Bounds must be finite, strictly increasing and
/// leave a representable midpoint strictly between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// Lower corner in field coordinates (inclusive).
    pub min: [f64; 3],
    /// Upper corner in field coordinates (exclusive, periodic image of `min`).
    pub max: [f64; 3],
}

/// Tuning parameters for [`build_layout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOpts {
    /// Number of scan intervals along each periodic cut-plane intersection
    /// line. Must lie in `1..=1024`.
    pub line_scan: usize,
    /// Maximum planar chord distance for vertex arrival, dart joins and face
    /// containment. Must be finite and positive.
    pub vertex_tolerance: f64,
    /// Initial predictor step in field coordinates. Must lie in
    /// `[min_step, max_step]`.
    pub initial_step: f64,
    /// Smallest predictor step used while adapting or retrying.
    pub min_step: f64,
    /// Largest predictor step used while adapting or retrying.
    pub max_step: f64,
    /// Maximum predictor steps per edge before [`TraceError::MaxStepsExceeded`].
    pub max_steps: usize,
    /// Maximum Newton corrections per predictor step.
    pub max_corrections: usize,
    /// Minimum in-plane gradient norm accepted during tracing.
    pub min_gradient: f64,
    /// Target tangent turn in radians for curvature-adapted step lengths.
    pub max_turn: f64,
}

impl Default for LayoutOpts {
    fn default() -> Self {
        Self {
            line_scan: DEFAULT_LAYOUT_LINE_SCAN,
            vertex_tolerance: DEFAULT_LAYOUT_VERTEX_TOLERANCE,
            initial_step: DEFAULT_TRACE_INITIAL_STEP,
            min_step: DEFAULT_TRACE_MIN_STEP,
            max_step: DEFAULT_TRACE_MAX_STEP,
            max_steps: DEFAULT_TRACE_MAX_STEPS,
            max_corrections: DEFAULT_TRACE_MAX_CORRECTIONS,
            min_gradient: crate::project::DEFAULT_MIN_GRADIENT,
            max_turn: DEFAULT_TRACE_MAX_TURN,
        }
    }
}

impl LayoutOpts {
    /// Builds the trace options carrying the shared stepping parameters.
    fn trace_opts(&self) -> TraceOpts {
        TraceOpts {
            seed_grid: crate::trace::DEFAULT_TRACE_SEED_GRID,
            initial_step: self.initial_step,
            min_step: self.min_step,
            max_step: self.max_step,
            max_steps: self.max_steps,
            max_corrections: self.max_corrections,
            min_gradient: self.min_gradient,
            close_tolerance: DEFAULT_TRACE_CLOSE_TOLERANCE,
            max_turn: self.max_turn,
        }
    }
}

/// A graph vertex where cut-plane section curves meet, in field coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutVertex {
    /// Snapped vertex position; coordinates on cut planes equal the exact plane
    /// offset.
    pub point: [f64; 3],
}

/// A traced section-curve arc between two vertex images.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutEdge {
    /// Index of the start vertex in [`Layout::vertices`].
    pub start: usize,
    /// Index of the end vertex in [`Layout::vertices`].
    pub end: usize,
    /// Cut plane containing the whole edge.
    pub plane: Plane,
    /// Unwrapped polyline from `start` to an image of `end`; every point keeps
    /// the plane's fixed coordinate exactly and `closed` is always `false`.
    pub curve: Polyline,
    /// Unit tangent leaving `start` along the edge toward `end`.
    pub start_tangent: [f64; 3],
    /// Unit tangent leaving `end` along the edge back toward `start`.
    pub end_tangent: [f64; 3],
}

/// One directed use of an edge in a face boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dart {
    /// Index into [`Layout::edges`].
    pub edge: usize,
    /// `true` traverses the stored curve from `start` to `end`; `false`
    /// traverses it from `end` to `start`.
    pub forward: bool,
}

/// A face cycle of the rotation system, with its sub-box classification.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutFace {
    /// Outgoing darts in boundary order. Cycles of `sigma o alpha` run
    /// clockwise viewed from `+grad f`.
    pub darts: Vec<Dart>,
    /// Sub-box bit per axis (`0` for the lower half, `1` for the upper half).
    pub sub_box: [usize; 3],
}

/// A planar graph on the level set produced by [`build_layout`].
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Periodic cell used for the cut planes.
    pub cell: Cell,
    /// Deduplicated, deterministically sorted vertices.
    pub vertices: Vec<LayoutVertex>,
    /// Traced section-curve arcs, one per pair of opposite vertex germs.
    pub edges: Vec<LayoutEdge>,
    /// Rotation-system face cycles with sub-box classification.
    pub faces: Vec<LayoutFace>,
}

/// Explicit failure modes of [`build_layout`].
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutError {
    /// A wrapped tracer or field failure.
    Trace(TraceError),
    /// The cell bounds are non-finite, unordered or collapse the midpoint.
    InvalidCell,
    /// A layout option is out of range or inconsistent with another option.
    InvalidOptions,
    /// A root or vertex germ is non-finite, degenerate or cannot be projected.
    DegenerateVertex {
        /// Point at which the degeneracy was detected.
        point: [f64; 3],
    },
    /// A traced arc arrived at an already visited vertex germ.
    ArcConflict {
        /// Cut plane on which the conflict occurred.
        plane: Plane,
        /// Vertex index whose germ was already used.
        vertex: usize,
    },
    /// Face darts failed to join or close modulo the cell lattice.
    FaceAssembly {
        /// Index of the failing face cycle.
        face: usize,
    },
    /// A face centroid is too close to a cut plane to classify its sub-box.
    SubBoxAmbiguous {
        /// Index of the face cycle.
        face: usize,
        /// Unwrapped boundary centroid.
        centroid: [f64; 3],
    },
    /// An unwrapped face boundary is not contained in its classified sub-box.
    FaceNotContained {
        /// Index of the face cycle.
        face: usize,
        /// Classified sub-box bits per axis.
        sub_box: [usize; 3],
    },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trace(error) => write!(f, "layout tracing failed: {error}"),
            Self::InvalidCell => write!(
                f,
                "layout cell must have finite, strictly increasing bounds with a representable midpoint"
            ),
            Self::InvalidOptions => write!(f, "layout options are invalid or inconsistent"),
            Self::DegenerateVertex { point } => {
                write!(f, "degenerate layout vertex near {point:?}")
            }
            Self::ArcConflict { plane, vertex } => {
                let axis = match plane.axis {
                    Axis::X => "x",
                    Axis::Y => "y",
                    Axis::Z => "z",
                };
                write!(
                    f,
                    "layout arc on plane {axis} = {} conflicts at vertex {vertex}",
                    plane.offset
                )
            }
            Self::FaceAssembly { face } => {
                write!(
                    f,
                    "layout face {face} does not assemble modulo the cell lattice"
                )
            }
            Self::SubBoxAmbiguous { face, centroid } => write!(
                f,
                "layout face {face} centroid {centroid:?} lies too close to a cut plane"
            ),
            Self::FaceNotContained { face, sub_box } => write!(
                f,
                "layout face {face} is not contained in sub-box {sub_box:?}"
            ),
        }
    }
}

impl std::error::Error for LayoutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Trace(error) => Some(error),
            _ => None,
        }
    }
}

/// Builds the cut-plane planar graph and sub-box face classification.
///
/// The cell is cut by the two coordinate planes at each axis minimum and
/// midpoint. Vertices are found by scanning each of the twelve pairwise plane
/// intersection lines periodically, bisecting sign changes and refining them
/// with one-dimensional Newton steps. Each unvisited vertex germ on a cut plane
/// is traced with the P1-07 predictor-corrector until the chord passes within
/// `opts.vertex_tolerance` of the next vertex image; cumulative arc length is
/// stored on the edge curve. Outgoing darts at each vertex are ordered
/// counter-clockwise around `+grad f` in a tangent basis and faces are the
/// cycles of `sigma o alpha`. Each face is unwrapped by lattice shifts, its
/// boundary centroid selects one of the eight sub-boxes, and the unwrapped
/// boundary must lie inside that sub-box.
///
/// Configuration is validated before any field evaluation. All coordinates
/// and tolerances are in field coordinates (phase coordinates for presets, per
/// D-012).
pub fn build_layout(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    opts: &LayoutOpts,
) -> Result<Layout, LayoutError> {
    validate_inputs(spec, cell, opts)?;
    let trace_opts = opts.trace_opts();
    let mut evaluator = ScalarEvaluator::new();
    let vertices = find_vertices(spec, cell, opts, &mut evaluator)?;
    let edges = build_edges(spec, cell, opts, &trace_opts, &vertices, &mut evaluator)?;
    let faces = build_faces(
        spec,
        cell,
        opts,
        &trace_opts,
        &vertices,
        &edges,
        &mut evaluator,
    )?;
    Ok(Layout {
        cell,
        vertices,
        edges,
        faces,
    })
}

/// Validates the surface, cell and options before any field evaluation.
fn validate_inputs(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    opts: &LayoutOpts,
) -> Result<(), LayoutError> {
    if !spec.level.is_finite() {
        return Err(LayoutError::Trace(TraceError::InvalidLevel));
    }
    if !spec.tol.is_finite() || spec.tol <= 0.0 {
        return Err(LayoutError::Trace(TraceError::InvalidTolerance));
    }
    validate_cell(cell)?;
    validate_layout_opts(opts)
}

/// Returns whether the cell has finite, strictly increasing bounds and a
/// strictly interior midpoint per axis.
pub(crate) fn validate_cell(cell: Cell) -> Result<(), LayoutError> {
    for axis in axes() {
        let min = coordinate(&cell.min, axis);
        let max = coordinate(&cell.max, axis);
        let period = max - min;
        let mid = min + 0.5 * period;
        let valid = min.is_finite()
            && max.is_finite()
            && period.is_finite()
            && period > 0.0
            && min < mid
            && mid < max;
        if !valid {
            return Err(LayoutError::InvalidCell);
        }
    }
    Ok(())
}

/// Validates layout-specific options and the shared trace options.
fn validate_layout_opts(opts: &LayoutOpts) -> Result<(), LayoutError> {
    let trace = opts.trace_opts();
    validate_opts(&trace).map_err(|_| LayoutError::InvalidOptions)?;
    if opts.line_scan == 0
        || opts.line_scan > MAX_LAYOUT_LINE_SCAN
        || !opts.vertex_tolerance.is_finite()
        || opts.vertex_tolerance <= 0.0
    {
        return Err(LayoutError::InvalidOptions);
    }
    Ok(())
}

/// Returns the three coordinate axes in deterministic order.
fn axes() -> [Axis; 3] {
    [Axis::X, Axis::Y, Axis::Z]
}

/// Reads one coordinate by axis.
fn coordinate(point: &[f64; 3], axis: Axis) -> f64 {
    match axis {
        Axis::X => point[0],
        Axis::Y => point[1],
        Axis::Z => point[2],
    }
}

/// Writes one coordinate by axis.
fn set_coordinate(point: &mut [f64; 3], axis: Axis, value: f64) {
    match axis {
        Axis::X => point[0] = value,
        Axis::Y => point[1] = value,
        Axis::Z => point[2] = value,
    }
}

/// Adds to one coordinate by axis.
fn add_coordinate(point: &mut [f64; 3], axis: Axis, delta: f64) {
    match axis {
        Axis::X => point[0] += delta,
        Axis::Y => point[1] += delta,
        Axis::Z => point[2] += delta,
    }
}

/// Cell period `max - min` along one axis.
fn cell_period(cell: &Cell, axis: Axis) -> f64 {
    coordinate(&cell.max, axis) - coordinate(&cell.min, axis)
}

/// First (`which == 0`) or second (`which == 1`) cut-plane offset on one axis.
fn cut_offset(cell: &Cell, axis: Axis, which: usize) -> f64 {
    let min = coordinate(&cell.min, axis);
    if which == 0 {
        min
    } else {
        min + 0.5 * cell_period(cell, axis)
    }
}

/// The two plane axes `(u, v)` for an axis-aligned plane.
fn plane_axes(axis: Axis) -> (Axis, Axis) {
    match axis {
        Axis::X => (Axis::Y, Axis::Z),
        Axis::Y => (Axis::X, Axis::Z),
        Axis::Z => (Axis::X, Axis::Y),
    }
}

/// The two axes other than `axis`, in coordinate order.
fn other_axes(axis: Axis) -> (Axis, Axis) {
    plane_axes(axis)
}

/// Maps a 3D point to a plane's `(u, v)` coordinates.
fn plane_uv(plane: Plane, point: &[f64; 3]) -> [f64; 2] {
    let (u_axis, v_axis) = plane_axes(plane.axis);
    [coordinate(point, u_axis), coordinate(point, v_axis)]
}

/// Maps a 2D plane vector to 3D.
fn plane_vector(plane: Plane, vector: [f64; 2]) -> [f64; 3] {
    match plane.axis {
        Axis::X => [0.0, vector[0], vector[1]],
        Axis::Y => [vector[0], 0.0, vector[1]],
        Axis::Z => [vector[0], vector[1], 0.0],
    }
}

/// Periodic lengths in a plane's `(u, v)` coordinates.
fn plane_periods(cell: &Cell, plane: Plane) -> [f64; 2] {
    let (u_axis, v_axis) = plane_axes(plane.axis);
    [cell_period(cell, u_axis), cell_period(cell, v_axis)]
}

/// Wraps a scalar difference into `[-period/2, period/2)`.
fn wrap_delta(mut delta: f64, period: f64) -> f64 {
    delta = delta.rem_euclid(period);
    if delta > 0.5 * period {
        delta -= period;
    }
    delta
}

/// Nearest periodic image of `target` relative to `reference`.
fn nearest_image_2d(target: [f64; 2], reference: [f64; 2], period: [f64; 2]) -> [f64; 2] {
    [
        reference[0] + wrap_delta(target[0] - reference[0], period[0]),
        reference[1] + wrap_delta(target[1] - reference[1], period[1]),
    ]
}

/// Euclidean plane distance.
fn distance_plane(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Euclidean 3D distance using `hypot`.
pub(crate) fn distance_3d(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

/// Periodic 3D distance on the cell torus.
fn periodic_distance(a: [f64; 3], b: [f64; 3], periods: &[f64; 3]) -> f64 {
    let mut dx = 0.0;
    let mut dy = 0.0;
    let mut dz = 0.0;
    for axis in axes() {
        let period = coordinate(periods, axis);
        let delta = wrap_delta(coordinate(&b, axis) - coordinate(&a, axis), period);
        match axis {
            Axis::X => dx = delta,
            Axis::Y => dy = delta,
            Axis::Z => dz = delta,
        }
    }
    dx.hypot(dy).hypot(dz)
}

/// Converts a scan index fraction without lossy casts.
fn scan_fraction(index: usize, count: usize) -> Result<f64, LayoutError> {
    let index_u32 = u32::try_from(index).map_err(|_| LayoutError::InvalidOptions)?;
    let count_u32 = u32::try_from(count).map_err(|_| LayoutError::InvalidOptions)?;
    if count_u32 == 0 {
        return Err(LayoutError::InvalidOptions);
    }
    Ok(f64::from(index_u32) / f64::from(count_u32))
}

/// Wraps a coordinate into the half-open cell interval `[min, max)`.
fn wrap_coordinate(value: f64, min: f64, max: f64, period: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let shifted = (value - min).rem_euclid(period);
    let candidate = if shifted >= period {
        min
    } else {
        min + shifted
    };
    if candidate >= max { min } else { candidate }
}

/// Returns whether two finite residuals strictly straddle zero.
fn sign_change(g0: f64, g1: f64) -> bool {
    (g0 < 0.0 && g1 > 0.0) || (g0 > 0.0 && g1 < 0.0)
}

/// Builds a 3D point on a line with fixed off-axis coordinates.
fn line_point(fixed: &[f64; 3], axis: Axis, value: f64) -> [f64; 3] {
    let mut point = *fixed;
    set_coordinate(&mut point, axis, value);
    point
}

/// Evaluates `f(point) - level` on a line point with finiteness checks.
fn eval_line_residual(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    fixed: &[f64; 3],
    axis: Axis,
    value: f64,
) -> Result<f64, LayoutError> {
    let point = line_point(fixed, axis, value);
    let field_value = spec
        .field
        .eval_with(evaluator, point)
        .map_err(|error| LayoutError::Trace(TraceError::Eval(error)))?;
    if !field_value.is_finite() {
        return Err(LayoutError::Trace(TraceError::NonFiniteField {
            point,
            value: field_value,
        }));
    }
    let residual = field_value - spec.level;
    if !residual.is_finite() {
        return Err(LayoutError::Trace(TraceError::NonFiniteResidual {
            point,
            residual,
        }));
    }
    Ok(residual)
}

/// Evaluates the exact 3D gradient on a line point with finiteness checks.
fn eval_line_gradient(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    fixed: &[f64; 3],
    axis: Axis,
    value: f64,
) -> Result<[f64; 3], LayoutError> {
    let point = line_point(fixed, axis, value);
    let gradient = spec
        .field
        .grad_with(evaluator, point)
        .map_err(|error| LayoutError::Trace(TraceError::Eval(error)))?;
    if !gradient.iter().all(|component| component.is_finite()) {
        return Err(LayoutError::Trace(TraceError::NonFiniteGradient {
            point,
            gradient,
        }));
    }
    Ok(gradient)
}

/// Bisects one strictly sign-changing periodic line interval.
fn bisect_line(
    spec: &SurfaceSpec<'_>,
    evaluator: &mut ScalarEvaluator,
    fixed: &[f64; 3],
    axis: Axis,
    mut left: f64,
    mut right: f64,
    mut left_value: f64,
) -> Result<f64, LayoutError> {
    for _ in 0..BISECTION_STEPS {
        if (right - left).abs() <= spec.tol {
            break;
        }
        let mid = f64::midpoint(left, right);
        let mid_value = eval_line_residual(spec, evaluator, fixed, axis, mid)?;
        if mid_value == 0.0 {
            return Ok(mid);
        }
        if (left_value < 0.0) == (mid_value < 0.0) {
            left = mid;
            left_value = mid_value;
        } else {
            right = mid;
        }
    }
    Ok(f64::midpoint(left, right))
}

/// Refines a line root with bounded one-dimensional Newton steps.
fn refine_line_root(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    evaluator: &mut ScalarEvaluator,
    fixed: &[f64; 3],
    axis: Axis,
    root: f64,
    opts: &LayoutOpts,
) -> Result<f64, LayoutError> {
    let min = coordinate(&cell.min, axis);
    let max = coordinate(&cell.max, axis);
    let period = cell_period(&cell, axis);
    let mut value = root;
    for _ in 0..opts.max_corrections {
        let residual = eval_line_residual(spec, evaluator, fixed, axis, value)?;
        if residual == 0.0 {
            break;
        }
        let gradient = eval_line_gradient(spec, evaluator, fixed, axis, value)?;
        let derivative = coordinate(&gradient, axis);
        if !derivative.is_finite() || derivative == 0.0 {
            break;
        }
        let estimate = residual.abs() / derivative.abs();
        if !estimate.is_finite() || estimate < spec.tol {
            break;
        }
        let delta = residual / derivative;
        if !delta.is_finite() || delta.abs() > period {
            break;
        }
        let next = value - delta;
        if !next.is_finite() {
            return Err(LayoutError::DegenerateVertex {
                point: line_point(fixed, axis, next),
            });
        }
        value = next;
    }
    Ok(wrap_coordinate(value, min, max, period))
}

/// Finds all roots along one periodic cut-plane intersection line.
fn roots_on_line(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    fixed: &[f64; 3],
    axis: Axis,
    opts: &LayoutOpts,
    evaluator: &mut ScalarEvaluator,
) -> Result<Vec<f64>, LayoutError> {
    let count = opts.line_scan;
    let min = coordinate(&cell.min, axis);
    let max = coordinate(&cell.max, axis);
    let period = cell_period(&cell, axis);
    let mut coordinates = Vec::with_capacity(count);
    let mut samples = Vec::with_capacity(count);
    for index in 0..count {
        let fraction = scan_fraction(index, count)?;
        let value = min + period * fraction;
        let residual = eval_line_residual(spec, evaluator, fixed, axis, value)?;
        coordinates.push(value);
        samples.push(residual);
    }

    let mut roots = Vec::new();
    for (index, residual) in samples.iter().enumerate() {
        if *residual == 0.0 {
            let Some(value) = coordinates.get(index).copied() else {
                return Err(LayoutError::InvalidOptions);
            };
            roots.push(wrap_coordinate(value, min, max, period));
        }
    }
    for index in 0..count {
        let next_index = (index + 1) % count;
        let (Some(&g0), Some(&g1)) = (samples.get(index), samples.get(next_index)) else {
            return Err(LayoutError::InvalidOptions);
        };
        if sign_change(g0, g1) {
            let Some(&left) = coordinates.get(index) else {
                return Err(LayoutError::InvalidOptions);
            };
            let right = if next_index == 0 {
                min + period
            } else {
                let Some(&right) = coordinates.get(next_index) else {
                    return Err(LayoutError::InvalidOptions);
                };
                right
            };
            let raw = bisect_line(spec, evaluator, fixed, axis, left, right, g0)?;
            let refined = refine_line_root(spec, cell, evaluator, fixed, axis, raw, opts)?;
            roots.push(refined);
        }
    }
    Ok(roots)
}

/// Finds, deduplicates and sorts the vertices on all cut-plane intersection lines.
fn find_vertices(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    opts: &LayoutOpts,
    evaluator: &mut ScalarEvaluator,
) -> Result<Vec<LayoutVertex>, LayoutError> {
    let mut raw = Vec::new();
    for line_axis in axes() {
        let (fixed_b, fixed_c) = other_axes(line_axis);
        for cut_b in 0..2 {
            for cut_c in 0..2 {
                let mut fixed = [0.0; 3];
                set_coordinate(&mut fixed, fixed_b, cut_offset(&cell, fixed_b, cut_b));
                set_coordinate(&mut fixed, fixed_c, cut_offset(&cell, fixed_c, cut_c));
                for root in roots_on_line(spec, cell, &fixed, line_axis, opts, evaluator)? {
                    raw.push(line_point(&fixed, line_axis, root));
                }
            }
        }
    }

    let periods = [
        cell_period(&cell, Axis::X),
        cell_period(&cell, Axis::Y),
        cell_period(&cell, Axis::Z),
    ];
    let dedup_tolerance = (spec.tol * 4.0).max(1e-12);
    let mut deduped: Vec<[f64; 3]> = Vec::new();
    for point in raw {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(LayoutError::DegenerateVertex { point });
        }
        let duplicate = deduped
            .iter()
            .any(|existing| periodic_distance(*existing, point, &periods) <= dedup_tolerance);
        if !duplicate {
            deduped.push(point);
        }
    }

    let snap_tolerance = dedup_tolerance;
    for point in &mut deduped {
        for axis in axes() {
            let candidates = [cut_offset(&cell, axis, 0), cut_offset(&cell, axis, 1)];
            for cut in candidates {
                let period = cell_period(&cell, axis);
                let delta = wrap_delta(coordinate(point, axis) - cut, period);
                if delta.abs() <= snap_tolerance {
                    set_coordinate(point, axis, cut);
                    break;
                }
            }
        }
    }

    deduped.sort_by(|left, right| {
        left[0]
            .total_cmp(&right[0])
            .then_with(|| left[1].total_cmp(&right[1]))
            .then_with(|| left[2].total_cmp(&right[2]))
    });
    let mut unique: Vec<[f64; 3]> = Vec::new();
    for point in deduped {
        let duplicate = unique
            .iter()
            .any(|existing| periodic_distance(*existing, point, &periods) <= dedup_tolerance);
        if !duplicate {
            unique.push(point);
        }
    }
    Ok(unique
        .into_iter()
        .map(|point| LayoutVertex { point })
        .collect())
}

/// Vertex information inside one cut plane.
struct PlaneVertex {
    /// Global vertex index.
    vertex: usize,
    /// Canonical plane coordinates.
    uv: [f64; 2],
}

/// Geometry of one cut plane used during arc tracing.
struct PlaneTrace<'a> {
    plane: Plane,
    vertices: &'a [PlaneVertex],
    period: [f64; 2],
}

/// A successfully traced arc plus its end-germ information.
struct TracedArc {
    start: usize,
    end: usize,
    end_local: usize,
    end_sign: i8,
    curve: Polyline,
    start_tangent: [f64; 3],
    end_tangent: [f64; 3],
}

/// Index of a sign (`+1` or `-1`) in a per-germ visited pair.
fn sign_slot(sign: i8) -> usize {
    usize::from(sign > 0)
}

/// Signed unit vector factor for a germ sign.
fn sign_factor(sign: i8) -> f64 {
    if sign > 0 { 1.0 } else { -1.0 }
}

/// Converts a plane tangent into a signed 3D germ tangent.
fn tangent_3d(plane: Plane, tangent: [f64; 2], sign: i8) -> [f64; 3] {
    let factor = sign_factor(sign);
    plane_vector(plane, [factor * tangent[0], factor * tangent[1]])
}

/// Returns the periodic distance from `point` to the nearest vertex image
/// other than an exactly coincident one.
fn nearest_vertex_distance(point: [f64; 2], trace: &PlaneTrace<'_>) -> f64 {
    let mut nearest = f64::INFINITY;
    for vertex in trace.vertices {
        let image = nearest_image_2d(vertex.uv, point, trace.period);
        let distance = distance_plane(image, point);
        if distance > 0.0 && distance < nearest {
            nearest = distance;
        }
    }
    nearest
}

/// Checks whether the chord `current -> next` passes within `tolerance` of a
/// vertex image ahead of `current`, accepting a vertex at the chord end.
fn find_arrival(
    current: [f64; 2],
    next: [f64; 2],
    trace: &PlaneTrace<'_>,
    tolerance: f64,
) -> Option<(usize, [f64; 2])> {
    let delta = [next[0] - current[0], next[1] - current[1]];
    let length_squared = delta[0] * delta[0] + delta[1] * delta[1];
    if !length_squared.is_finite() || length_squared <= 0.0 {
        return None;
    }
    let mut best: Option<(f64, usize, [f64; 2])> = None;
    for (local, vertex) in trace.vertices.iter().enumerate() {
        let base = nearest_image_2d(vertex.uv, current, trace.period);
        let along = ((base[0] - current[0]) * delta[0] + (base[1] - current[1]) * delta[1])
            / length_squared;
        if !along.is_finite() || along <= ARRIVAL_PARAMETER_GUARD {
            continue;
        }
        let parameter = along.min(1.0);
        let closest = [
            current[0] + parameter * delta[0],
            current[1] + parameter * delta[1],
        ];
        let distance = distance_plane(closest, base);
        if distance.is_finite() && distance <= tolerance {
            let replace = match &best {
                Some((best_distance, _, _)) => distance < *best_distance,
                None => true,
            };
            if replace {
                best = Some((distance, local, base));
            }
        }
    }
    best.map(|(_, local, base)| (local, base))
}

/// Samples and checks a traced start vertex germ before stepping.
fn validate_start_sample(
    spec: &SurfaceSpec<'_>,
    trace_opts: &TraceOpts,
    evaluator: &mut ScalarEvaluator,
    plane: Plane,
    uv: [f64; 2],
) -> Result<PlaneSample, LayoutError> {
    let sample =
        sample_plane(spec, trace_opts, evaluator, plane, uv).map_err(LayoutError::Trace)?;
    let estimated = sample.residual.abs() / sample.gradient_norm;
    if !estimated.is_finite() || estimated >= spec.tol {
        return Err(LayoutError::Trace(TraceError::CorrectionFailed {
            point: sample.point,
            iterations: trace_opts.max_corrections,
            estimated_distance: estimated,
        }));
    }
    Ok(sample)
}

/// Limits a predictor step by the distance to the nearest vertex image.
fn vertex_limited_step(
    trace: &PlaneTrace<'_>,
    trace_opts: &TraceOpts,
    current: [f64; 2],
    step: f64,
) -> f64 {
    let nearest = nearest_vertex_distance(current, trace);
    if nearest.is_finite() && nearest > 0.0 {
        step.min(VERTEX_STEP_FACTOR * nearest + VERTEX_STEP_FLOOR_FACTOR * trace_opts.min_step)
    } else {
        step
    }
}

/// Chooses the next curvature-adapted predictor step length.
fn next_trace_step(trace_opts: &TraceOpts, outcome: &StepOutcome) -> f64 {
    let curvature = if outcome.chord > 0.0 {
        outcome.turn / outcome.chord
    } else {
        0.0
    };
    let target = if curvature > 1e-12 {
        (trace_opts.max_turn / curvature).clamp(trace_opts.min_step, trace_opts.max_step)
    } else {
        trace_opts.max_step
    };
    (0.7 * outcome.used_step + 0.3 * target).clamp(trace_opts.min_step, trace_opts.max_step)
}

/// Traces one vertex germ on a cut plane until the next vertex image is hit.
fn trace_arc(
    spec: &SurfaceSpec<'_>,
    trace_opts: &TraceOpts,
    vertex_tolerance: f64,
    evaluator: &mut ScalarEvaluator,
    trace: &PlaneTrace<'_>,
    start_local: usize,
    start_sign: i8,
) -> Result<TracedArc, LayoutError> {
    let Some(start_vertex) = trace.vertices.get(start_local) else {
        return Err(LayoutError::DegenerateVertex {
            point: plane_point(trace.plane, [0.0, 0.0]),
        });
    };
    let start_uv = start_vertex.uv;
    let sample = validate_start_sample(spec, trace_opts, evaluator, trace.plane, start_uv)?;
    let base_tangent = plane_tangent(&sample);
    let factor = sign_factor(start_sign);
    let mut tangent = [factor * base_tangent[0], factor * base_tangent[1]];
    let start_tangent = tangent_3d(trace.plane, base_tangent, start_sign);
    let mut current = start_uv;
    let mut points = vec![start_uv];
    let mut step = trace_opts.initial_step;

    for _ in 0..trace_opts.max_steps {
        let requested = vertex_limited_step(trace, trace_opts, current, step);
        let outcome = take_step(
            spec,
            trace_opts,
            evaluator,
            trace.plane,
            current,
            tangent,
            requested,
        )
        .map_err(LayoutError::Trace)?;
        let next = outcome.point;
        if let Some((end_local, base_uv)) = find_arrival(current, next, trace, vertex_tolerance) {
            if points.last().copied() != Some(base_uv) {
                points.push(base_uv);
            }
            let Some(end_vertex) = trace.vertices.get(end_local) else {
                return Err(LayoutError::DegenerateVertex {
                    point: plane_point(trace.plane, base_uv),
                });
            };
            let end_sample = sample_plane(spec, trace_opts, evaluator, trace.plane, end_vertex.uv)
                .map_err(LayoutError::Trace)?;
            let canonical_tangent = plane_tangent(&end_sample);
            let alignment = outcome.tangent[0] * canonical_tangent[0]
                + outcome.tangent[1] * canonical_tangent[1];
            if !alignment.is_finite() || alignment.abs() < 0.1 {
                return Err(LayoutError::DegenerateVertex {
                    point: end_sample.point,
                });
            }
            let end_sign = if alignment > 0.0 { -1 } else { 1 };
            let end_tangent = tangent_3d(trace.plane, canonical_tangent, end_sign);
            let curve = build_polyline(trace.plane, &points, false);
            return Ok(TracedArc {
                start: start_vertex.vertex,
                end: end_vertex.vertex,
                end_local,
                end_sign,
                curve,
                start_tangent,
                end_tangent,
            });
        }
        points.push(next);
        current = next;
        tangent = outcome.tangent;
        step = next_trace_step(trace_opts, &outcome);
    }
    Err(LayoutError::Trace(TraceError::MaxStepsExceeded {
        point: plane_point(trace.plane, current),
        steps: trace_opts.max_steps,
    }))
}

/// Builds all cut-plane edges by tracing every unvisited vertex germ once.
fn build_edges(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    opts: &LayoutOpts,
    trace_opts: &TraceOpts,
    vertices: &[LayoutVertex],
    evaluator: &mut ScalarEvaluator,
) -> Result<Vec<LayoutEdge>, LayoutError> {
    let mut edges = Vec::new();
    for axis in axes() {
        for cut in 0..2 {
            let plane = Plane {
                axis,
                offset: cut_offset(&cell, axis, cut),
            };
            let mut plane_vertices = Vec::new();
            for (vertex_index, vertex) in vertices.iter().enumerate() {
                if coordinate(&vertex.point, axis).to_bits() == plane.offset.to_bits() {
                    plane_vertices.push(PlaneVertex {
                        vertex: vertex_index,
                        uv: plane_uv(plane, &vertex.point),
                    });
                }
            }
            if plane_vertices.is_empty() {
                continue;
            }
            let trace = PlaneTrace {
                plane,
                vertices: &plane_vertices,
                period: plane_periods(&cell, plane),
            };
            let mut visited = vec![[false; 2]; plane_vertices.len()];
            for local in 0..plane_vertices.len() {
                for sign in [1_i8, -1_i8] {
                    let slot = sign_slot(sign);
                    let already = visited
                        .get(local)
                        .and_then(|flags| flags.get(slot))
                        .copied()
                        .unwrap_or(true);
                    if already {
                        continue;
                    }
                    let arc = trace_arc(
                        spec,
                        trace_opts,
                        opts.vertex_tolerance,
                        evaluator,
                        &trace,
                        local,
                        sign,
                    )?;
                    let end_slot = sign_slot(arc.end_sign);
                    let end_already = visited
                        .get(arc.end_local)
                        .and_then(|flags| flags.get(end_slot))
                        .copied()
                        .unwrap_or(true);
                    if end_already || (arc.end_local == local && arc.end_sign == sign) {
                        return Err(LayoutError::ArcConflict {
                            plane,
                            vertex: arc.end,
                        });
                    }
                    if let Some(flags) = visited.get_mut(local)
                        && let Some(flag) = flags.get_mut(slot)
                    {
                        *flag = true;
                    }
                    if let Some(flags) = visited.get_mut(arc.end_local)
                        && let Some(flag) = flags.get_mut(end_slot)
                    {
                        *flag = true;
                    }
                    edges.push(LayoutEdge {
                        start: arc.start,
                        end: arc.end,
                        plane,
                        curve: arc.curve,
                        start_tangent: arc.start_tangent,
                        end_tangent: arc.end_tangent,
                    });
                }
            }
        }
    }
    Ok(edges)
}

/// Scalar dot product of two 3D vectors.
fn dot_3d(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Cross product of two 3D vectors.
fn cross_3d(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Overflow-safe Euclidean norm of a 3D vector.
fn norm_3d(vector: [f64; 3]) -> f64 {
    vector[0].hypot(vector[1]).hypot(vector[2])
}

/// Returns the outgoing tangent of one indexed dart (even = forward).
fn dart_tangent(edges: &[LayoutEdge], dart: usize) -> Result<[f64; 3], LayoutError> {
    let Some(edge) = edges.get(dart / 2) else {
        return Err(LayoutError::FaceAssembly { face: 0 });
    };
    if dart.is_multiple_of(2) {
        Ok(edge.start_tangent)
    } else {
        Ok(edge.end_tangent)
    }
}

/// Reconstructs a public dart from its indexed encoding.
fn dart_from_index(index: usize) -> Dart {
    Dart {
        edge: index / 2,
        forward: index.is_multiple_of(2),
    }
}

/// Collects the outgoing darts (even forward, odd reverse) at each vertex.
fn outgoing_darts(
    vertex_count: usize,
    edges: &[LayoutEdge],
) -> Result<Vec<Vec<usize>>, LayoutError> {
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); vertex_count];
    for (edge_index, edge) in edges.iter().enumerate() {
        let Some(forward) = edge_index.checked_mul(2) else {
            return Err(LayoutError::FaceAssembly { face: 0 });
        };
        let Some(reverse) = forward.checked_add(1) else {
            return Err(LayoutError::FaceAssembly { face: 0 });
        };
        let Some(start_darts) = outgoing.get_mut(edge.start) else {
            return Err(LayoutError::ArcConflict {
                plane: edge.plane,
                vertex: edge.start,
            });
        };
        start_darts.push(forward);
        let Some(end_darts) = outgoing.get_mut(edge.end) else {
            return Err(LayoutError::ArcConflict {
                plane: edge.plane,
                vertex: edge.end,
            });
        };
        end_darts.push(reverse);
    }
    Ok(outgoing)
}

/// Builds the right-handed tangent basis around `+grad f` at one vertex.
fn rotation_frame(
    point: [f64; 3],
    gradient: [f64; 3],
    trace_opts: &TraceOpts,
) -> Result<([f64; 3], [f64; 3]), LayoutError> {
    if !gradient.iter().all(|component| component.is_finite()) {
        return Err(LayoutError::Trace(TraceError::NonFiniteGradient {
            point,
            gradient,
        }));
    }
    let gradient_norm = norm_3d(gradient);
    if !gradient_norm.is_finite() {
        return Err(LayoutError::Trace(TraceError::NonFiniteGradient {
            point,
            gradient,
        }));
    }
    if gradient_norm < trace_opts.min_gradient {
        return Err(LayoutError::Trace(TraceError::GradientTooSmall {
            point,
            gradient_norm,
        }));
    }
    let normal = [
        gradient[0] / gradient_norm,
        gradient[1] / gradient_norm,
        gradient[2] / gradient_norm,
    ];
    let reference = if normal[0].abs() > 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let projection = dot_3d(reference, normal);
    let mut e1 = [
        reference[0] - projection * normal[0],
        reference[1] - projection * normal[1],
        reference[2] - projection * normal[2],
    ];
    let e1_norm = norm_3d(e1);
    if !e1_norm.is_finite() || e1_norm <= f64::EPSILON {
        return Err(LayoutError::DegenerateVertex { point });
    }
    e1 = [e1[0] / e1_norm, e1[1] / e1_norm, e1[2] / e1_norm];
    let e2 = cross_3d(normal, e1);
    Ok((e1, e2))
}

/// Builds the counter-clockwise rotation system `sigma` on outgoing darts.
fn build_rotation_system(
    spec: &SurfaceSpec<'_>,
    trace_opts: &TraceOpts,
    vertices: &[LayoutVertex],
    edges: &[LayoutEdge],
    evaluator: &mut ScalarEvaluator,
) -> Result<Vec<usize>, LayoutError> {
    let Some(total) = edges.len().checked_mul(2) else {
        return Err(LayoutError::FaceAssembly { face: 0 });
    };
    let outgoing = outgoing_darts(vertices.len(), edges)?;
    let mut sigma: Vec<Option<usize>> = vec![None; total];
    for (vertex_index, vertex) in vertices.iter().enumerate() {
        let Some(darts) = outgoing.get(vertex_index) else {
            continue;
        };
        if darts.is_empty() {
            continue;
        }
        let gradient = spec
            .field
            .grad_with(evaluator, vertex.point)
            .map_err(|error| LayoutError::Trace(TraceError::Eval(error)))?;
        let (e1, e2) = rotation_frame(vertex.point, gradient, trace_opts)?;

        let mut angled: Vec<(f64, usize)> = Vec::with_capacity(darts.len());
        for &dart in darts {
            let tangent = dart_tangent(edges, dart)?;
            if !tangent.iter().all(|component| component.is_finite()) {
                return Err(LayoutError::DegenerateVertex {
                    point: vertex.point,
                });
            }
            let angle = dot_3d(tangent, e2).atan2(dot_3d(tangent, e1));
            if !angle.is_finite() {
                return Err(LayoutError::DegenerateVertex {
                    point: vertex.point,
                });
            }
            angled.push((angle, dart));
        }
        angled.sort_by(|left, right| {
            left.0
                .total_cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
        });
        let count = angled.len();
        for (position, (_, dart)) in angled.iter().enumerate() {
            let Some(&(_, next)) = angled.get((position + 1) % count) else {
                return Err(LayoutError::FaceAssembly { face: 0 });
            };
            let Some(slot) = sigma.get_mut(*dart) else {
                return Err(LayoutError::FaceAssembly { face: 0 });
            };
            *slot = Some(next);
        }
    }

    let mut rotation = Vec::with_capacity(total);
    for entry in sigma {
        let Some(dart) = entry else {
            return Err(LayoutError::FaceAssembly { face: 0 });
        };
        rotation.push(dart);
    }
    Ok(rotation)
}

/// Weighted mean of all segment midpoints by chord length.
fn boundary_centroid(segments: &[Vec<[f64; 3]>]) -> Option<[f64; 3]> {
    let mut weighted = [0.0; 3];
    let mut total = 0.0;
    for segment in segments {
        for pair in segment.windows(2) {
            let [from, to] = pair else {
                continue;
            };
            let length = distance_3d(*from, *to);
            if !length.is_finite() {
                return None;
            }
            if length > 0.0 {
                total += length;
                weighted[0] += length * 0.5 * (from[0] + to[0]);
                weighted[1] += length * 0.5 * (from[1] + to[1]);
                weighted[2] += length * 0.5 * (from[2] + to[2]);
            }
        }
    }
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let centroid = [
        weighted[0] / total,
        weighted[1] / total,
        weighted[2] / total,
    ];
    if centroid.iter().all(|coordinate| coordinate.is_finite()) {
        Some(centroid)
    } else {
        None
    }
}

/// Joins one face's dart curves by lattice shifts and checks closure.
pub(crate) fn assemble_face_segments(
    cell: Cell,
    join_tolerance: f64,
    edges: &[LayoutEdge],
    darts: &[Dart],
    face: usize,
) -> Result<Vec<Vec<[f64; 3]>>, LayoutError> {
    let mut segments: Vec<Vec<[f64; 3]>> = Vec::with_capacity(darts.len());
    let mut previous_end: Option<[f64; 3]> = None;
    let mut first_start: Option<[f64; 3]> = None;

    for dart in darts {
        let Some(edge) = edges.get(dart.edge) else {
            return Err(LayoutError::FaceAssembly { face });
        };
        let mut points = edge.curve.points.clone();
        if !dart.forward {
            points.reverse();
        }
        let Some(&start) = points.first() else {
            return Err(LayoutError::FaceAssembly { face });
        };
        if let Some(previous) = previous_end {
            let mut shift = [0.0; 3];
            for axis in axes() {
                let period = cell_period(&cell, axis);
                let difference = coordinate(&previous, axis) - coordinate(&start, axis);
                let turns = (difference / period).round();
                let value = turns * period;
                if !difference.is_finite() || !turns.is_finite() || !value.is_finite() {
                    return Err(LayoutError::FaceAssembly { face });
                }
                set_coordinate(&mut shift, axis, value);
            }
            for point in &mut points {
                for axis in axes() {
                    add_coordinate(point, axis, coordinate(&shift, axis));
                }
            }
            let Some(&joined) = points.first() else {
                return Err(LayoutError::FaceAssembly { face });
            };
            let gap = distance_3d(joined, previous);
            if !gap.is_finite() || gap > join_tolerance {
                return Err(LayoutError::FaceAssembly { face });
            }
        } else {
            first_start = Some(start);
        }
        let Some(&end) = points.last() else {
            return Err(LayoutError::FaceAssembly { face });
        };
        previous_end = Some(end);
        segments.push(points);
    }

    let (Some(first), Some(last)) = (first_start, previous_end) else {
        return Err(LayoutError::FaceAssembly { face });
    };
    for axis in axes() {
        let period = cell_period(&cell, axis);
        let difference = coordinate(&last, axis) - coordinate(&first, axis);
        let turns = (difference / period).round();
        let residual = difference - turns * period;
        if !residual.is_finite() || residual.abs() > join_tolerance {
            return Err(LayoutError::FaceAssembly { face });
        }
    }
    Ok(segments)
}

/// Unwraps one face, classifies its sub-box and checks boundary containment.
fn classify_face(
    cell: Cell,
    opts: &LayoutOpts,
    edges: &[LayoutEdge],
    darts: &[Dart],
    face: usize,
) -> Result<[usize; 3], LayoutError> {
    let join_tolerance = opts.vertex_tolerance.max(1e-12);
    let mut segments = assemble_face_segments(cell, join_tolerance, edges, darts, face)?;
    let Some(centroid) = boundary_centroid(&segments) else {
        return Err(LayoutError::FaceAssembly { face });
    };
    let mut sub_box = [0_usize; 3];
    let mut fundamental = [0.0; 3];
    for axis in axes() {
        let min = coordinate(&cell.min, axis);
        let max = coordinate(&cell.max, axis);
        let period = cell_period(&cell, axis);
        let relative = (coordinate(&centroid, axis) - min).rem_euclid(period);
        let half = 0.5 * period;
        if !relative.is_finite()
            || relative <= join_tolerance
            || period - relative <= join_tolerance
            || (relative - half).abs() <= join_tolerance
        {
            return Err(LayoutError::SubBoxAmbiguous { face, centroid });
        }
        let bit = usize::from(relative > half);
        match axis {
            Axis::X => sub_box[0] = bit,
            Axis::Y => sub_box[1] = bit,
            Axis::Z => sub_box[2] = bit,
        }
        let target = min + relative;
        if !target.is_finite() || target >= max {
            return Err(LayoutError::SubBoxAmbiguous { face, centroid });
        }
        set_coordinate(&mut fundamental, axis, target);
    }

    let mut shift = [0.0; 3];
    for axis in axes() {
        let period = cell_period(&cell, axis);
        let difference = coordinate(&fundamental, axis) - coordinate(&centroid, axis);
        let turns = (difference / period).round();
        let value = turns * period;
        if !difference.is_finite() || !turns.is_finite() || !value.is_finite() {
            return Err(LayoutError::FaceAssembly { face });
        }
        set_coordinate(&mut shift, axis, value);
    }
    for segment in &mut segments {
        for point in segment {
            for axis in axes() {
                add_coordinate(point, axis, coordinate(&shift, axis));
            }
        }
    }

    for axis in axes() {
        let min = coordinate(&cell.min, axis);
        let max = coordinate(&cell.max, axis);
        let mid = min + 0.5 * cell_period(&cell, axis);
        let bit = match axis {
            Axis::X => sub_box[0],
            Axis::Y => sub_box[1],
            Axis::Z => sub_box[2],
        };
        let (low, high) = if bit == 0 { (min, mid) } else { (mid, max) };
        for segment in &segments {
            for point in segment {
                let value = coordinate(point, axis);
                if !value.is_finite()
                    || value < low - join_tolerance
                    || value > high + join_tolerance
                {
                    return Err(LayoutError::FaceNotContained { face, sub_box });
                }
            }
        }
    }
    Ok(sub_box)
}

/// Builds the rotation system and extracts/classifies all face cycles.
fn build_faces(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    opts: &LayoutOpts,
    trace_opts: &TraceOpts,
    vertices: &[LayoutVertex],
    edges: &[LayoutEdge],
    evaluator: &mut ScalarEvaluator,
) -> Result<Vec<LayoutFace>, LayoutError> {
    let rotation = build_rotation_system(spec, trace_opts, vertices, edges, evaluator)?;
    let Some(total) = edges.len().checked_mul(2) else {
        return Err(LayoutError::FaceAssembly { face: 0 });
    };
    let mut seen = vec![false; total];
    let mut faces = Vec::new();
    for start in 0..total {
        let Some(&visited) = seen.get(start) else {
            return Err(LayoutError::FaceAssembly { face: faces.len() });
        };
        if visited {
            continue;
        }
        let face_index = faces.len();
        let mut darts = Vec::new();
        let mut current = start;
        let mut steps = 0_usize;
        loop {
            if steps > total {
                return Err(LayoutError::FaceAssembly { face: face_index });
            }
            let Some(flag) = seen.get_mut(current) else {
                return Err(LayoutError::FaceAssembly { face: face_index });
            };
            if *flag {
                if current == start {
                    break;
                }
                return Err(LayoutError::FaceAssembly { face: face_index });
            }
            *flag = true;
            darts.push(dart_from_index(current));
            let Some(next) = rotation.get(current ^ 1).copied() else {
                return Err(LayoutError::FaceAssembly { face: face_index });
            };
            current = next;
            steps += 1;
        }
        let sub_box = classify_face(cell, opts, edges, &darts, face_index)?;
        faces.push(LayoutFace { darts, sub_box });
    }
    Ok(faces)
}
