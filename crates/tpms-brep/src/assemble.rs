// SPDX-License-Identifier: Apache-2.0

//! Canonical skin assembly and global same-resolution fitting (D-026).

use std::collections::BTreeMap;
use std::sync::Arc;

use tpms_fit::{
    BSplineCurve, BSplineSurface, FitError, FitOpts, PatchEdges, estimate_patch_error,
    fit_curve_fixed_knots, fit_patch,
};
use tpms_trace::{
    DEFAULT_PATCH_RESOLUTION, Layout, LayoutFace, Polyline, QuadFace, SampleGrid, SplitLayout,
    SurfaceSpec, validate_layout,
};

use crate::brep::{
    Brep, Edge, EdgeClass, EdgeUse, Face, FaceGeometry, Half, Shell, SkinAssembly, SkinSide,
    Vertex, VertexClass,
};
use crate::validate::BrepError;

const MAX_FIT_DEGREE: usize = 5;
const ENDPOINT_TOLERANCE_FACTOR: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum VertexKey {
    FaceCentre { face: usize },
    EdgeMidpoint { edge: usize, shift: [i32; 3] },
    LayoutVertex { vertex: usize, shift: [i32; 3] },
}

impl VertexKey {
    fn class(self) -> VertexClass {
        match self {
            Self::FaceCentre { face } => VertexClass::FaceCentre { face },
            Self::EdgeMidpoint { edge, .. } => VertexClass::EdgeMidpoint { edge },
            Self::LayoutVertex { vertex, .. } => VertexClass::LayoutVertex { vertex },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum EdgeKey {
    Interior {
        face: usize,
        side: usize,
    },
    BoundaryHalf {
        edge: usize,
        half: Half,
        shift: [i32; 3],
    },
}

impl EdgeKey {
    fn class(self) -> EdgeClass {
        match self {
            Self::Interior { face, side } => EdgeClass::Interior { face, side },
            Self::BoundaryHalf { edge, half, .. } => EdgeClass::BoundaryHalf { edge, half },
        }
    }
}

#[derive(Debug, Clone)]
struct StoredEdge {
    points: Vec<[f64; 3]>,
    lengths: Vec<f64>,
    endpoint_shift: [i32; 3],
    midpoint: [f64; 3],
}

#[derive(Debug, Clone)]
struct CanonicalEdge {
    start: usize,
    end: usize,
    polyline: Polyline,
    class: EdgeClass,
}

#[derive(Debug, Clone)]
struct CanonicalQuad {
    face: usize,
    side: usize,
    corners: [usize; 4],
    c0: usize,
    c1: usize,
    d0: usize,
    d1: usize,
}

#[derive(Debug, Clone)]
struct FaceDarts {
    edge_indices: Vec<usize>,
    shifts: Vec<[i32; 3]>,
    end_keys: Vec<VertexKey>,
    tau: [i32; 3],
}

#[derive(Debug, Default)]
struct SplitScan {
    used_interior: Vec<bool>,
    used_quads: Vec<bool>,
    interior_samples: Option<usize>,
    half_samples: Option<usize>,
}

struct GlobalFit {
    control_points: usize,
    edges: Vec<BSplineCurve>,
    surfaces: Vec<BSplineSurface>,
    max_error: f64,
}

struct CandidateFit {
    edges: Vec<BSplineCurve>,
    surfaces: Vec<BSplineSurface>,
    worst_error: f64,
    worst_face: usize,
}

struct Builder<'a> {
    layout: &'a Layout,
    split: &'a SplitLayout,
    period: [f64; 3],
    tau: Vec<[i32; 3]>,
    stored_edges: Vec<StoredEdge>,
    half_samples: usize,
    vertices: Vec<Vertex>,
    vertex_map: BTreeMap<VertexKey, usize>,
    vertex_classes: Vec<VertexClass>,
    edges: Vec<CanonicalEdge>,
    edge_map: BTreeMap<EdgeKey, usize>,
}

impl Builder<'_> {
    fn vertex_point(&self, vertex: usize) -> Result<[f64; 3], BrepError> {
        self.vertices
            .get(vertex)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch)
    }

