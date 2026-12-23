// SPDX-License-Identifier: Apache-2.0

//! N-gon face splitting and shared projected interior curves.
//!
//! P1-09 turns every face of a P1-08 periodic cut-plane layout into quads:
//! each face gets one projected centre, one half-arc midpoint per side and an
//! interior curve from the centre to each midpoint. A face with `n` sides
//! yields `n` quads whose corners are
//! `(centre, midpoint_k, midpoint_{k+1}, vertex_{k+1})`; sibling quads share
//! the same interior allocation. Every failure is a typed [`SplitError`]; no
//! path panics or loops without a bound.

use std::fmt;
use std::sync::Arc;

use crate::layout::{Layout, LayoutFace, assemble_face_segments, distance_3d, validate_cell};
use crate::project::{ProjectError, ProjectOpts, SurfaceSpec, project};
use crate::trace::Polyline;

/// Default number of uniformly arc-length-resampled boundary points used for
/// the face centre mean.
pub const DEFAULT_SPLIT_BOUNDARY_SAMPLES: usize = 721;

/// Default number of samples on each projected interior curve.
pub const DEFAULT_SPLIT_INTERIOR_SAMPLES: usize = 121;

/// Default number of samples on each resampled half-dart boundary curve.
pub const DEFAULT_SPLIT_HALF_EDGE_SAMPLES: usize = 65;

/// Default maximum allowed interior-curve jump ratio (largest consecutive step
/// divided by the median step).
pub const DEFAULT_SPLIT_MAX_JUMP_RATIO: f64 = 4.0;

/// Default lattice join and closure tolerance in field coordinates.
pub const DEFAULT_SPLIT_JOIN_TOLERANCE: f64 = 1e-6;

/// Upper bound on every split sample count, keeping allocations bounded.
const MAX_SPLIT_SAMPLES: usize = 1_000_000;

/// Tuning options for [`split_layout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitOpts {
    /// Uniform boundary samples used for the face centre mean. Must lie in
    /// `3..=1_000_000`.
    pub boundary_samples: usize,
    /// Samples on each interior curve, including exact endpoints. Must lie in
    /// `2..=1_000_000`.
    pub interior_samples: usize,
    /// Samples on each resampled half-dart boundary curve, including exact
    /// endpoints. Must lie in `2..=1_000_000`.
    pub half_edge_samples: usize,
    /// Maximum allowed largest-to-median consecutive step ratio on an
    /// interior curve. Must be finite and at least `1.0`.
    pub max_jump_ratio: f64,
    /// Lattice join and closure tolerance for face assembly. Must be finite
    /// and positive.
    pub join_tolerance: f64,
    /// Newton projection options for face centres and interior samples.
    pub projection: ProjectOpts,
}

impl Default for SplitOpts {
    fn default() -> Self {
        Self {
            boundary_samples: DEFAULT_SPLIT_BOUNDARY_SAMPLES,
            interior_samples: DEFAULT_SPLIT_INTERIOR_SAMPLES,
            half_edge_samples: DEFAULT_SPLIT_HALF_EDGE_SAMPLES,
            max_jump_ratio: DEFAULT_SPLIT_MAX_JUMP_RATIO,
            join_tolerance: DEFAULT_SPLIT_JOIN_TOLERANCE,
            projection: ProjectOpts::default(),
        }
    }
}

/// A split layout: the input layout plus per-face splits, shared interior
/// curves and the resulting quads.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitLayout {
    /// Clone of the input P1-08 layout.
    pub layout: Layout,
    /// Per-face split data in input face order.
    pub faces: Vec<SplitFace>,
    /// Interior curves in `(face, side)` order; sibling quads share these.
    pub interior: Vec<InteriorCurve>,
    /// Quads in `(face, side)` order, one per face side.
    pub quads: Vec<QuadFace>,
}

/// Split data for one layout face.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitFace {
    /// Projected face centre.
    pub centre: [f64; 3],
    /// Per-side edge midpoints at half the face-frame dart arc length.
    pub midpoints: Vec<[f64; 3]>,
    /// Indices into [`SplitLayout::interior`] in side order.
    pub interior: Vec<usize>,
    /// Indices into [`SplitLayout::quads`] in side order.
    pub quads: Vec<usize>,
}

