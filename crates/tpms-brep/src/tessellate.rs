// SPDX-License-Identifier: Apache-2.0

//! Chordal-tolerance tessellation of validated B-reps (D-009, D-039).
//!
//! [`tessellate_brep`] turns a validated [`Brep`] into closed, outward-oriented
//! triangle meshes, one [`ShellMesh`] per shell. Every shared B-rep edge is
//! sampled once from its fitted curve and reused bitwise by the adjacent
//! faces, so boundary vertices weld exactly without a positional tolerance. The
//! global edge subdivision count is the smallest power of two (from 2 up to
//! [`MAX_SEGMENTS_PER_EDGE`]) whose sampled chordal deviation from the B-spline
//! edges and faces is at most the requested tolerance. Planar caps with holes
//! are triangulated by bridging each hole to the outer loop and ear clipping.
//!
//! Each shell mesh is checked for watertightness before it is returned: every
//! directed half-edge must occur once and its reverse once, no triangle may be
//! degenerate, and the signed volume must be positive (outward orientation).
//! The preview mesh is never involved.

use std::collections::BTreeMap;

use tpms_fit::{BSplineSurface, SplineError, eval_curve, eval_surface};

use crate::brep::{Brep, Edge, EdgeUse, Face, FaceGeometry, Plane};
use crate::planar::{project_points, projection_axes};
use crate::validate::{BrepError, validate_brep};

/// Chordal tolerance used when a caller does not choose one (guide 41.4).
pub const DEFAULT_CHORDAL_TOLERANCE_MM: f64 = 0.01;
/// Smallest edge subdivision count considered by the chordal search.
pub const MIN_SEGMENTS_PER_EDGE: usize = 2;
/// Largest edge subdivision count considered; smaller tolerances fail typed.
pub const MAX_SEGMENTS_PER_EDGE: usize = 256;

/// Relative tolerance for matching loop corners to surface parameter corners.
const CORNER_TOLERANCE_FACTOR: f64 = 1e-7;
/// Relative tolerance for planar orientation and ear-clipping tests.
const AREA_EPSILON_FACTOR: f64 = 1e-14;

/// Tessellation options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TessOptions {
    /// Maximum chordal deviation between the B-rep and its triangle mesh, in
    /// millimetres; must be finite and positive.
    pub chordal_tolerance_mm: f64,
}

impl Default for TessOptions {
    fn default() -> Self {
        Self {
            chordal_tolerance_mm: DEFAULT_CHORDAL_TOLERANCE_MM,
        }
    }
}

/// One closed, consistently oriented shell triangle mesh.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellMesh {
    /// Index of the shell in [`Brep::shells`].
    pub shell: usize,
    /// Welded vertex positions in millimetres, in first-use order.
    pub vertices: Vec<[f64; 3]>,
    /// Outward-oriented triangles as indices into [`ShellMesh::vertices`].
    pub triangles: Vec<[u32; 3]>,
}

/// Validated tessellation of a B-rep.
#[derive(Debug, Clone, PartialEq)]
pub struct Tessellation {
    /// Common edge subdivision count used on every edge and surface face.
    pub segments_per_edge: usize,
    /// Largest sampled chordal deviation at that subdivision count, in mm.
    pub max_sampled_deviation_mm: f64,
    /// Requested chordal tolerance, in mm.
    pub chordal_tolerance_mm: f64,
    /// One watertight mesh per B-rep shell, in shell order.
    pub shells: Vec<ShellMesh>,
}

impl Tessellation {
    /// Total number of triangles over every shell.
    pub fn triangle_count(&self) -> usize {
        self.shells.iter().map(|mesh| mesh.triangles.len()).sum()
    }

    /// Total number of welded vertices over every shell.
    pub fn vertex_count(&self) -> usize {
        self.shells.iter().map(|mesh| mesh.vertices.len()).sum()
    }

    /// Number of shells in the tessellation.
    pub fn shell_count(&self) -> usize {
        self.shells.len()
    }

    /// Signed volume enclosed by all shells in cubic millimetres.
    ///
    /// Every shell is outward oriented, so the sum is the enclosed volume of
    /// the mesh; the value converges to the B-rep volume as the tolerance
    /// decreases.
    pub fn signed_volume_mm3(&self) -> f64 {
        self.shells.iter().map(shell_signed_volume).sum::<f64>()
    }
}

/// Typed tessellation failures.
#[derive(Debug)]
pub enum TessError {
    /// The requested chordal tolerance is not finite and positive.
    InvalidTolerance {
        /// Rejected tolerance, in millimetres.
        tolerance_mm: f64,
    },
    /// The B-rep failed `validate_brep` before tessellation.
    Validation(BrepError),
    /// An edge curve could not be evaluated.
    EdgeEval {
        /// Edge index in the B-rep.
        edge: usize,
        /// Underlying B-spline error.
        source: SplineError,
    },
    /// A B-spline face could not be evaluated.
    SurfaceEval {
        /// Face index in the B-rep.
        face: usize,
        /// Underlying B-spline error.
        source: SplineError,
    },
    /// An evaluation produced a non-finite coordinate.
    NonFiniteCoordinate {
        /// Edge or face index in the B-rep.
        face: usize,
    },
    /// A face loop does not match the surface parameter boundary.
    FaceLoopMapping {
        /// Face index in the B-rep.
        face: usize,
    },
    /// A planar loop could not be triangulated.
    PlanarTriangulation {
        /// Face index in the B-rep.
        face: usize,
    },
    /// A produced triangle has zero area or a repeated vertex.
    DegenerateTriangle {
        /// Face index in the B-rep.
        face: usize,
    },
    /// The tolerance could not be met at [`MAX_SEGMENTS_PER_EDGE`].
    ToleranceNotMet {
        /// Requested tolerance, in millimetres.
        tolerance_mm: f64,
        /// Best sampled deviation reached, in millimetres.
        achieved_mm: f64,
        /// Subdivision count tried.
        segments: usize,
    },
    /// A mesh index did not fit `u32`.
    IndexOverflow {
        /// Face index in the B-rep.
        face: usize,
    },
    /// A shell mesh is not watertight or consistently oriented.
    NonWatertight {
        /// Shell index in the B-rep.
        shell: usize,
        /// Undirected edge endpoints (local vertex indices, ascending).
        edge: [usize; 2],
        /// Number of half-edges in the lower direction.
        forward: usize,
        /// Number of half-edges in the upper direction.
        reverse: usize,
    },
    /// A shell mesh encloses no positive volume (inside-out or flat).
    InvertedShell {
        /// Shell index in the B-rep.
        shell: usize,
        /// Computed signed volume in cubic millimetres.
        signed_volume_mm3: f64,
    },
}