    fn intern_vertex(&mut self, key: VertexKey, point: [f64; 3]) -> Result<usize, BrepError> {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return Err(BrepError::TopologyMismatch);
        }
        if let Some(&id) = self.vertex_map.get(&key) {
            return Ok(id);
        }
        let id = self.vertices.len();
        self.vertices.push(Vertex { point });
        self.vertex_classes.push(key.class());
        self.vertex_map.insert(key, id);
        Ok(id)
    }

    fn midpoint_id(&mut self, edge: usize, shift: [i32; 3]) -> Result<usize, BrepError> {
        let key = VertexKey::EdgeMidpoint { edge, shift };
        if let Some(&id) = self.vertex_map.get(&key) {
            return Ok(id);
        }
        let midpoint = self
            .stored_edges
            .get(edge)
            .map(|stored| stored.midpoint)
            .ok_or(BrepError::TopologyMismatch)?;
        let point =
            shifted_point(midpoint, shift, self.period).ok_or(BrepError::LatticeOverflow)?;
        self.intern_vertex(key, point)
    }

    fn layout_vertex_id(&mut self, vertex: usize, shift: [i32; 3]) -> Result<usize, BrepError> {
        let key = VertexKey::LayoutVertex { vertex, shift };
        if let Some(&id) = self.vertex_map.get(&key) {
            return Ok(id);
        }
        let base = self
            .layout
            .vertices
            .get(vertex)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch)?;
        let point = shifted_point(base, shift, self.period).ok_or(BrepError::LatticeOverflow)?;
        self.intern_vertex(key, point)
    }

    fn intern_edge(
        &mut self,
        key: EdgeKey,
        start: usize,
        end: usize,
        points: Vec<[f64; 3]>,
    ) -> Result<usize, BrepError> {
        if let Some(&id) = self.edge_map.get(&key) {
            let existing = self.edges.get(id).ok_or(BrepError::TopologyMismatch)?;
            if existing.start != start || existing.end != end {
                return Err(BrepError::TopologyMismatch);
            }
            return Ok(id);
        }
        let start_point = self.vertex_point(start)?;
        let end_point = self.vertex_point(end)?;
        let first = points.first().copied().ok_or(BrepError::TopologyMismatch)?;
        let last = points.last().copied().ok_or(BrepError::TopologyMismatch)?;
        if !same_bits(first, start_point) || !same_bits(last, end_point) {
            return Err(BrepError::TopologyMismatch);
        }
        let polyline = polyline_from_points(points).ok_or(BrepError::TopologyMismatch)?;
        let id = self.edges.len();
        self.edges.push(CanonicalEdge {
            start,
            end,
            polyline,
            class: key.class(),
        });
        self.edge_map.insert(key, id);
        Ok(id)
    }

    fn half_edge_id(
        &mut self,
        edge: usize,
        half: Half,
        shift: [i32; 3],
    ) -> Result<usize, BrepError> {
        let key = EdgeKey::BoundaryHalf { edge, half, shift };
        if let Some(&id) = self.edge_map.get(&key) {
            return Ok(id);
        }
        let midpoint = self.midpoint_id(edge, shift)?;
        let stored = self
            .stored_edges
            .get(edge)
            .cloned()
            .ok_or(BrepError::TopologyMismatch)?;
        let layout_edge = self
            .layout
            .edges
            .get(edge)
            .ok_or(BrepError::TopologyMismatch)?;
        let (end_vertex, end_shift) = match half {
            Half::Start => (layout_edge.start, shift),
            Half::End => (
                layout_edge.end,
                add_shift(shift, stored.endpoint_shift).ok_or(BrepError::LatticeOverflow)?,
            ),
        };
        let target = self.layout_vertex_id(end_vertex, end_shift)?;
        let start_point = self.vertex_point(midpoint)?;
        let end_point = self.vertex_point(target)?;
        let mut points = sample_half(
            &stored.points,
            &stored.lengths,
            half,
            self.half_samples,
            shift,
            self.period,
        )
        .ok_or(BrepError::InvalidLayoutEdge { edge })?;
        let first = points.first_mut().ok_or(BrepError::TopologyMismatch)?;
        *first = start_point;
        let last = points.last_mut().ok_or(BrepError::TopologyMismatch)?;
        *last = end_point;
        self.intern_edge(key, midpoint, target, points)
    }

    fn interior_edge_id(
        &mut self,
        face: usize,
        side: usize,
        edge: usize,
        shift: [i32; 3],
        centre: usize,
        tau: [i32; 3],
    ) -> Result<usize, BrepError> {
        let key = EdgeKey::Interior { face, side };
        if let Some(&id) = self.edge_map.get(&key) {
            return Ok(id);
        }
        let midpoint = self.midpoint_id(edge, shift)?;
        let start_point = self.vertex_point(centre)?;
        let end_point = self.vertex_point(midpoint)?;
        let split_face = self
            .split
            .faces
            .get(face)
            .ok_or(BrepError::TopologyMismatch)?;
        let interior_index = split_face
            .interior
            .get(side)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let entry = self
            .split
            .interior
            .get(interior_index)
            .ok_or(BrepError::TopologyMismatch)?;
        let mut points = shift_points(&entry.curve.points, tau, self.period)
            .ok_or(BrepError::LatticeOverflow)?;
        let first = points.first_mut().ok_or(BrepError::TopologyMismatch)?;
        *first = start_point;
        let last = points.last_mut().ok_or(BrepError::TopologyMismatch)?;
        *last = end_point;
        self.intern_edge(key, centre, midpoint, points)
    }

    fn quad_for_side(
        &mut self,
        face: usize,
        side: usize,
        frames: &FaceDarts,
        centre: usize,
    ) -> Result<CanonicalQuad, BrepError> {
        let sides = frames.edge_indices.len();
        let next = (side + 1) % sides;
        let edge_index = *frames
            .edge_indices
            .get(side)
            .ok_or(BrepError::TopologyMismatch)?;
        let next_edge = *frames
            .edge_indices
            .get(next)
            .ok_or(BrepError::TopologyMismatch)?;
        let shift = *frames.shifts.get(side).ok_or(BrepError::TopologyMismatch)?;
        let next_shift = *frames.shifts.get(next).ok_or(BrepError::TopologyMismatch)?;
        let (dart_forward, next_forward) = {
            let layout_face = self
                .layout
                .faces
                .get(face)
                .ok_or(BrepError::TopologyMismatch)?;
            let dart = layout_face
                .darts
                .get(side)
                .ok_or(BrepError::TopologyMismatch)?;
            let next_dart = layout_face
                .darts
                .get(next)
                .ok_or(BrepError::TopologyMismatch)?;
            (dart.forward, next_dart.forward)
        };
        let midpoint = self.midpoint_id(edge_index, shift)?;
        let next_midpoint = self.midpoint_id(next_edge, next_shift)?;
        let end_vertex = match frames
            .end_keys
            .get(side)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?
        {
            VertexKey::LayoutVertex { vertex, shift } => self.layout_vertex_id(vertex, shift)?,
            _ => return Err(BrepError::TopologyMismatch),
        };
        let c0 = self.interior_edge_id(face, side, edge_index, shift, centre, frames.tau)?;
        let d0 = self.interior_edge_id(face, next, next_edge, next_shift, centre, frames.tau)?;
        let second_half = if dart_forward { Half::End } else { Half::Start };
        let first_half_next = if next_forward { Half::Start } else { Half::End };
        let d1 = self.half_edge_id(edge_index, second_half, shift)?;
        let c1 = self.half_edge_id(next_edge, first_half_next, next_shift)?;
        let (c0_start, c0_end) = edge_ends(self, c0)?;
        let (c1_start, c1_end) = edge_ends(self, c1)?;
        let (d0_start, d0_end) = edge_ends(self, d0)?;
        let (d1_start, d1_end) = edge_ends(self, d1)?;
        let consistent = c0_start == centre
            && c0_end == midpoint
            && c1_start == next_midpoint
            && c1_end == end_vertex
            && d0_start == centre
            && d0_end == next_midpoint
            && d1_start == midpoint
            && d1_end == end_vertex;
        if !consistent {
            return Err(BrepError::InconsistentFaceLoop { face });
        }
        Ok(CanonicalQuad {
            face,
            side,
            corners: [centre, midpoint, next_midpoint, end_vertex],
            c0,
            c1,
            d0,
            d1,
        })
    }
}