/// One projected interior curve from a face centre to a side midpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct InteriorCurve {
    /// Index of the owning face in the input layout.
    pub face: usize,
    /// Side index of the owning face.
    pub side: usize,
    /// Shared centre-to-midpoint polyline; sibling quads hold clones of this
    /// allocation.
    pub curve: Arc<Polyline>,
}

/// One quad obtained by splitting a face side.
#[derive(Debug, Clone, PartialEq)]
pub struct QuadFace {
    /// Index of the owning face in the input layout.
    pub face: usize,
    /// Side index of the owning face.
    pub side: usize,
    /// Corners `[centre, midpoint_k, midpoint_{k+1}, vertex_{k+1}]`.
    pub corners: [[f64; 3]; 4],
    /// Shared interior curve from `centre` to `midpoint_k`.
    pub c0: Arc<Polyline>,
    /// Resampled second half of dart `k+1`, from `midpoint_{k+1}` to
    /// `vertex_{k+1}`.
    pub c1: Arc<Polyline>,
    /// Shared interior curve from `centre` to `midpoint_{k+1}`.
    pub d0: Arc<Polyline>,
    /// Resampled second half of dart `k`, from `midpoint_k` to
    /// `vertex_{k+1}`.
    pub d1: Arc<Polyline>,
}

/// Explicit failure modes of [`split_layout`].
#[derive(Debug, Clone, PartialEq)]
pub enum SplitError {
    /// `SurfaceSpec::level` is not finite.
    InvalidLevel,
    /// `SurfaceSpec::tol` is not finite or not positive.
    InvalidTolerance,
    /// A split or projection option is out of range or inconsistent.
    InvalidOptions,
    /// The layout cell bounds are non-finite, unordered or collapse the
    /// midpoint.
    InvalidCell,
    /// A face is malformed, does not assemble or has degenerate spacing.
    DegenerateFace {
        /// Index of the failing face.
        face: usize,
    },
    /// Projecting a face centre failed.
    CentreProjection {
        /// Index of the failing face.
        face: usize,
        /// Underlying projection failure.
        source: ProjectError,
    },
    /// Projecting one interior-curve sample failed.
    InteriorProjection {
        /// Index of the failing face.
        face: usize,
        /// Side index of the failing interior curve.
        side: usize,
        /// Zero-based sample index on the interior curve.
        sample: usize,
        /// Underlying projection failure.
        source: ProjectError,
    },
    /// An interior curve jumped between sheets.
    SheetJump {
        /// Index of the failing face.
        face: usize,
        /// Side index of the failing interior curve.
        side: usize,
        /// Largest consecutive step divided by the median step.
        ratio: f64,
        /// Configured maximum allowed ratio.
        limit: f64,
    },
}

impl fmt::Display for SplitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLevel => write!(f, "surface level must be finite"),
            Self::InvalidTolerance => {
                write!(f, "surface tolerance must be finite and positive")
            }
            Self::InvalidOptions => write!(f, "split options are invalid or inconsistent"),
            Self::InvalidCell => write!(
                f,
                "layout cell must have finite, strictly increasing bounds with a representable midpoint"
            ),
            Self::DegenerateFace { face } => {
                write!(f, "split face {face} is degenerate or malformed")
            }
            Self::CentreProjection { face, source } => {
                write!(f, "split face {face} centre projection failed: {source}")
            }
            Self::InteriorProjection {
                face,
                side,
                sample,
                source,
            } => write!(
                f,
                "split face {face} side {side} interior sample {sample} projection failed: {source}"
            ),
            Self::SheetJump {
                face,
                side,
                ratio,
                limit,
            } => write!(
                f,
                "split face {face} side {side} interior curve jumps across sheets \
                 (step ratio {ratio} exceeds limit {limit})"
            ),
        }
    }
}

impl std::error::Error for SplitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CentreProjection { source, .. } | Self::InteriorProjection { source, .. } => {
                Some(source)
            }
            _ => None,
        }
    }
}