impl std::fmt::Display for TessError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTolerance { tolerance_mm } => {
                write!(
                    formatter,
                    "chordal tolerance must be positive and finite: {tolerance_mm}"
                )
            }
            Self::Validation(source) => write!(formatter, "validate B-rep: {source}"),
            Self::EdgeEval { edge, source } => {
                write!(formatter, "evaluate B-rep edge {edge}: {source}")
            }
            Self::SurfaceEval { face, source } => {
                write!(formatter, "evaluate B-rep face {face}: {source}")
            }
            Self::NonFiniteCoordinate { face } => {
                write!(
                    formatter,
                    "tessellation of edge or face {face} produced a non-finite coordinate"
                )
            }
            Self::FaceLoopMapping { face } => {
                write!(
                    formatter,
                    "face {face} loop does not map onto its surface boundary"
                )
            }
            Self::PlanarTriangulation { face } => {
                write!(formatter, "could not triangulate planar face {face}")
            }
            Self::DegenerateTriangle { face } => {
                write!(formatter, "face {face} produced a degenerate triangle")
            }
            Self::ToleranceNotMet {
                tolerance_mm,
                achieved_mm,
                segments,
            } => write!(
                formatter,
                "chordal tolerance {tolerance_mm} mm not met at {segments} segments \
                 (sampled deviation {achieved_mm} mm)"
            ),
            Self::IndexOverflow { face } => {
                write!(formatter, "face {face} triangle index does not fit u32")
            }
            Self::NonWatertight {
                shell,
                edge,
                forward,
                reverse,
            } => write!(
                formatter,
                "shell {shell} is not watertight on edge [{}, {}]: \
                 forward={forward} reverse={reverse}",
                edge[0], edge[1]
            ),
            Self::InvertedShell {
                shell,
                signed_volume_mm3,
            } => write!(
                formatter,
                "shell {shell} is not outward oriented: signed volume {signed_volume_mm3} mm^3"
            ),
        }
    }
}