/// Assembles one skin side in the finite cell with a global same-resolution fit.
///
/// `split` is the P1-09 split of `spec`'s level set in its layout cell; `side`
/// selects the orientation tag and loop direction. Canonical interior curves,
/// boundary half-edges and vertices are deduplicated by key, boundary halves
/// are sampled with the split's half-edge sample count, and every quad is
/// sampled with [`DEFAULT_PATCH_RESOLUTION`]. All canonical edges are fitted
/// with one common degree, control count and symmetric dyadic clamped unit
/// knot vector per global iteration; every quad is then fitted with the A11
/// fixed-boundary solver and accepted only when every face's four-times-denser
/// N5 geometric error estimate is at most `opts.tolerance`.
///
/// # Errors
///
/// Returns [`BrepError`] for invalid fit options, an invalid layout or split
/// structure, non-finite or inconsistent geometry, patch sampling or fitting
/// failures, and [`BrepError::ToleranceNotMet`] when the control-point budget
/// is exhausted before every face meets tolerance.
pub fn assemble_skin(
    spec: &SurfaceSpec<'_>,
    split: &SplitLayout,
    side: SkinSide,
    opts: &FitOpts,
) -> Result<SkinAssembly, BrepError> {
    validate_fit_opts(opts)?;
    let layout = &split.layout;
    validate_layout(layout).map_err(BrepError::Layout)?;
    let period = cell_period(layout)?;
    let half_samples = validate_split_structure(split)?;
    let stored_edges = build_stored_edges(layout, period)?;
    let tau = compute_tau(split, period)?;
    let mut builder = Builder {
        layout,
        split,
        period,
        tau,
        stored_edges,
        half_samples,
        vertices: Vec::new(),
        vertex_map: BTreeMap::new(),
        vertex_classes: Vec::new(),
        edges: Vec::new(),
        edge_map: BTreeMap::new(),
    };
    let quads = build_topology(&mut builder)?;
    let grids = sample_quads(spec, &builder, &quads)?;
    let fit = fit_global(spec, opts, &builder.edges, &quads, &grids)?;
    let control_points = fit.control_points;
    let max_error = fit.max_error;
    let brep = build_brep(&builder, &quads, fit, side)?;
    Ok(SkinAssembly {
        brep,
        side,
        cell: layout.cell,
        degree: opts.degree,
        control_points,
        max_error,
        vertex_classes: builder.vertex_classes.clone(),
        edge_classes: builder.edges.iter().map(|edge| edge.class).collect(),
    })
}

fn validate_fit_opts(opts: &FitOpts) -> Result<(), BrepError> {
    if !(1..=MAX_FIT_DEGREE).contains(&opts.degree) {
        return Err(BrepError::Fit(FitError::UnsupportedDegree {
            degree: opts.degree,
        }));
    }
    if !opts.tolerance.is_finite() || opts.tolerance <= 0.0 {
        return Err(BrepError::Fit(FitError::InvalidTolerance {
            tolerance: opts.tolerance,
        }));
    }
    if opts.min_control_points < opts.degree + 1
        || opts.max_control_points < opts.min_control_points
    {
        return Err(BrepError::Fit(FitError::InvalidControlPointBounds {
            min: opts.min_control_points,
            max: opts.max_control_points,
        }));
    }
    Ok(())
}

fn cell_period(layout: &Layout) -> Result<[f64; 3], BrepError> {
    let mut period = [0.0; 3];
    for (axis, slot) in period.iter_mut().enumerate() {
        let min = layout
            .cell
            .min
            .get(axis)
            .copied()
            .ok_or(BrepError::InvalidCell)?;
        let max = layout
            .cell
            .max
            .get(axis)
            .copied()
            .ok_or(BrepError::InvalidCell)?;
        let value = max - min;
        if !min.is_finite() || !max.is_finite() || !value.is_finite() || value <= 0.0 {
            return Err(BrepError::InvalidCell);
        }
        *slot = value;
    }
    Ok(period)
}

fn split_mismatch(part: &'static str, expected: usize, actual: usize) -> BrepError {
    BrepError::InvalidSplit {
        part,
        expected,
        actual,
    }
}

fn validate_split_structure(split: &SplitLayout) -> Result<usize, BrepError> {
    let layout = &split.layout;
    let mut total_sides = 0_usize;
    for face in &layout.faces {
        if face.darts.len() < 3 {
            return Err(split_mismatch("face sides", 3, face.darts.len()));
        }
        total_sides = total_sides
            .checked_add(face.darts.len())
            .ok_or(BrepError::IndexOverflow)?;
    }
    if split.faces.len() != layout.faces.len() {
        return Err(split_mismatch(
            "faces",
            layout.faces.len(),
            split.faces.len(),
        ));
    }
    if split.interior.len() != total_sides {
        return Err(split_mismatch(
            "interior curves",
            total_sides,
            split.interior.len(),
        ));
    }
    if split.quads.len() != total_sides {
        return Err(split_mismatch("quads", total_sides, split.quads.len()));
    }
    let mut scan = SplitScan {
        used_interior: vec![false; split.interior.len()],
        used_quads: vec![false; split.quads.len()],
        interior_samples: None,
        half_samples: None,
    };
    for face in 0..layout.faces.len() {
        scan_face(&mut scan, split, face)?;
    }
    scan.half_samples
        .ok_or_else(|| split_mismatch("quads", 1, 0))
}