/// Splits every face of a periodic layout into quads through a projected
/// centre and shared projected interior curves.
///
/// The surface level and tolerance, split and projection options, cell bounds
/// and every face's darts and curves are validated before field evaluation.
/// Each face's dart curves are then joined with lattice shifts in its first
/// dart frame; the closed boundary is resampled uniformly at
/// `opts.boundary_samples` arc-length fractions, and the raw centre is the
/// mean of the first `m - 1` samples. The raw centre is projected once with
/// [`project`]; side midpoints lie at half each face-frame dart's arc length.
/// Every interior curve samples the straight centre-to-midpoint chord at
/// `opts.interior_samples` uniform fractions, projecting intermediate samples
/// onto the level set while keeping both endpoints exact. Curves whose largest
/// consecutive step exceeds `opts.max_jump_ratio` times the median step are
/// rejected.
///
/// A face with `n` sides yields `n` quads in side order. Their corners are
/// `(centre, midpoint_k, midpoint_{k+1}, vertex_{k+1})`; `c0` and `d0` share
/// the stored interior-curve allocations with sibling quads, while `c1` and
/// `d1` resample the second halves of darts `k + 1` and `k` with endpoints
/// snapped bit-exactly to the shared split points.
pub fn split_layout(
    spec: &SurfaceSpec<'_>,
    layout: &Layout,
    opts: &SplitOpts,
) -> Result<SplitLayout, SplitError> {
    validate_inputs(spec, layout, opts)?;
    let prepared = prepare_faces(layout, opts)?;
    let mut faces = Vec::with_capacity(layout.faces.len());
    let mut interior = Vec::new();
    let mut quads = Vec::new();
    for (face_index, (face, prep)) in layout.faces.iter().zip(prepared).enumerate() {
        let split = split_face(
            face_index,
            face,
            prep,
            spec,
            opts,
            &mut interior,
            &mut quads,
        )?;
        faces.push(split);
    }
    Ok(SplitLayout {
        layout: layout.clone(),
        faces,
        interior,
        quads,
    })
}

/// Validates the surface, options and cell before any field evaluation.
fn validate_inputs(
    spec: &SurfaceSpec<'_>,
    layout: &Layout,
    opts: &SplitOpts,
) -> Result<(), SplitError> {
    if !spec.level.is_finite() {
        return Err(SplitError::InvalidLevel);
    }
    if !spec.tol.is_finite() || spec.tol <= 0.0 {
        return Err(SplitError::InvalidTolerance);
    }
    validate_options(opts)?;
    validate_cell(layout.cell).map_err(|_| SplitError::InvalidCell)?;
    Ok(())
}

/// Validates split and embedded projection options.
fn validate_options(opts: &SplitOpts) -> Result<(), SplitError> {
    let invalid = !(3..=MAX_SPLIT_SAMPLES).contains(&opts.boundary_samples)
        || !(2..=MAX_SPLIT_SAMPLES).contains(&opts.interior_samples)
        || !(2..=MAX_SPLIT_SAMPLES).contains(&opts.half_edge_samples)
        || !opts.max_jump_ratio.is_finite()
        || opts.max_jump_ratio < 1.0
        || !opts.join_tolerance.is_finite()
        || opts.join_tolerance <= 0.0
        || opts.projection.max_iterations == 0
        || !opts.projection.min_gradient.is_finite()
        || opts.projection.min_gradient <= 0.0
        || !opts.projection.max_step.is_finite()
        || opts.projection.max_step <= 0.0;
    if invalid {
        return Err(SplitError::InvalidOptions);
    }
    Ok(())
}

/// Face-frame geometry prepared without evaluating the field.
struct PreparedFace {
    /// Mean of the uniformly resampled boundary samples.
    centre_raw: [f64; 3],
    /// Joined dart traversal polylines in the first-dart frame.
    segments: Vec<Vec<[f64; 3]>>,
    /// Cumulative traversal arc lengths for each dart polyline.
    segment_lengths: Vec<Vec<f64>>,
    /// Half-arc midpoints per face side.
    midpoints: Vec<[f64; 3]>,
    /// Start vertices per face side in the face frame.
    vertices: Vec<[f64; 3]>,
}