impl std::error::Error for TessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Validation(source) => Some(source),
            Self::EdgeEval { source, .. } | Self::SurfaceEval { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Tessellates a B-rep into watertight shell meshes at a chordal tolerance.
///
/// The B-rep is validated first; every shell is checked for exact edge-pair
/// closure and outward orientation before the result is returned.
///
/// # Errors
///
/// Returns [`TessError`] for an invalid tolerance, a B-rep validation failure,
/// an evaluation failure, a face loop that cannot be mapped to its surface,
/// an untriangulable planar face, a degenerate triangle, a tolerance that
/// cannot be met within [`MAX_SEGMENTS_PER_EDGE`], an index overflow, a
/// non-watertight shell mesh or a shell that is not outward oriented.
pub fn tessellate_brep(brep: &Brep, options: &TessOptions) -> Result<Tessellation, TessError> {
    let tolerance = options.chordal_tolerance_mm;
    if !tolerance.is_finite() || tolerance <= 0.0 {
        return Err(TessError::InvalidTolerance {
            tolerance_mm: tolerance,
        });
    }
    validate_brep(brep).map_err(TessError::Validation)?;

    let (segments, max_deviation) = choose_segments(brep, tolerance)?;
    let edges = sample_edges(brep, segments)?;

    let mut face_shell = vec![usize::MAX; brep.faces.len()];
    for (shell_index, shell) in brep.shells.iter().enumerate() {
        for &face in &shell.faces {
            if let Some(slot) = face_shell.get_mut(face) {
                *slot = shell_index;
            }
        }
    }

    let mut builders: Vec<ShellBuilder> = (0..brep.shells.len()).map(ShellBuilder::new).collect();

    for (face_index, face) in brep.faces.iter().enumerate() {
        let shell_index = face_shell.get(face_index).copied().unwrap_or(usize::MAX);
        let Some(builder) = builders.get_mut(shell_index) else {
            return Err(TessError::FaceLoopMapping { face: face_index });
        };
        tessellate_face(face_index, face, &edges, segments, builder)?;
    }

    let mut shells = Vec::with_capacity(builders.len());
    for builder in builders {
        let mesh = builder.finish();
        validate_shell_mesh(&mesh)?;
        shells.push(mesh);
    }

    Ok(Tessellation {
        segments_per_edge: segments,
        max_sampled_deviation_mm: max_deviation,
        chordal_tolerance_mm: tolerance,
        shells,
    })
}

fn f64_from_usize(value: usize, face: usize) -> Result<f64, TessError> {
    u32::try_from(value)
        .map(f64::from)
        .map_err(|_| TessError::IndexOverflow { face })
}

fn finite_point(point: [f64; 3], face: usize) -> Result<[f64; 3], TessError> {
    if point.iter().all(|value| value.is_finite()) {
        Ok(point)
    } else {
        Err(TessError::NonFiniteCoordinate { face })
    }
}

fn choose_segments(brep: &Brep, tolerance: f64) -> Result<(usize, f64), TessError> {
    let mut segments = MIN_SEGMENTS_PER_EDGE;
    loop {
        let deviation = estimate_max_deviation(brep, segments, tolerance)?;
        if deviation <= tolerance {
            return Ok((segments, deviation));
        }
        if segments >= MAX_SEGMENTS_PER_EDGE {
            return Err(TessError::ToleranceNotMet {
                tolerance_mm: tolerance,
                achieved_mm: deviation,
                segments,
            });
        }
        segments = (segments * 2).min(MAX_SEGMENTS_PER_EDGE);
    }
}

fn sample_edge(
    edge: &Edge,
    edge_index: usize,
    segments: usize,
) -> Result<Vec<[f64; 3]>, TessError> {
    let (low, high) = edge.curve.domain();
    let span = high - low;
    let count = f64_from_usize(segments, edge_index)?;
    let mut points = Vec::with_capacity(segments.saturating_add(1));
    for step in 0..=segments {
        let fraction = f64_from_usize(step, edge_index)? / count;
        let parameter = low + span * fraction;
        let point = eval_curve(&edge.curve, parameter).map_err(|source| TessError::EdgeEval {
            edge: edge_index,
            source,
        })?;
        if !point.iter().all(|value| value.is_finite()) {
            return Err(TessError::NonFiniteCoordinate { face: edge_index });
        }
        points.push(point);
    }
    Ok(points)
}

fn sample_edges(brep: &Brep, segments: usize) -> Result<Vec<Vec<[f64; 3]>>, TessError> {
    let mut sampled = Vec::with_capacity(brep.edges.len());
    for (index, edge) in brep.edges.iter().enumerate() {
        let mut points = sample_edge(edge, index, segments)?;
        // Endpoints are the stored vertex positions bitwise, so adjacent faces
        // share corners exactly even when evaluation rounds the final value.
        if let Some(vertex) = brep.vertices.get(edge.start)
            && let Some(first) = points.first_mut()
        {
            *first = vertex.point;
        }
        if let Some(vertex) = brep.vertices.get(edge.end)
            && let Some(last) = points.last_mut()
        {
            *last = vertex.point;
        }
        sampled.push(points);
    }
    Ok(sampled)
}

fn surface_parameters(
    surface: &BSplineSurface,
    grid: usize,
    face: usize,
) -> Result<(Vec<f64>, Vec<f64>), TessError> {
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let last = grid.saturating_sub(1);
    let denominator = f64_from_usize(last, face)?;
    let mut us = Vec::with_capacity(grid);
    let mut vs = Vec::with_capacity(grid);
    for index in 0..grid {
        let fraction = f64_from_usize(index, face)? / denominator;
        us.push(u0 + (u1 - u0) * fraction);
        vs.push(v0 + (v1 - v0) * fraction);
    }
    Ok((us, vs))
}

fn distance(left: [f64; 3], right: [f64; 3]) -> f64 {
    let dx = left[0] - right[0];
    let dy = left[1] - right[1];
    let dz = left[2] - right[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn midpoint(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [
        f64::midpoint(left[0], right[0]),
        f64::midpoint(left[1], right[1]),
        f64::midpoint(left[2], right[2]),
    ]
}

fn average3(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    [
        (a[0] + b[0] + c[0]) / 3.0,
        (a[1] + b[1] + c[1]) / 3.0,
        (a[2] + b[2] + c[2]) / 3.0,
    ]
}

fn estimate_edge_deviation(
    edge: &Edge,
    edge_index: usize,
    segments: usize,
    limit: f64,
    worst: &mut f64,
) -> Result<(), TessError> {
    let points = sample_edge(edge, edge_index, segments)?;
    let (low, high) = edge.curve.domain();
    let span = high - low;
    let segment_count = f64_from_usize(segments, edge_index)?;
    for index in 0..segments {
        let Some(&start) = points.get(index) else {
            continue;
        };
        let Some(&end) = points.get(index + 1) else {
            continue;
        };
        let mid_fraction = (f64_from_usize(index, edge_index)? + 0.5) / segment_count;
        let parameter = low + span * mid_fraction;
        let actual = eval_curve(&edge.curve, parameter).map_err(|source| TessError::EdgeEval {
            edge: edge_index,
            source,
        })?;
        let actual = finite_point(actual, edge_index)?;
        let deviation = distance(actual, midpoint(start, end));
        if deviation > *worst {
            *worst = deviation;
            if deviation > limit {
                // The tolerance is already missed at this segment count; a
                // finer count is tried next, so the exact maximum is not needed.
                return Ok(());
            }
        }
    }
    Ok(())
}

fn estimate_surface_deviation(
    face_index: usize,
    surface: &BSplineSurface,
    segments: usize,
    limit: f64,
    worst: &mut f64,
) -> Result<(), TessError> {
    let grid = segments.saturating_add(1);
    let (us, vs) = surface_parameters(surface, grid, face_index)?;
    let mut samples = vec![[0.0_f64; 3]; grid.saturating_mul(grid)];
    for (i, &u) in us.iter().enumerate() {
        for (j, &v) in vs.iter().enumerate() {
            let point = eval_surface(surface, u, v).map_err(|source| TessError::SurfaceEval {
                face: face_index,
                source,
            })?;
            let point = finite_point(point, face_index)?;
            if let Some(slot) = samples.get_mut(i * grid + j) {
                *slot = point;
            }
        }
    }
    for i in 0..segments {
        for j in 0..segments {
            let (Some(&p00), Some(&p10), Some(&p11), Some(&p01)) = (
                samples.get(i * grid + j),
                samples.get((i + 1) * grid + j),
                samples.get((i + 1) * grid + j + 1),
                samples.get(i * grid + j + 1),
            ) else {
                continue;
            };
            let (Some(&u0), Some(&u1), Some(&v0), Some(&v1)) =
                (us.get(i), us.get(i + 1), vs.get(j), vs.get(j + 1))
            else {
                continue;
            };
            let u_mid = f64::midpoint(u0, u1);
            let v_mid = f64::midpoint(v0, v1);
            let third = 1.0 / 3.0;
            let probes = [
                // Centroid of triangle (p00, p10, p11).
                (
                    [u0 + (u1 - u0) * (2.0 * third), v0 + (v1 - v0) * third],
                    average3(p00, p10, p11),
                ),
                // Centroid of triangle (p00, p11, p01).
                (
                    [u0 + (u1 - u0) * third, v0 + (v1 - v0) * (2.0 * third)],
                    average3(p00, p11, p01),
                ),
                // Midpoints of the four boundary chords of the cell.
                ([u_mid, v0], midpoint(p00, p10)),
                ([u_mid, v1], midpoint(p01, p11)),
                ([u0, v_mid], midpoint(p00, p01)),
                ([u1, v_mid], midpoint(p10, p11)),
            ];
            for (parameter, linear) in probes {
                let actual =
                    eval_surface(surface, parameter[0], parameter[1]).map_err(|source| {
                        TessError::SurfaceEval {
                            face: face_index,
                            source,
                        }
                    })?;
                let actual = finite_point(actual, face_index)?;
                let deviation = distance(actual, linear);
                if deviation > *worst {
                    *worst = deviation;
                    if deviation > limit {
                        return Ok(());
                    }
                }
            }
        }
    }
    Ok(())
}

fn estimate_max_deviation(brep: &Brep, segments: usize, limit: f64) -> Result<f64, TessError> {
    let mut worst = 0.0_f64;
    for (edge_index, edge) in brep.edges.iter().enumerate() {
        estimate_edge_deviation(edge, edge_index, segments, limit, &mut worst)?;
        if worst > limit {
            return Ok(worst);
        }
    }
    for (face_index, face) in brep.faces.iter().enumerate() {
        if let FaceGeometry::BSpline(surface) = &face.geometry {
            estimate_surface_deviation(face_index, surface, segments, limit, &mut worst)?;
            if worst > limit {
                return Ok(worst);
            }
        }
    }
    Ok(worst)
}

fn same_point(left: [f64; 3], right: [f64; 3], tolerance: f64) -> bool {
    distance(left, right) <= tolerance
}

fn point_scale(points: &[[f64; 3]]) -> f64 {
    points
        .iter()
        .flat_map(|point| point.iter())
        .fold(1.0_f64, |scale, value| scale.max(value.abs()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SurfaceSide {
    VLow,
    VHigh,
    ULow,
    UHigh,
}

struct BoundaryMaps {
    /// Samples along `v = v0` (and `v = v1`), indexed by `u` sample.
    row0: Vec<[f64; 3]>,
    row1: Vec<[f64; 3]>,
    /// Samples along `u = u0` (and `u = u1`), indexed by `v` sample.
    col0: Vec<[f64; 3]>,
    col1: Vec<[f64; 3]>,
    seen: [bool; 4],
}

fn side_slot(side: SurfaceSide) -> usize {
    match side {
        SurfaceSide::VLow => 0,
        SurfaceSide::VHigh => 1,
        SurfaceSide::ULow => 2,
        SurfaceSide::UHigh => 3,
    }
}

fn classify_side(
    corners: [[f64; 3]; 4],
    first: [f64; 3],
    last: [f64; 3],
    tolerance: f64,
) -> Option<(SurfaceSide, bool)> {
    // Corner order: 0 = (u0, v0), 1 = (u1, v0), 2 = (u0, v1), 3 = (u1, v1).
    // Natural surface-boundary directions:
    //   VLow  (v = v0): corner 0 -> corner 1
    //   VHigh (v = v1): corner 2 -> corner 3
    //   ULow  (u = u0): corner 0 -> corner 2
    //   UHigh (u = u1): corner 1 -> corner 3
    let definitions = [
        (SurfaceSide::VLow, 0, 1),
        (SurfaceSide::VHigh, 2, 3),
        (SurfaceSide::ULow, 0, 2),
        (SurfaceSide::UHigh, 1, 3),
    ];
    for (side, start, end) in definitions {
        let natural_start = corners[start];
        let natural_end = corners[end];
        if same_point(first, natural_start, tolerance) && same_point(last, natural_end, tolerance) {
            return Some((side, true));
        }
        if same_point(first, natural_end, tolerance) && same_point(last, natural_start, tolerance) {
            return Some((side, false));
        }
    }
    None
}

fn boundary_maps(
    face_index: usize,
    surface: &BSplineSurface,
    face: &Face,
    edges: &[Vec<[f64; 3]>],
    segments: usize,
) -> Result<BoundaryMaps, TessError> {
    if face.outer.len() != 4 {
        return Err(TessError::FaceLoopMapping { face: face_index });
    }
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let mut corners = [[0.0_f64; 3]; 4];
    for (slot, (u, v)) in [u0, u1, u0, u1]
        .into_iter()
        .zip([v0, v0, v1, v1])
        .enumerate()
    {
        let point = eval_surface(surface, u, v).map_err(|source| TessError::SurfaceEval {
            face: face_index,
            source,
        })?;
        let Some(target) = corners.get_mut(slot) else {
            return Err(TessError::FaceLoopMapping { face: face_index });
        };
        *target = finite_point(point, face_index)?;
    }
    let tolerance = CORNER_TOLERANCE_FACTOR * point_scale(&corners);

    let mut maps = BoundaryMaps {
        row0: vec![[0.0; 3]; segments + 1],
        row1: vec![[0.0; 3]; segments + 1],
        col0: vec![[0.0; 3]; segments + 1],
        col1: vec![[0.0; 3]; segments + 1],
        seen: [false; 4],
    };

    for used in &face.outer {
        let Some(samples) = edges.get(used.edge) else {
            return Err(TessError::FaceLoopMapping { face: face_index });
        };
        if samples.len() != segments + 1 {
            return Err(TessError::FaceLoopMapping { face: face_index });
        }
        let (Some(&first), Some(&last)) = (samples.first(), samples.last()) else {
            return Err(TessError::FaceLoopMapping { face: face_index });
        };
        let (start_point, end_point) = if used.forward {
            (first, last)
        } else {
            (last, first)
        };
        let Some((side, natural)) = classify_side(corners, start_point, end_point, tolerance)
        else {
            return Err(TessError::FaceLoopMapping { face: face_index });
        };
        let slot = side_slot(side);
        if let Some(seen) = maps.seen.get_mut(slot) {
            if *seen {
                return Err(TessError::FaceLoopMapping { face: face_index });
            }
            *seen = true;
        }
        let target = match side {
            SurfaceSide::VLow => &mut maps.row0,
            SurfaceSide::VHigh => &mut maps.row1,
            SurfaceSide::ULow => &mut maps.col0,
            SurfaceSide::UHigh => &mut maps.col1,
        };
        for (position, slot_point) in target.iter_mut().enumerate() {
            let source_index = if used.forward == natural {
                position
            } else {
                segments - position
            };
            let Some(&point) = samples.get(source_index) else {
                return Err(TessError::FaceLoopMapping { face: face_index });
            };
            *slot_point = point;
        }
    }
    if !maps.seen.iter().all(|seen| *seen) {
        return Err(TessError::FaceLoopMapping { face: face_index });
    }
    if !same_point(maps.row0[0], maps.col0[0], tolerance)
        || !same_point(maps.row0[segments], maps.col1[0], tolerance)
        || !same_point(maps.row1[0], maps.col0[segments], tolerance)
        || !same_point(maps.row1[segments], maps.col1[segments], tolerance)
    {
        return Err(TessError::FaceLoopMapping { face: face_index });
    }
    Ok(maps)
}

struct ShellBuilder {
    shell: usize,
    vertices: Vec<[f64; 3]>,
    lookup: BTreeMap<[u64; 3], u32>,
    triangles: Vec<[u32; 3]>,
}

impl ShellBuilder {
    fn new(shell: usize) -> Self {
        Self {
            shell,
            vertices: Vec::new(),
            lookup: BTreeMap::new(),
            triangles: Vec::new(),
        }
    }

    fn intern(&mut self, point: [f64; 3], face: usize) -> Result<u32, TessError> {
        let key = [
            normalize_bits(point[0]),
            normalize_bits(point[1]),
            normalize_bits(point[2]),
        ];
        if let Some(&index) = self.lookup.get(&key) {
            return Ok(index);
        }
        let index =
            u32::try_from(self.vertices.len()).map_err(|_| TessError::IndexOverflow { face })?;
        self.vertices.push(point);
        self.lookup.insert(key, index);
        Ok(index)
    }

    fn push_triangle(&mut self, triangle: [u32; 3], face: usize) -> Result<(), TessError> {
        let [a, b, c] = triangle;
        if a == b || b == c || a == c {
            return Err(TessError::DegenerateTriangle { face });
        }
        let (Some(&pa), Some(&pb), Some(&pc)) = (
            self.vertices.get(a as usize),
            self.vertices.get(b as usize),
            self.vertices.get(c as usize),
        ) else {
            return Err(TessError::IndexOverflow { face });
        };
        let normal = cross(sub(pb, pa), sub(pc, pa));
        let area_squared = dot(normal, normal);
        if !area_squared.is_finite() || area_squared <= 0.0 {
            return Err(TessError::DegenerateTriangle { face });
        }
        self.triangles.push([a, b, c]);
        Ok(())
    }

    fn finish(self) -> ShellMesh {
        ShellMesh {
            shell: self.shell,
            vertices: self.vertices,
            triangles: self.triangles,
        }
    }
}

fn normalize_bits(value: f64) -> u64 {
    if value == 0.0 {
        0.0_f64.to_bits()
    } else {
        value.to_bits()
    }
}

fn tessellate_face(
    face_index: usize,
    face: &Face,
    edges: &[Vec<[f64; 3]>],
    segments: usize,
    builder: &mut ShellBuilder,
) -> Result<(), TessError> {
    match &face.geometry {
        FaceGeometry::BSpline(surface) => {
            tessellate_spline_face(face_index, surface, face, edges, segments, builder)
        }
        FaceGeometry::Plane(plane) => {
            tessellate_planar_face(face_index, face, plane, edges, segments, builder)
        }
    }
}

fn tessellate_spline_face(
    face_index: usize,
    surface: &BSplineSurface,
    face: &Face,
    edges: &[Vec<[f64; 3]>],
    segments: usize,
    builder: &mut ShellBuilder,
) -> Result<(), TessError> {
    if !face.inner.is_empty() {
        return Err(TessError::FaceLoopMapping { face: face_index });
    }
    let maps = boundary_maps(face_index, surface, face, edges, segments)?;
    let grid = segments + 1;
    let (us, vs) = surface_parameters(surface, grid, face_index)?;
    let total = grid
        .checked_mul(grid)
        .ok_or(TessError::IndexOverflow { face: face_index })?;
    let mut grid_indices = vec![0_u32; total];
    for i in 0..grid {
        for j in 0..grid {
            let point = if j == 0 {
                maps.row0[i]
            } else if j == segments {
                maps.row1[i]
            } else if i == 0 {
                maps.col0[j]
            } else if i == segments {
                maps.col1[j]
            } else {
                let (Some(&u), Some(&v)) = (us.get(i), vs.get(j)) else {
                    return Err(TessError::FaceLoopMapping { face: face_index });
                };
                let point =
                    eval_surface(surface, u, v).map_err(|source| TessError::SurfaceEval {
                        face: face_index,
                        source,
                    })?;
                finite_point(point, face_index)?
            };
            let index = builder.intern(point, face_index)?;
            if let Some(slot) = grid_indices.get_mut(i * grid + j) {
                *slot = index;
            }
        }
    }

    for i in 0..segments {
        for j in 0..segments {
            let a = grid_indices[i * grid + j];
            let b = grid_indices[(i + 1) * grid + j];
            let c = grid_indices[(i + 1) * grid + j + 1];
            let d = grid_indices[i * grid + j + 1];
            let (t1, t2) = if face.same_sense {
                ([a, b, c], [a, c, d])
            } else {
                ([a, c, b], [a, d, c])
            };
            builder.push_triangle(t1, face_index)?;
            builder.push_triangle(t2, face_index)?;
        }
    }
    Ok(())
}

fn loop_points(
    uses: &[EdgeUse],
    edges: &[Vec<[f64; 3]>],
    segments: usize,
    face_index: usize,
) -> Result<Vec<[f64; 3]>, TessError> {
    let mut points = Vec::new();
    for used in uses {
        let Some(samples) = edges.get(used.edge) else {
            return Err(TessError::FaceLoopMapping { face: face_index });
        };
        if samples.len() != segments + 1 {
            return Err(TessError::FaceLoopMapping { face: face_index });
        }
        if used.forward {
            points.extend(samples.iter().take(segments).copied());
        } else {
            for index in (1..=segments).rev() {
                let Some(&point) = samples.get(index) else {
                    return Err(TessError::FaceLoopMapping { face: face_index });
                };
                points.push(point);
            }
        }
    }
    if points.len() < 3 {
        return Err(TessError::PlanarTriangulation { face: face_index });
    }
    Ok(points)
}

fn signed_area_2d(points: &[[f64; 2]]) -> f64 {
    let count = points.len();
    let mut sum = 0.0_f64;
    for index in 0..count {
        let Some(&current) = points.get(index) else {
            continue;
        };
        let next = (index + 1) % count;
        let Some(&following) = points.get(next) else {
            continue;
        };
        sum += current[0] * following[1] - following[0] * current[1];
    }
    0.5 * sum
}

fn ensure_orientation(points: &mut [[f64; 3]], projected: &mut [[f64; 2]], positive: bool) {
    let area = signed_area_2d(projected);
    if (area > 0.0) != positive {
        points.reverse();
        projected.reverse();
    }
}

struct PlanarLoop {
    points_3d: Vec<[f64; 3]>,
    points_2d: Vec<[f64; 2]>,
}

fn tessellate_planar_face(
    face_index: usize,
    face: &Face,
    plane: &Plane,
    edges: &[Vec<[f64; 3]>],
    segments: usize,
    builder: &mut ShellBuilder,
) -> Result<(), TessError> {
    let outward = if face.same_sense {
        plane.normal
    } else {
        [-plane.normal[0], -plane.normal[1], -plane.normal[2]]
    };
    let axes = projection_axes(outward);
    let outer_points = loop_points(&face.outer, edges, segments, face_index)?;
    let mut outer_2d = project_points(&outer_points, axes);
    let mut outer_3d = outer_points;
    ensure_orientation(&mut outer_3d, &mut outer_2d, true);
    let mut loops = vec![PlanarLoop {
        points_3d: outer_3d,
        points_2d: outer_2d,
    }];
    for inner in &face.inner {
        let points = loop_points(inner, edges, segments, face_index)?;
        let mut projected = project_points(&points, axes);
        let mut points_3d = points;
        ensure_orientation(&mut points_3d, &mut projected, false);
        loops.push(PlanarLoop {
            points_3d,
            points_2d: projected,
        });
    }
    let triangles =
        triangulate_loops(&loops).ok_or(TessError::PlanarTriangulation { face: face_index })?;
    let mut flat_3d: Vec<[f64; 3]> = Vec::new();
    for loop_data in &loops {
        flat_3d.extend_from_slice(&loop_data.points_3d);
    }
    let scale = flat_3d
        .iter()
        .flat_map(|point| point.iter())
        .fold(1.0_f64, |value, coordinate| value.max(coordinate.abs()));
    let area_epsilon = AREA_EPSILON_FACTOR * scale * scale;
    for triangle in triangles {
        let [i0, i1, i2] = triangle;
        let (Some(&p0), Some(&p1), Some(&p2)) = (flat_3d.get(i0), flat_3d.get(i1), flat_3d.get(i2))
        else {
            return Err(TessError::PlanarTriangulation { face: face_index });
        };
        let normal = cross(sub(p1, p0), sub(p2, p0));
        if length(normal) <= area_epsilon {
            return Err(TessError::DegenerateTriangle { face: face_index });
        }
        let ordered = if dot(normal, outward) < 0.0 {
            [p0, p2, p1]
        } else {
            [p0, p1, p2]
        };
        let a = builder.intern(ordered[0], face_index)?;
        let b = builder.intern(ordered[1], face_index)?;
        let c = builder.intern(ordered[2], face_index)?;
        builder.push_triangle([a, b, c], face_index)?;
    }
    Ok(())
}

fn sub(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

fn cross(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [
        left[1] * right[2] - left[2] * right[1],
        left[2] * right[0] - left[0] * right[2],
        left[0] * right[1] - left[1] * right[0],
    ]
}

fn dot(left: [f64; 3], right: [f64; 3]) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

fn length(vector: [f64; 3]) -> f64 {
    dot(vector, vector).sqrt()
}

fn cross_2d(origin: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - origin[0]) * (b[1] - origin[1]) - (a[1] - origin[1]) * (b[0] - origin[0])
}

fn same_2d(left: [f64; 2], right: [f64; 2]) -> bool {
    left[0].to_bits() == right[0].to_bits() && left[1].to_bits() == right[1].to_bits()
}

fn point_in_polygon_2d(point: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    let count = polygon.len();
    let mut inside = false;
    for index in 0..count {
        let Some(&current) = polygon.get(index) else {
            continue;
        };
        let next = (index + 1) % count;
        let Some(&following) = polygon.get(next) else {
            continue;
        };
        let crosses = (current[1] > point[1]) != (following[1] > point[1]);
        if crosses {
            let denominator = following[1] - current[1];
            if denominator == 0.0 {
                continue;
            }
            let crossing_x =
                current[0] + (point[1] - current[1]) * (following[0] - current[0]) / denominator;
            if point[0] < crossing_x {
                inside = !inside;
            }
        }
    }
    inside
}

fn sub2(left: [f64; 2], right: [f64; 2]) -> [f64; 2] {
    [left[0] - right[0], left[1] - right[1]]
}

fn dot2(left: [f64; 2], right: [f64; 2]) -> f64 {
    left[0] * right[0] + left[1] * right[1]
}

fn point_on_segment_2d(point: [f64; 2], a: [f64; 2], b: [f64; 2], epsilon: f64) -> bool {
    let cross = cross_2d(a, b, point);
    !(cross.abs() > epsilon || dot2(sub2(a, point), sub2(b, point)) > epsilon * epsilon)
}

fn segments_intersect_2d(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], epsilon: f64) -> bool {
    let o1 = cross_2d(a, b, c);
    let o2 = cross_2d(a, b, d);
    let o3 = cross_2d(c, d, a);
    let o4 = cross_2d(c, d, b);
    let straddle = |left: f64, right: f64| {
        (left > epsilon && right < -epsilon) || (left < -epsilon && right > epsilon)
    };
    if straddle(o1, o2) && straddle(o3, o4) {
        return true;
    }
    if o1.abs() <= epsilon && point_on_segment_2d(c, a, b, epsilon) {
        return true;
    }
    if o2.abs() <= epsilon && point_on_segment_2d(d, a, b, epsilon) {
        return true;
    }
    if o3.abs() <= epsilon && point_on_segment_2d(a, c, d, epsilon) {
        return true;
    }
    if o4.abs() <= epsilon && point_on_segment_2d(b, c, d, epsilon) {
        return true;
    }
    false
}

/// Triangulates an outer loop with zero or more holes (positive outer area,
/// negative hole areas). Holes are bridged to the current merged polygon one
/// at a time; the resulting weakly simple polygon is ear-clipped.
fn triangulate_loops(loops: &[PlanarLoop]) -> Option<Vec<[usize; 3]>> {
    let outer = loops.first()?;
    let outer_count = outer.points_2d.len();
    if outer_count < 3 {
        return None;
    }
    let mut flat_2d: Vec<[f64; 2]> = Vec::new();
    let mut offsets = Vec::with_capacity(loops.len());
    for loop_data in loops {
        if loop_data.points_2d.len() < 3 {
            return None;
        }
        offsets.push(flat_2d.len());
        flat_2d.extend_from_slice(&loop_data.points_2d);
    }
    let scale = flat_2d
        .iter()
        .flat_map(|point| point.iter())
        .fold(1.0_f64, |value, coordinate| value.max(coordinate.abs()));
    let epsilon = AREA_EPSILON_FACTOR * scale * scale;

    let mut poly: Vec<usize> = (0..outer_count).collect();
    for hole_index in 1..loops.len() {
        let hole_offset = *offsets.get(hole_index)?;
        let hole_count = loops.get(hole_index)?.points_2d.len();
        let mut h_pos = 0_usize;
        for position in 1..hole_count {
            let current = *flat_2d.get(hole_offset + position)?;
            let best = *flat_2d.get(hole_offset + h_pos)?;
            let order = current[0]
                .total_cmp(&best[0])
                .then_with(|| current[1].total_cmp(&best[1]));
            if order.is_gt() {
                h_pos = position;
            }
        }
        let h_index = hole_offset + h_pos;
        let h_point = *flat_2d.get(h_index)?;
        let mut candidates: Vec<(usize, f64)> = Vec::new();
        for (position, &candidate) in poly.iter().enumerate() {
            let point = *flat_2d.get(candidate)?;
            let dx = point[0] - h_point[0];
            let dy = point[1] - h_point[1];
            let squared = dx * dx + dy * dy;
            if squared > 0.0 && !same_2d(point, h_point) {
                candidates.push((position, squared));
            }
        }
        candidates.sort_by(|left, right| {
            left.1
                .total_cmp(&right.1)
                .then_with(|| left.0.cmp(&right.0))
        });
        let mut chosen: Option<usize> = None;
        for (position, _) in candidates {
            let candidate = *poly.get(position)?;
            let p_point = *flat_2d.get(candidate)?;
            if bridge_visible(h_point, p_point, &poly, loops, &offsets, &flat_2d, epsilon) {
                chosen = Some(position);
                break;
            }
        }
        let position = chosen?;
        let candidate = *poly.get(position)?;
        let mut hole_cycle = Vec::with_capacity(hole_count);
        for step in 0..hole_count {
            hole_cycle.push(hole_offset + (h_pos + step) % hole_count);
        }
        let mut next_poly = Vec::with_capacity(poly.len() + hole_count + 2);
        next_poly.extend_from_slice(poly.get(..=position)?);
        next_poly.extend_from_slice(&hole_cycle);
        next_poly.push(h_index);
        next_poly.push(candidate);
        next_poly.extend_from_slice(poly.get(position + 1..)?);
        poly = next_poly;
    }

    ear_clip(&poly, &flat_2d, epsilon)
}

fn bridge_visible(
    h_point: [f64; 2],
    p_point: [f64; 2],
    poly: &[usize],
    loops: &[PlanarLoop],
    offsets: &[usize],
    flat_2d: &[[f64; 2]],
    epsilon: f64,
) -> bool {
    // The bridge must not cross any edge of the current merged polygon, nor
    // any edge of a hole that has not been merged yet. Edges sharing an
    // endpoint with the bridge are skipped by coordinate.
    let blocked = |a: [f64; 2], b: [f64; 2]| -> bool {
        if same_2d(a, h_point) || same_2d(b, h_point) || same_2d(a, p_point) || same_2d(b, p_point)
        {
            return false;
        }
        segments_intersect_2d(h_point, p_point, a, b, epsilon)
    };
    for index in 0..poly.len() {
        let next = (index + 1) % poly.len();
        let (Some(&vertex), Some(&next_vertex)) = (poly.get(index), poly.get(next)) else {
            return false;
        };
        let (Some(&a), Some(&b)) = (flat_2d.get(vertex), flat_2d.get(next_vertex)) else {
            return false;
        };
        if blocked(a, b) {
            return false;
        }
    }
    for (loop_index, loop_data) in loops.iter().enumerate().skip(1) {
        // A hole already merged into `poly` is covered by the polygon edges.
        if hole_is_merged(loop_index, offsets, poly) {
            continue;
        }
        let Some(&offset) = offsets.get(loop_index) else {
            return false;
        };
        let count = loop_data.points_2d.len();
        for edge in 0..count {
            let next = (edge + 1) % count;
            let (Some(&a), Some(&b)) = (flat_2d.get(offset + edge), flat_2d.get(offset + next))
            else {
                return false;
            };
            if blocked(a, b) {
                return false;
            }
        }
    }
    let mid = [
        f64::midpoint(h_point[0], p_point[0]),
        f64::midpoint(h_point[1], p_point[1]),
    ];
    let Some(outer) = loops.first() else {
        return false;
    };
    if !point_in_polygon_2d(mid, &outer.points_2d) {
        return false;
    }
    for hole in loops.iter().skip(1) {
        if point_in_polygon_2d(mid, &hole.points_2d) {
            return false;
        }
    }
    true
}

fn hole_is_merged(loop_index: usize, offsets: &[usize], poly: &[usize]) -> bool {
    let Some(&offset) = offsets.get(loop_index) else {
        return false;
    };
    poly.contains(&offset)
}

fn point_in_triangle_or_edge(
    point: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    epsilon: f64,
) -> bool {
    let s1 = cross_2d(a, b, point);
    let s2 = cross_2d(b, c, point);
    let s3 = cross_2d(c, a, point);
    s1 >= -epsilon && s2 >= -epsilon && s3 >= -epsilon
}

fn degenerate_triangle(a: [f64; 2], b: [f64; 2], c: [f64; 2], epsilon: f64) -> bool {
    cross_2d(a, b, c).abs() <= epsilon || same_2d(a, b) || same_2d(b, c) || same_2d(a, c)
}

fn ear_clip(poly: &[usize], points: &[[f64; 2]], epsilon: f64) -> Option<Vec<[usize; 3]>> {
    let mut remaining: Vec<usize> = poly.to_vec();
    let mut triangles = Vec::new();
    let mut guard = 0_usize;
    let limit = remaining
        .len()
        .saturating_mul(remaining.len())
        .saturating_add(16);
    while remaining.len() > 3 {
        guard += 1;
        if guard > limit {
            return None;
        }
        let count = remaining.len();
        let mut clipped = false;
        for position in 0..count {
            let prev_pos = (position + count - 1) % count;
            let next_pos = (position + 1) % count;
            let (Some(&prev), Some(&curr), Some(&next_tri)) = (
                remaining.get(prev_pos),
                remaining.get(position),
                remaining.get(next_pos),
            ) else {
                return None;
            };
            if prev == curr || curr == next_tri || prev == next_tri {
                // Duplicate bridge vertex: drop the redundant copy.
                remaining.remove(position);
                clipped = true;
                break;
            }
            let (Some(&a), Some(&b), Some(&c)) =
                (points.get(prev), points.get(curr), points.get(next_tri))
            else {
                return None;
            };
            if degenerate_triangle(a, b, c, epsilon) || cross_2d(a, b, c) <= epsilon {
                continue;
            }
            let mut contains = false;
            for (other_pos, &other) in remaining.iter().enumerate() {
                if other_pos == prev_pos || other_pos == position || other_pos == next_pos {
                    continue;
                }
                if other == prev || other == curr || other == next_tri {
                    continue;
                }
                let &p = points.get(other)?;
                if same_2d(p, a) || same_2d(p, b) || same_2d(p, c) {
                    continue;
                }
                if point_in_triangle_or_edge(p, a, b, c, epsilon) {
                    contains = true;
                    break;
                }
            }
            if contains {
                continue;
            }
            triangles.push([prev, curr, next_tri]);
            remaining.remove(position);
            clipped = true;
            break;
        }
        if !clipped {
            return None;
        }
    }
    if remaining.len() == 3 {
        let (Some(&a_idx), Some(&b_idx), Some(&c_idx)) =
            (remaining.first(), remaining.get(1), remaining.get(2))
        else {
            return None;
        };
        let (Some(&a), Some(&b), Some(&c)) =
            (points.get(a_idx), points.get(b_idx), points.get(c_idx))
        else {
            return None;
        };
        if degenerate_triangle(a, b, c, epsilon) || cross_2d(a, b, c) <= epsilon {
            return None;
        }
        triangles.push([a_idx, b_idx, c_idx]);
        Some(triangles)
    } else if remaining.is_empty() {
        Some(triangles)
    } else {
        None
    }
}

fn shell_signed_volume(mesh: &ShellMesh) -> f64 {
    let mut sum = 0.0_f64;
    for triangle in &mesh.triangles {
        let (Some(&pa), Some(&pb), Some(&pc)) = (
            mesh.vertices.get(triangle[0] as usize),
            mesh.vertices.get(triangle[1] as usize),
            mesh.vertices.get(triangle[2] as usize),
        ) else {
            continue;
        };
        sum += dot(pa, cross(pb, pc));
    }
    sum / 6.0
}

fn validate_shell_mesh(mesh: &ShellMesh) -> Result<(), TessError> {
    if mesh.triangles.is_empty() {
        return Err(TessError::InvertedShell {
            shell: mesh.shell,
            signed_volume_mm3: 0.0,
        });
    }
    let mut edges: BTreeMap<(u32, u32), (usize, usize)> = BTreeMap::new();
    for triangle in &mesh.triangles {
        let [a, b, c] = *triangle;
        if a == b || b == c || a == c {
            return Err(TessError::DegenerateTriangle { face: mesh.shell });
        }
        for (from, to) in [(a, b), (b, c), (c, a)] {
            let key = if from < to { (from, to) } else { (to, from) };
            let entry = edges.entry(key).or_insert((0, 0));
            if from < to {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
        }
    }
    for ((low, high), (forward, reverse)) in edges {
        if forward != 1 || reverse != 1 {
            return Err(TessError::NonWatertight {
                shell: mesh.shell,
                edge: [
                    usize::try_from(low).unwrap_or(usize::MAX),
                    usize::try_from(high).unwrap_or(usize::MAX),
                ],
                forward,
                reverse,
            });
        }
    }
    let volume = shell_signed_volume(mesh);
    if !volume.is_finite() || volume <= 0.0 {
        return Err(TessError::InvertedShell {
            shell: mesh.shell,
            signed_volume_mm3: volume,
        });
    }
    Ok(())
}