fn scan_face(scan: &mut SplitScan, split: &SplitLayout, face: usize) -> Result<(), BrepError> {
    let layout_face = split
        .layout
        .faces
        .get(face)
        .ok_or(BrepError::TopologyMismatch)?;
    let split_face = split
        .faces
        .get(face)
        .ok_or(BrepError::SplitFaceMismatch { face })?;
    let sides = layout_face.darts.len();
    if split_face.midpoints.len() != sides
        || split_face.interior.len() != sides
        || split_face.quads.len() != sides
        || !split_face.centre.iter().all(|value| value.is_finite())
        || !split_face
            .midpoints
            .iter()
            .all(|point| point.iter().all(|value| value.is_finite()))
    {
        return Err(BrepError::SplitFaceMismatch { face });
    }
    for side in 0..sides {
        let interior_index = split_face
            .interior
            .get(side)
            .copied()
            .ok_or(BrepError::SplitFaceMismatch { face })?;
        scan_interior(scan, split, face, side, interior_index)?;
        let quad_index = split_face
            .quads
            .get(side)
            .copied()
            .ok_or(BrepError::SplitFaceMismatch { face })?;
        scan_quad(scan, split, face, side, quad_index)?;
    }
    Ok(())
}

fn scan_interior(
    scan: &mut SplitScan,
    split: &SplitLayout,
    face: usize,
    side: usize,
    interior_index: usize,
) -> Result<(), BrepError> {
    let invalid = || BrepError::SplitInteriorMismatch {
        interior: interior_index,
    };
    let used = scan
        .used_interior
        .get_mut(interior_index)
        .ok_or_else(invalid)?;
    if *used {
        return Err(invalid());
    }
    *used = true;
    let interior = split.interior.get(interior_index).ok_or_else(invalid)?;
    let curve = &interior.curve;
    if interior.face != face
        || interior.side != side
        || curve.points.len() < 2
        || !curve
            .points
            .iter()
            .all(|point| point.iter().all(|value| value.is_finite()))
    {
        return Err(invalid());
    }
    match scan.interior_samples {
        None => scan.interior_samples = Some(curve.points.len()),
        Some(expected) if expected != curve.points.len() => return Err(invalid()),
        Some(_) => {}
    }
    Ok(())
}

fn scan_quad(
    scan: &mut SplitScan,
    split: &SplitLayout,
    face: usize,
    side: usize,
    quad_index: usize,
) -> Result<(), BrepError> {
    let invalid = || BrepError::SplitQuadMismatch { quad: quad_index };
    let used = scan.used_quads.get_mut(quad_index).ok_or_else(invalid)?;
    if *used {
        return Err(invalid());
    }
    *used = true;
    let quad = split.quads.get(quad_index).ok_or_else(invalid)?;
    let c1 = &quad.c1.points;
    let d1 = &quad.d1.points;
    if quad.face != face
        || quad.side != side
        || c1.len() < 2
        || d1.len() != c1.len()
        || !c1
            .iter()
            .all(|point| point.iter().all(|value| value.is_finite()))
        || !d1
            .iter()
            .all(|point| point.iter().all(|value| value.is_finite()))
    {
        return Err(invalid());
    }
    match scan.half_samples {
        None => scan.half_samples = Some(c1.len()),
        Some(expected) if expected != c1.len() => return Err(invalid()),
        Some(_) => {}
    }
    Ok(())
}

fn build_stored_edges(layout: &Layout, period: [f64; 3]) -> Result<Vec<StoredEdge>, BrepError> {
    let mut stored = Vec::with_capacity(layout.edges.len());
    for (edge_index, edge) in layout.edges.iter().enumerate() {
        let invalid = || BrepError::InvalidLayoutEdge { edge: edge_index };
        let points = &edge.curve.points;
        let lengths = arc_lengths(points).ok_or_else(invalid)?;
        let start_vertex = layout.vertices.get(edge.start).ok_or_else(invalid)?.point;
        let end_vertex = layout.vertices.get(edge.end).ok_or_else(invalid)?.point;
        let first = *points.first().ok_or_else(invalid)?;
        let last = *points.last().ok_or_else(invalid)?;
        let mut endpoint_shift = [0_i32; 3];
        for axis in 0..3 {
            let period_axis = period.get(axis).copied().ok_or_else(invalid)?;
            let tolerance = ENDPOINT_TOLERANCE_FACTOR * period_axis.abs().max(1.0);
            let start_difference = first.get(axis).copied().ok_or_else(invalid)?
                - start_vertex.get(axis).copied().ok_or_else(invalid)?;
            if !start_difference.is_finite() || start_difference.abs() > tolerance {
                return Err(invalid());
            }
            let end_difference = last.get(axis).copied().ok_or_else(invalid)?
                - end_vertex.get(axis).copied().ok_or_else(invalid)?;
            let turns = (end_difference / period_axis).round();
            let shift = integral_i32(turns).ok_or(BrepError::LatticeOverflow)?;
            let residual = end_difference - f64::from(shift) * period_axis;
            if !residual.is_finite() || residual.abs() > tolerance {
                return Err(invalid());
            }
            *endpoint_shift.get_mut(axis).ok_or_else(invalid)? = shift;
        }
        let midpoint = sample_fraction(points, &lengths, 0.5).ok_or_else(invalid)?;
        stored.push(StoredEdge {
            points: points.clone(),
            lengths,
            endpoint_shift,
            midpoint,
        });
    }
    Ok(stored)
}

fn compute_tau(split: &SplitLayout, period: [f64; 3]) -> Result<Vec<[i32; 3]>, BrepError> {
    let layout = &split.layout;
    let mut tau = Vec::with_capacity(layout.faces.len());
    for (face, layout_face) in layout.faces.iter().enumerate() {
        let split_face = split
            .faces
            .get(face)
            .ok_or(BrepError::SplitFaceMismatch { face })?;
        let mut shifts = [0_i32; 3];
        for axis in 0..3 {
            let bit = layout_face
                .sub_box
                .get(axis)
                .copied()
                .filter(|value| *value <= 1)
                .ok_or(BrepError::SubBoxMismatch { face, axis })?;
            let period_axis = period.get(axis).copied().ok_or(BrepError::InvalidCell)?;
            let min = layout
                .cell
                .min
                .get(axis)
                .copied()
                .ok_or(BrepError::InvalidCell)?;
            let lo = min + if bit == 0 { 0.0 } else { 0.5 * period_axis };
            let hi = lo + 0.5 * period_axis;
            let centre = split_face
                .centre
                .get(axis)
                .copied()
                .ok_or(BrepError::SubBoxMismatch { face, axis })?;
            if !centre.is_finite() || !lo.is_finite() || !hi.is_finite() {
                return Err(BrepError::SubBoxMismatch { face, axis });
            }
            let turns = ((centre - lo) / period_axis).floor();
            let shift = integral_i32(-turns).ok_or(BrepError::LatticeOverflow)?;
            let moved = centre + f64::from(shift) * period_axis;
            if !moved.is_finite() || moved <= lo || moved >= hi {
                return Err(BrepError::SubBoxMismatch { face, axis });
            }
            *shifts.get_mut(axis).ok_or(BrepError::InvalidCell)? = shift;
        }
        tau.push(shifts);
    }
    Ok(tau)
}