/// Validates faces and assembles their field-free geometry.
fn prepare_faces(layout: &Layout, opts: &SplitOpts) -> Result<Vec<PreparedFace>, SplitError> {
    let mut prepared = Vec::with_capacity(layout.faces.len());
    for (face_index, face) in layout.faces.iter().enumerate() {
        let degenerate = SplitError::DegenerateFace { face: face_index };
        if face.darts.len() < 3 || face.sub_box.iter().any(|&bit| bit > 1) {
            return Err(degenerate);
        }
        for dart in &face.darts {
            let edge = layout
                .edges
                .get(dart.edge)
                .ok_or_else(|| degenerate.clone())?;
            validate_edge_curve(&edge.curve).map_err(|()| degenerate.clone())?;
        }
        let segments = assemble_face_segments(
            layout.cell,
            opts.join_tolerance,
            &layout.edges,
            &face.darts,
            face_index,
        )
        .map_err(|_| degenerate.clone())?;
        if segments.len() != face.darts.len() {
            return Err(degenerate);
        }
        let mut segment_lengths = Vec::with_capacity(segments.len());
        let mut midpoints = Vec::with_capacity(segments.len());
        let mut vertices = Vec::with_capacity(segments.len());
        for segment in &segments {
            let lengths = traversal_lengths(segment).map_err(|()| degenerate.clone())?;
            let vertex = *segment.first().ok_or_else(|| degenerate.clone())?;
            let midpoint = point_at(segment, &lengths, 0.5).map_err(|()| degenerate.clone())?;
            vertices.push(vertex);
            midpoints.push(midpoint);
            segment_lengths.push(lengths);
        }
        let centre_raw =
            boundary_mean(&segments, opts.boundary_samples).map_err(|()| degenerate.clone())?;
        prepared.push(PreparedFace {
            centre_raw,
            segments,
            segment_lengths,
            midpoints,
            vertices,
        });
    }
    Ok(prepared)
}

/// Validates a stored edge polyline's points and cumulative arc lengths.
pub(crate) fn validate_edge_curve(curve: &Polyline) -> Result<(), ()> {
    if curve.points.len() < 2 || curve.arc_lengths.len() != curve.points.len() {
        return Err(());
    }
    if !curve
        .points
        .iter()
        .all(|point| point.iter().all(|coordinate| coordinate.is_finite()))
    {
        return Err(());
    }
    let mut previous: Option<f64> = None;
    for &length in &curve.arc_lengths {
        if !length.is_finite() {
            return Err(());
        }
        match previous {
            None => {
                if length.abs() > 0.0 {
                    return Err(());
                }
            }
            Some(previous_length) => {
                if length <= previous_length {
                    return Err(());
                }
            }
        }
        previous = Some(length);
    }
    Ok(())
}

/// Computes strictly increasing cumulative arc lengths of a traversal polyline.
fn traversal_lengths(points: &[[f64; 3]]) -> Result<Vec<f64>, ()> {
    if points.len() < 2 {
        return Err(());
    }
    let first = *points.first().ok_or(())?;
    if !first.iter().all(|component| component.is_finite()) {
        return Err(());
    }
    let mut lengths = Vec::with_capacity(points.len());
    lengths.push(0.0);
    let mut total = 0.0;
    let mut previous = first;
    for &point in points.iter().skip(1) {
        if !point.iter().all(|component| component.is_finite()) {
            return Err(());
        }
        let step = distance_3d(previous, point);
        if !step.is_finite() || step <= 0.0 {
            return Err(());
        }
        total += step;
        if !total.is_finite() {
            return Err(());
        }
        lengths.push(total);
        previous = point;
    }
    Ok(lengths)
}