fn build_topology(builder: &mut Builder<'_>) -> Result<Vec<CanonicalQuad>, BrepError> {
    let face_count = builder.layout.faces.len();
    let mut quads = Vec::new();
    for face in 0..face_count {
        let layout_face = builder
            .layout
            .faces
            .get(face)
            .cloned()
            .ok_or(BrepError::TopologyMismatch)?;
        let tau = builder
            .tau
            .get(face)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let centre_base = builder
            .split
            .faces
            .get(face)
            .map(|split_face| split_face.centre)
            .ok_or(BrepError::TopologyMismatch)?;
        let centre_point =
            shifted_point(centre_base, tau, builder.period).ok_or(BrepError::LatticeOverflow)?;
        let centre = builder.intern_vertex(VertexKey::FaceCentre { face }, centre_point)?;
        let frames = scan_face_darts(builder, face, &layout_face, tau)?;
        for side in 0..frames.edge_indices.len() {
            quads.push(builder.quad_for_side(face, side, &frames, centre)?);
        }
    }
    Ok(quads)
}

fn scan_face_darts(
    builder: &Builder<'_>,
    face: usize,
    layout_face: &LayoutFace,
    tau: [i32; 3],
) -> Result<FaceDarts, BrepError> {
    let sides = layout_face.darts.len();
    let mut edge_indices = Vec::with_capacity(sides);
    let mut shifts = Vec::with_capacity(sides);
    let mut start_keys = Vec::with_capacity(sides);
    let mut end_keys = Vec::with_capacity(sides);
    let mut previous_end: Option<[f64; 3]> = None;
    for dart in &layout_face.darts {
        let stored = builder
            .stored_edges
            .get(dart.edge)
            .cloned()
            .ok_or(BrepError::TopologyMismatch)?;
        let layout_edge = builder
            .layout
            .edges
            .get(dart.edge)
            .ok_or(BrepError::TopologyMismatch)?;
        let first = *stored.points.first().ok_or(BrepError::TopologyMismatch)?;
        let last = *stored.points.last().ok_or(BrepError::TopologyMismatch)?;
        let (raw_start, raw_end) = if dart.forward {
            (first, last)
        } else {
            (last, first)
        };
        let dart_shift = match previous_end {
            None => [0_i32; 3],
            Some(previous) => face_dart_shift(previous, raw_start, builder.period, face)?,
        };
        let frame_end = shifted_point(raw_end, dart_shift, builder.period)
            .ok_or(BrepError::FaceFrameMismatch { face })?;
        previous_end = Some(frame_end);
        let shift = add_shift(dart_shift, tau).ok_or(BrepError::LatticeOverflow)?;
        let end_shift =
            add_shift(shift, stored.endpoint_shift).ok_or(BrepError::LatticeOverflow)?;
        let (start_key, end_key) = if dart.forward {
            (
                VertexKey::LayoutVertex {
                    vertex: layout_edge.start,
                    shift,
                },
                VertexKey::LayoutVertex {
                    vertex: layout_edge.end,
                    shift: end_shift,
                },
            )
        } else {
            (
                VertexKey::LayoutVertex {
                    vertex: layout_edge.end,
                    shift: end_shift,
                },
                VertexKey::LayoutVertex {
                    vertex: layout_edge.start,
                    shift,
                },
            )
        };
        edge_indices.push(dart.edge);
        shifts.push(shift);
        start_keys.push(start_key);
        end_keys.push(end_key);
    }
    for index in 0..sides {
        let next = (index + 1) % sides;
        let end_key = end_keys
            .get(index)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let start_key = start_keys
            .get(next)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        if end_key != start_key {
            return Err(BrepError::InconsistentFaceLoop { face });
        }
    }
    Ok(FaceDarts {
        edge_indices,
        shifts,
        end_keys,
        tau,
    })
}

fn face_dart_shift(
    previous: [f64; 3],
    start: [f64; 3],
    period: [f64; 3],
    face: usize,
) -> Result<[i32; 3], BrepError> {
    let mut shift = [0_i32; 3];
    let mut bad_residual = false;
    for axis in 0..3 {
        let period_axis = period.get(axis).copied().ok_or(BrepError::InvalidCell)?;
        let previous_value = previous
            .get(axis)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let start_value = start
            .get(axis)
            .copied()
            .ok_or(BrepError::TopologyMismatch)?;
        let difference = previous_value - start_value;
        let turns = (difference / period_axis).round();
        if !difference.is_finite() || !turns.is_finite() {
            return Err(BrepError::FaceFrameMismatch { face });
        }
        let value = integral_i32(turns).ok_or(BrepError::LatticeOverflow)?;
        let residual = difference - f64::from(value) * period_axis;
        let tolerance = ENDPOINT_TOLERANCE_FACTOR * period_axis.abs().max(1.0);
        if !residual.is_finite() || residual.abs() > tolerance {
            bad_residual = true;
        }
        *shift.get_mut(axis).ok_or(BrepError::TopologyMismatch)? = value;
    }
    if bad_residual {
        return Err(BrepError::FaceFrameMismatch { face });
    }
    Ok(shift)
}

fn edge_ends(builder: &Builder<'_>, edge: usize) -> Result<(usize, usize), BrepError> {
    let record = builder.edges.get(edge).ok_or(BrepError::TopologyMismatch)?;
    Ok((record.start, record.end))
}

fn sample_quads(
    spec: &SurfaceSpec<'_>,
    builder: &Builder<'_>,
    quads: &[CanonicalQuad],
) -> Result<Vec<SampleGrid>, BrepError> {
    let arcs: Vec<Arc<Polyline>> = builder
        .edges
        .iter()
        .map(|edge| Arc::new(edge.polyline.clone()))
        .collect();
    let mut grids = Vec::with_capacity(quads.len());
    for quad in quads {
        let mut corners = [[0.0; 3]; 4];
        for (slot, &vertex) in corners.iter_mut().zip(&quad.corners) {
            *slot = builder
                .vertices
                .get(vertex)
                .map(|record| record.point)
                .ok_or(BrepError::TopologyMismatch)?;
        }
        let canonical = QuadFace {
            face: quad.face,
            side: quad.side,
            corners,
            c0: arc_at(&arcs, quad.c0)?,
            c1: arc_at(&arcs, quad.c1)?,
            d0: arc_at(&arcs, quad.d0)?,
            d1: arc_at(&arcs, quad.d1)?,
        };
        let grid = tpms_trace::sample_patch(spec, &canonical, DEFAULT_PATCH_RESOLUTION).map_err(
            |source| BrepError::PatchSample {
                face: quad.face,
                side: quad.side,
                source,
            },
        )?;
        grids.push(grid);
    }
    Ok(grids)
}

fn arc_at(arcs: &[Arc<Polyline>], index: usize) -> Result<Arc<Polyline>, BrepError> {
    arcs.get(index).cloned().ok_or(BrepError::TopologyMismatch)
}

fn fit_global(
    spec: &SurfaceSpec<'_>,
    opts: &FitOpts,
    edges: &[CanonicalEdge],
    quads: &[CanonicalQuad],
    grids: &[SampleGrid],
) -> Result<GlobalFit, BrepError> {
    let shortest = edges
        .iter()
        .map(|edge| edge.polyline.points.len())
        .min()
        .ok_or(BrepError::TopologyMismatch)?;
    if opts.min_control_points > shortest {
        return Err(BrepError::Fit(FitError::TooFewPoints {
            needed: opts.min_control_points,
            available: shortest,
        }));
    }
    let budget = opts.max_control_points.min(shortest);
    let mut control_points = opts.min_control_points;
    let mut last: Option<(usize, f64, usize)> = None;
    while control_points <= budget {
        let knots = symmetric_knots(opts.degree, control_points)?;
        let candidate = fit_candidate(spec, opts, edges, quads, grids, &knots)?;
        if candidate.worst_error <= opts.tolerance {
            return Ok(GlobalFit {
                control_points,
                edges: candidate.edges,
                surfaces: candidate.surfaces,
                max_error: candidate.worst_error,
            });
        }
        last = Some((control_points, candidate.worst_error, candidate.worst_face));
        control_points = control_points
            .checked_add(2)
            .ok_or(BrepError::IndexOverflow)?;
    }
    let (control_points, max_error, face) = last.ok_or(BrepError::ToleranceNotMet {
        control_points: budget,
        max_error: f64::INFINITY,
        face: 0,
        tolerance: opts.tolerance,
    })?;
    Err(BrepError::ToleranceNotMet {
        control_points,
        max_error,
        face,
        tolerance: opts.tolerance,
    })
}

fn fit_candidate(
    spec: &SurfaceSpec<'_>,
    opts: &FitOpts,
    edges: &[CanonicalEdge],
    quads: &[CanonicalQuad],
    grids: &[SampleGrid],
    knots: &[f64],
) -> Result<CandidateFit, BrepError> {
    let candidate_opts = FitOpts {
        tolerance: f64::MAX,
        ..*opts
    };
    let mut fitted = Vec::with_capacity(edges.len());
    for (edge_index, edge) in edges.iter().enumerate() {
        let (curve, _report) =
            fit_curve_fixed_knots(&edge.polyline, opts.degree, knots, opts.parameterization)
                .map_err(|source| BrepError::EdgeFit {
                    edge: edge_index,
                    source,
                })?;
        fitted.push(curve);
    }
    let mut surfaces = Vec::with_capacity(quads.len());
    let mut worst_error = 0.0_f64;
    let mut worst_face = 0_usize;
    for (quad_index, quad) in quads.iter().enumerate() {
        let grid = grids.get(quad_index).ok_or(BrepError::TopologyMismatch)?;
        let patch = PatchEdges {
            c0: fitted
                .get(quad.c0)
                .cloned()
                .ok_or(BrepError::TopologyMismatch)?,
            c1: fitted
                .get(quad.c1)
                .cloned()
                .ok_or(BrepError::TopologyMismatch)?,
            d0: fitted
                .get(quad.d0)
                .cloned()
                .ok_or(BrepError::TopologyMismatch)?,
            d1: fitted
                .get(quad.d1)
                .cloned()
                .ok_or(BrepError::TopologyMismatch)?,
        };
        let (surface, _sample_report) =
            fit_patch(grid, &patch, spec, &candidate_opts).map_err(|source| {
                BrepError::PatchFit {
                    face: quad.face,
                    side: quad.side,
                    source,
                }
            })?;
        let dense_u = dense_size(grid.nu)?;
        let dense_v = dense_size(grid.nv)?;
        let estimate =
            estimate_patch_error(&surface, spec, (dense_u, dense_v)).map_err(|source| {
                BrepError::PatchEstimate {
                    face: quad.face,
                    side: quad.side,
                    source,
                }
            })?;
        if estimate.max_error > worst_error {
            worst_error = estimate.max_error;
            worst_face = quad.face;
        }
        surfaces.push(surface);
    }
    Ok(CandidateFit {
        edges: fitted,
        surfaces,
        worst_error,
        worst_face,
    })
}

fn dense_size(sample_count: usize) -> Result<usize, BrepError> {
    let last = sample_count
        .checked_sub(1)
        .ok_or(BrepError::IndexOverflow)?;
    let quadrupled = last.checked_mul(4).ok_or(BrepError::IndexOverflow)?;
    quadrupled.checked_add(1).ok_or(BrepError::IndexOverflow)
}