/// Samples a polyline at fraction `fraction` of its total arc length.
pub(crate) fn point_at(
    points: &[[f64; 3]],
    lengths: &[f64],
    fraction: f64,
) -> Result<[f64; 3], ()> {
    if points.is_empty() || points.len() != lengths.len() || !fraction.is_finite() {
        return Err(());
    }
    let fraction = fraction.clamp(0.0, 1.0);
    let first = *points.first().ok_or(())?;
    if fraction <= 0.0 {
        return Ok(first);
    }
    let last = *points.last().ok_or(())?;
    if fraction >= 1.0 {
        return Ok(last);
    }
    let total = *lengths.last().ok_or(())?;
    if !total.is_finite() || total <= 0.0 {
        return Err(());
    }
    let target = fraction * total;
    if !target.is_finite() {
        return Err(());
    }
    let upper_index = lengths.partition_point(|&length| length < target);
    if upper_index == 0 {
        return Ok(first);
    }
    let Some(&upper_length) = lengths.get(upper_index) else {
        return Ok(last);
    };
    let Some(lower_index) = upper_index.checked_sub(1) else {
        return Err(());
    };
    let Some(&lower_length) = lengths.get(lower_index) else {
        return Err(());
    };
    let Some(&lower_point) = points.get(lower_index) else {
        return Err(());
    };
    let Some(&upper_point) = points.get(upper_index) else {
        return Err(());
    };
    let span = upper_length - lower_length;
    if !span.is_finite() || span <= 0.0 {
        return Ok(lower_point);
    }
    let weight = ((target - lower_length) / span).clamp(0.0, 1.0);
    let result = [
        (1.0 - weight) * lower_point[0] + weight * upper_point[0],
        (1.0 - weight) * lower_point[1] + weight * upper_point[1],
        (1.0 - weight) * lower_point[2] + weight * upper_point[2],
    ];
    if result.iter().all(|component| component.is_finite()) {
        Ok(result)
    } else {
        Err(())
    }
}

/// Divides an index by a denominator as an `f64` without lossy casts.
pub(crate) fn fraction(index: usize, denominator: usize) -> Result<f64, ()> {
    let numerator_value = u32::try_from(index).map_err(|_| ())?;
    let denominator_value = u32::try_from(denominator).map_err(|_| ())?;
    if denominator_value == 0 {
        return Err(());
    }
    Ok(f64::from(numerator_value) / f64::from(denominator_value))
}

/// Builds the closed face boundary loop and its centre mean.
fn boundary_mean(segments: &[Vec<[f64; 3]>], samples: usize) -> Result<[f64; 3], ()> {
    if samples < 3 || segments.is_empty() {
        return Err(());
    }
    let mut full = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        if segment.len() < 2 {
            return Err(());
        }
        if index + 1 == segments.len() {
            full.extend_from_slice(segment);
        } else {
            let keep = segment.len().checked_sub(1).ok_or(())?;
            let slice = segment.get(..keep).ok_or(())?;
            full.extend_from_slice(slice);
        }
    }
    let first = *full.first().ok_or(())?;
    let last = *full.last().ok_or(())?;
    if distance_3d(first, last) < 1e-9 {
        full.pop();
    }
    let first = *full.first().ok_or(())?;
    full.push(first);
    let lengths = traversal_lengths(&full)?;
    let denominator = samples.checked_sub(1).ok_or(())?;
    let mut sum = [0.0; 3];
    for index in 0..samples {
        let fraction_value = fraction(index, denominator)?;
        let point = point_at(&full, &lengths, fraction_value)?;
        if index + 1 < samples {
            for (accumulator, value) in sum.iter_mut().zip(point) {
                *accumulator += value;
            }
            if !sum.iter().all(|component| component.is_finite()) {
                return Err(());
            }
        }
    }
    let divisor = f64::from(u32::try_from(denominator).map_err(|_| ())?);
    let mean = [sum[0] / divisor, sum[1] / divisor, sum[2] / divisor];
    if mean.iter().all(|component| component.is_finite()) {
        Ok(mean)
    } else {
        Err(())
    }
}

/// Builds one polyline and its cumulative arc lengths, requiring finite
/// points and non-decreasing finite lengths.
fn polyline_from_points(points: Vec<[f64; 3]>) -> Result<Polyline, ()> {
    if points.len() < 2
        || !points
            .iter()
            .all(|point| point.iter().all(|coordinate| coordinate.is_finite()))
    {
        return Err(());
    }
    let mut arc_lengths = Vec::with_capacity(points.len());
    arc_lengths.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        let [from, to] = pair else {
            return Err(());
        };
        let step = distance_3d(*from, *to);
        if !step.is_finite() {
            return Err(());
        }
        total += step;
        if !total.is_finite() {
            return Err(());
        }
        arc_lengths.push(total);
    }
    Ok(Polyline {
        points,
        arc_lengths,
        closed: false,
    })
}