fn build_brep(
    builder: &Builder<'_>,
    quads: &[CanonicalQuad],
    fit: GlobalFit,
    side: SkinSide,
) -> Result<Brep, BrepError> {
    if fit.edges.len() != builder.edges.len() || fit.surfaces.len() != quads.len() {
        return Err(BrepError::TopologyMismatch);
    }
    let edges: Vec<Edge> = builder
        .edges
        .iter()
        .zip(fit.edges)
        .map(|(record, curve)| Edge {
            start: record.start,
            end: record.end,
            curve,
        })
        .collect();
    let mut faces = Vec::with_capacity(quads.len());
    for (quad, surface) in quads.iter().zip(fit.surfaces) {
        faces.push(Face {
            geometry: FaceGeometry::BSpline(surface),
            same_sense: matches!(side, SkinSide::Minus),
            outer: loop_uses(quad, side),
            inner: Vec::new(),
        });
    }
    let shells = finite_shells(quads)?;
    Ok(Brep {
        vertices: builder.vertices.clone(),
        edges,
        faces,
        shells,
    })
}

fn loop_uses(quad: &CanonicalQuad, side: SkinSide) -> Vec<EdgeUse> {
    match side {
        SkinSide::Minus => vec![
            EdgeUse {
                edge: quad.c0,
                forward: true,
            },
            EdgeUse {
                edge: quad.d1,
                forward: true,
            },
            EdgeUse {
                edge: quad.c1,
                forward: false,
            },
            EdgeUse {
                edge: quad.d0,
                forward: false,
            },
        ],
        SkinSide::Plus => vec![
            EdgeUse {
                edge: quad.d0,
                forward: true,
            },
            EdgeUse {
                edge: quad.c1,
                forward: true,
            },
            EdgeUse {
                edge: quad.d1,
                forward: false,
            },
            EdgeUse {
                edge: quad.c0,
                forward: false,
            },
        ],
    }
}

fn finite_shells(quads: &[CanonicalQuad]) -> Result<Vec<Shell>, BrepError> {
    let count = quads.len();
    let mut edge_to_faces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (face_index, quad) in quads.iter().enumerate() {
        for edge in [quad.c0, quad.c1, quad.d0, quad.d1] {
            edge_to_faces.entry(edge).or_default().push(face_index);
        }
    }
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); count];
    for faces in edge_to_faces.values() {
        if let Some((&first, rest)) = faces.split_first() {
            for &other in rest {
                adjacency
                    .get_mut(first)
                    .ok_or(BrepError::TopologyMismatch)?
                    .push(other);
                adjacency
                    .get_mut(other)
                    .ok_or(BrepError::TopologyMismatch)?
                    .push(first);
            }
        }
    }
    let mut visited = vec![false; count];
    let mut shells = Vec::new();
    for start in 0..count {
        if visited.get(start).copied().unwrap_or(true) {
            continue;
        }
        let mut component = Vec::new();
        let mut stack = vec![start];
        if let Some(slot) = visited.get_mut(start) {
            *slot = true;
        }
        while let Some(face) = stack.pop() {
            component.push(face);
            if let Some(neighbors) = adjacency.get(face) {
                for &neighbor in neighbors {
                    if !visited.get(neighbor).copied().unwrap_or(true) {
                        if let Some(slot) = visited.get_mut(neighbor) {
                            *slot = true;
                        }
                        stack.push(neighbor);
                    }
                }
            }
        }
        component.sort_unstable();
        shells.push(Shell { faces: component });
    }
    Ok(shells)
}

/// Builds the symmetric dyadic clamped unit knot vector for `degree` and
/// `controls` (D-026): `degree + 1` zeros, `controls - degree - 1` strictly
/// increasing mirrored interior knots, and `degree + 1` ones.
fn symmetric_knots(degree: usize, controls: usize) -> Result<Vec<f64>, BrepError> {
    let interior = controls
        .checked_sub(degree.saturating_add(1))
        .ok_or(BrepError::IndexOverflow)?;
    let total = controls
        .checked_add(degree)
        .and_then(|value| value.checked_add(1))
        .ok_or(BrepError::IndexOverflow)?;
    let mut knots = Vec::with_capacity(total);
    knots.extend(std::iter::repeat_n(0.0, degree + 1));
    if interior > 0 {
        let denominator = interior
            .checked_add(1)
            .and_then(usize::checked_next_power_of_two)
            .ok_or(BrepError::IndexOverflow)?;
        let half = denominator / 2;
        let radius = interior / 2;
        let denominator_f =
            f64::from(u32::try_from(denominator).map_err(|_| BrepError::IndexOverflow)?);
        let mut indices = Vec::with_capacity(interior);
        for offset in 0..radius {
            indices.push(half - radius + offset);
        }
        if interior % 2 == 1 {
            indices.push(half);
        }
        for offset in 1..=radius {
            indices.push(half + offset);
        }
        for index in indices {
            let numerator = f64::from(u32::try_from(index).map_err(|_| BrepError::IndexOverflow)?);
            knots.push(numerator / denominator_f);
        }
    }
    knots.extend(std::iter::repeat_n(1.0, degree + 1));
    if knots.len() != total {
        return Err(BrepError::IndexOverflow);
    }
    Ok(knots)
}

fn integral_i32(value: f64) -> Option<i32> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    if value < f64::from(i32::MIN) || value > f64::from(i32::MAX) {
        return None;
    }
    if value == 0.0 {
        return Some(0);
    }
    value.to_string().parse::<i32>().ok()
}

fn add_shift(left: [i32; 3], right: [i32; 3]) -> Option<[i32; 3]> {
    Some([
        left[0].checked_add(right[0])?,
        left[1].checked_add(right[1])?,
        left[2].checked_add(right[2])?,
    ])
}