/// Splits one prepared face into interior curves and quads.
fn split_face(
    face_index: usize,
    face: &LayoutFace,
    prep: PreparedFace,
    spec: &SurfaceSpec<'_>,
    opts: &SplitOpts,
    interior: &mut Vec<InteriorCurve>,
    quads: &mut Vec<QuadFace>,
) -> Result<SplitFace, SplitError> {
    let sides = face.darts.len();
    let projected = project(spec, prep.centre_raw, &opts.projection).map_err(|source| {
        SplitError::CentreProjection {
            face: face_index,
            source,
        }
    })?;
    let centre = projected.point;
    if !centre.iter().all(|component| component.is_finite()) {
        return Err(SplitError::DegenerateFace { face: face_index });
    }
    let mut face_interior = Vec::with_capacity(sides);
    let mut curves = Vec::with_capacity(sides);
    for side in 0..sides {
        let midpoint = *prep
            .midpoints
            .get(side)
            .ok_or(SplitError::DegenerateFace { face: face_index })?;
        let curve = interior_curve(spec, centre, midpoint, face_index, side, opts)?;
        let arc = Arc::new(curve);
        let interior_index = interior.len();
        interior.push(InteriorCurve {
            face: face_index,
            side,
            curve: Arc::clone(&arc),
        });
        face_interior.push(interior_index);
        curves.push(arc);
    }
    let mut face_quads = Vec::with_capacity(sides);
    for side in 0..sides {
        let next = if side + 1 == sides { 0 } else { side + 1 };
        let quad = build_quad(face_index, side, next, centre, &prep, &curves, opts)?;
        let quad_index = quads.len();
        quads.push(quad);
        face_quads.push(quad_index);
    }
    Ok(SplitFace {
        centre,
        midpoints: prep.midpoints,
        interior: face_interior,
        quads: face_quads,
    })
}

/// Projects one centre-to-midpoint interior curve and checks for sheet jumps.
fn interior_curve(
    spec: &SurfaceSpec<'_>,
    centre: [f64; 3],
    midpoint: [f64; 3],
    face: usize,
    side: usize,
    opts: &SplitOpts,
) -> Result<Polyline, SplitError> {
    let samples = opts.interior_samples;
    let last_index = samples
        .checked_sub(1)
        .ok_or(SplitError::DegenerateFace { face })?;
    let mut points = Vec::with_capacity(samples);
    points.push(centre);
    for sample in 1..last_index {
        let weight =
            fraction(sample, last_index).map_err(|()| SplitError::DegenerateFace { face })?;
        let raw = [
            (1.0 - weight) * centre[0] + weight * midpoint[0],
            (1.0 - weight) * centre[1] + weight * midpoint[1],
            (1.0 - weight) * centre[2] + weight * midpoint[2],
        ];
        let projected = project(spec, raw, &opts.projection).map_err(|source| {
            SplitError::InteriorProjection {
                face,
                side,
                sample,
                source,
            }
        })?;
        points.push(projected.point);
    }
    points.push(midpoint);
    let curve = polyline_from_points(points).map_err(|()| SplitError::DegenerateFace { face })?;
    let ratio = jump_step_ratio(&curve.points).map_err(|()| SplitError::DegenerateFace { face })?;
    if !ratio.is_finite() || ratio > opts.max_jump_ratio {
        return Err(SplitError::SheetJump {
            face,
            side,
            ratio,
            limit: opts.max_jump_ratio,
        });
    }
    Ok(curve)
}