fn shifted_point(point: [f64; 3], shift: [i32; 3], period: [f64; 3]) -> Option<[f64; 3]> {
    let mut output = [0.0; 3];
    for axis in 0..3 {
        let value = point.get(axis).copied()?
            + f64::from(shift.get(axis).copied()?) * period.get(axis).copied()?;
        if !value.is_finite() {
            return None;
        }
        *output.get_mut(axis)? = value;
    }
    Some(output)
}

fn shift_points(points: &[[f64; 3]], shift: [i32; 3], period: [f64; 3]) -> Option<Vec<[f64; 3]>> {
    let mut output = Vec::with_capacity(points.len());
    for &point in points {
        output.push(shifted_point(point, shift, period)?);
    }
    Some(output)
}

fn same_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn distance_3d(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

fn arc_lengths(points: &[[f64; 3]]) -> Option<Vec<f64>> {
    if points.len() < 2 {
        return None;
    }
    if !points
        .iter()
        .all(|point| point.iter().all(|coordinate| coordinate.is_finite()))
    {
        return None;
    }
    let mut lengths = Vec::with_capacity(points.len());
    lengths.push(0.0);
    let mut total = 0.0;
    let mut previous = *points.first()?;
    for &point in points.iter().skip(1) {
        let step = distance_3d(previous, point);
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        total += step;
        if !total.is_finite() {
            return None;
        }
        lengths.push(total);
        previous = point;
    }
    Some(lengths)
}

fn polyline_from_points(points: Vec<[f64; 3]>) -> Option<Polyline> {
    let arc_lengths = arc_lengths(&points)?;
    Some(Polyline {
        points,
        arc_lengths,
        closed: false,
    })
}

fn sample_fraction(points: &[[f64; 3]], lengths: &[f64], fraction: f64) -> Option<[f64; 3]> {
    if points.is_empty() || points.len() != lengths.len() || !fraction.is_finite() {
        return None;
    }
    let fraction = fraction.clamp(0.0, 1.0);
    let first = *points.first()?;
    if fraction <= 0.0 {
        return Some(first);
    }
    let last = *points.last()?;
    if fraction >= 1.0 {
        return Some(last);
    }
    let total = *lengths.last()?;
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let target = fraction * total;
    if !target.is_finite() {
        return None;
    }
    let upper_index = lengths.partition_point(|&length| length < target);
    if upper_index == 0 {
        return Some(first);
    }
    let upper_length = *lengths.get(upper_index)?;
    let lower_index = upper_index.checked_sub(1)?;
    let lower_length = *lengths.get(lower_index)?;
    let lower_point = *points.get(lower_index)?;
    let upper_point = *points.get(upper_index)?;
    let span = upper_length - lower_length;
    if !span.is_finite() || span <= 0.0 {
        return Some(lower_point);
    }
    let weight = ((target - lower_length) / span).clamp(0.0, 1.0);
    let result = [
        (1.0 - weight) * lower_point[0] + weight * upper_point[0],
        (1.0 - weight) * lower_point[1] + weight * upper_point[1],
        (1.0 - weight) * lower_point[2] + weight * upper_point[2],
    ];
    if result.iter().all(|coordinate| coordinate.is_finite()) {
        Some(result)
    } else {
        None
    }
}

fn sample_half(
    points: &[[f64; 3]],
    lengths: &[f64],
    half: Half,
    count: usize,
    shift: [i32; 3],
    period: [f64; 3],
) -> Option<Vec<[f64; 3]>> {
    if count < 2 {
        return None;
    }
    let last = count - 1;
    let denominator = f64::from(u32::try_from(last).ok()?);
    let mut output = Vec::with_capacity(count);
    for index in 0..count {
        let weight = f64::from(u32::try_from(index).ok()?) / denominator;
        let fraction = match half {
            Half::Start => 0.5 * (1.0 - weight),
            Half::End => f64::midpoint(1.0, weight),
        };
        let base = sample_fraction(points, lengths, fraction)?;
        output.push(shifted_point(base, shift, period)?);
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_clamped_symmetric(
        degree: usize,
        controls: usize,
        interior: &[f64],
    ) -> Result<(), BrepError> {
        let knots = symmetric_knots(degree, controls)?;
        assert_eq!(knots.len(), controls + degree + 1);
        let clamped = degree + 1;
        let last_start = knots.len() - clamped;
        for knot in knots.iter().take(clamped) {
            assert_eq!(knot.to_bits(), 0.0_f64.to_bits());
        }
        for knot in knots.iter().skip(last_start) {
            assert_eq!(knot.to_bits(), 1.0_f64.to_bits());
        }
        let body = &knots[clamped..last_start];
        assert_eq!(body.len(), interior.len());
        for (actual, expected) in body.iter().zip(interior) {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
        Ok(())
    }

    #[test]
    fn symmetric_knots_match_dyadic_tables() -> Result<(), BrepError> {
        assert_clamped_symmetric(1, 2, &[])?;
        assert_clamped_symmetric(3, 4, &[])?;
        assert_clamped_symmetric(3, 5, &[0.5])?;
        assert_clamped_symmetric(3, 6, &[0.25, 0.75])?;
        assert_clamped_symmetric(3, 7, &[0.25, 0.5, 0.75])?;
        assert_clamped_symmetric(3, 8, &[0.25, 0.375, 0.625, 0.75])?;
        assert_clamped_symmetric(2, 5, &[0.25, 0.75])?;
        assert_eq!(symmetric_knots(5, 5), Err(BrepError::IndexOverflow));
        Ok(())
    }

    #[test]
    fn symmetric_knots_invariants_cover_budget_range() -> Result<(), BrepError> {
        for degree in 1..=5 {
            for controls in (degree + 1)..=20 {
                let knots = symmetric_knots(degree, controls)?;
                let clamped = degree + 1;
                let last_start = knots.len() - clamped;
                let body = &knots[clamped..last_start];
                assert_eq!(body.len(), controls - degree - 1);
                for pair in body.windows(2) {
                    assert!(pair[0] < pair[1]);
                }
                for left in 0..body.len() {
                    let right = body.len() - 1 - left;
                    let sum = body[left] + body[right];
                    assert_eq!(sum.to_bits(), 1.0_f64.to_bits());
                }
            }
        }
        Ok(())
    }
}