/// Computes the largest consecutive interior step divided by the median step.
fn jump_step_ratio(points: &[[f64; 3]]) -> Result<f64, ()> {
    let mut steps = Vec::with_capacity(points.len().saturating_sub(1));
    for pair in points.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        let step = distance_3d(*from, *to);
        if !step.is_finite() {
            return Err(());
        }
        steps.push(step);
    }
    if steps.is_empty() {
        return Err(());
    }
    let max_step = steps.iter().copied().fold(0.0_f64, f64::max);
    if !max_step.is_finite() {
        return Err(());
    }
    let mut sorted = steps;
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len();
    let median = if count.is_multiple_of(2) {
        let Some(middle) = count.checked_div(2) else {
            return Err(());
        };
        let Some(lower_index) = middle.checked_sub(1) else {
            return Err(());
        };
        let Some(&low) = sorted.get(lower_index) else {
            return Err(());
        };
        let Some(&high) = sorted.get(middle) else {
            return Err(());
        };
        f64::midpoint(low, high)
    } else {
        let Some(&value) = sorted.get(count / 2) else {
            return Err(());
        };
        value
    };
    if !median.is_finite() || median <= 0.0 {
        return Err(());
    }
    Ok(max_step / median)
}

/// Direction of a half-dart boundary curve sampled from its midpoint.
#[derive(Debug, Clone, Copy)]
enum HalfArc {
    /// `t` runs from `0.5` down to `0.0` (midpoint to dart start).
    ToStart,
    /// `t` runs from `0.5` up to `1.0` (midpoint to dart end).
    ToEnd,
}

/// Builds one quad from the shared interior curves and half-dart arcs.
fn build_quad(
    face: usize,
    side: usize,
    next: usize,
    centre: [f64; 3],
    prep: &PreparedFace,
    curves: &[Arc<Polyline>],
    opts: &SplitOpts,
) -> Result<QuadFace, SplitError> {
    let degenerate = SplitError::DegenerateFace { face };
    let midpoint = *prep.midpoints.get(side).ok_or_else(|| degenerate.clone())?;
    let next_midpoint = *prep.midpoints.get(next).ok_or_else(|| degenerate.clone())?;
    let next_vertex = *prep.vertices.get(next).ok_or_else(|| degenerate.clone())?;
    let corners = [centre, midpoint, next_midpoint, next_vertex];
    let c0 = Arc::clone(curves.get(side).ok_or_else(|| degenerate.clone())?);
    let d0 = Arc::clone(curves.get(next).ok_or_else(|| degenerate.clone())?);
    let c1 = half_edge_arc(
        prep,
        next,
        HalfArc::ToStart,
        corners[2],
        corners[3],
        opts.half_edge_samples,
        &degenerate,
    )?;
    let d1 = half_edge_arc(
        prep,
        side,
        HalfArc::ToEnd,
        corners[1],
        corners[3],
        opts.half_edge_samples,
        &degenerate,
    )?;
    Ok(QuadFace {
        face,
        side,
        corners,
        c0,
        c1,
        d0,
        d1,
    })
}

/// Samples one second-half dart curve with bit-exact endpoint snapping.
fn half_edge_arc(
    prep: &PreparedFace,
    dart: usize,
    direction: HalfArc,
    start: [f64; 3],
    end: [f64; 3],
    samples: usize,
    degenerate: &SplitError,
) -> Result<Arc<Polyline>, SplitError> {
    let points = prep.segments.get(dart).ok_or_else(|| degenerate.clone())?;
    let lengths = prep
        .segment_lengths
        .get(dart)
        .ok_or_else(|| degenerate.clone())?;
    let denominator = samples.checked_sub(1).ok_or_else(|| degenerate.clone())?;
    let mut output = Vec::with_capacity(samples);
    for index in 0..samples {
        let weight = fraction(index, denominator).map_err(|()| degenerate.clone())?;
        let fraction_value = match direction {
            HalfArc::ToStart => 0.5 * (1.0 - weight),
            HalfArc::ToEnd => f64::midpoint(1.0, weight),
        };
        let point = point_at(points, lengths, fraction_value).map_err(|()| degenerate.clone())?;
        output.push(point);
    }
    let Some(first) = output.first_mut() else {
        return Err(degenerate.clone());
    };
    *first = start;
    let Some(last) = output.last_mut() else {
        return Err(degenerate.clone());
    };
    *last = end;
    let curve = polyline_from_points(output).map_err(|()| degenerate.clone())?;
    Ok(Arc::new(curve))
}
