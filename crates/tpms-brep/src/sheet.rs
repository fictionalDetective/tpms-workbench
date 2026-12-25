// SPDX-License-Identifier: Apache-2.0

//! Closed sheet-cell assembly: both skins, box-edge segments and planar caps
//! (D-027).

use std::collections::{BTreeMap, BTreeSet};

use tpms_fit::{BSplineCurve, FitOpts};
use tpms_trace::{Cell, SplitLayout, SurfaceSpec};

use crate::assemble::assemble_skin;
use crate::brep::{
    Brep, Edge, EdgeUse, Face, FaceGeometry, Plane, SheetAssembly, Shell, SkinSide, Vertex,
};
use crate::planar;
use crate::validate::{BrepError, SkinReport, validate_brep, validate_skin_assembly};

const SEGMENT_KNOTS: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

#[derive(Debug, Clone, Copy)]
struct BoundaryArc {
    plane: usize,
    edge: usize,
    forward: bool,
    from: usize,
    to: usize,
}

#[derive(Debug, Clone, Copy)]
struct DirectedUse {
    edge: usize,
    forward: bool,
    from: usize,
    to: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct PlaneLoop {
    uses: Vec<EdgeUse>,
    points: Vec<[f64; 3]>,
    area: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct BoxEdge {
    a_axis: usize,
    a_side: usize,
    b_axis: usize,
    b_side: usize,
    free_axis: usize,
}

impl BoxEdge {
    fn new(a_axis: usize, a_side: usize, b_axis: usize, b_side: usize) -> Option<Self> {
        if a_axis >= b_axis || b_axis >= 3 || a_side > 1 || b_side > 1 {
            return None;
        }
        let free_axis = (0..3).find(|&axis| axis != a_axis && axis != b_axis)?;
        Some(Self {
            a_axis,
            a_side,
            b_axis,
            b_side,
            free_axis,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum EventNode {
    Existing(usize),
    Corner(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SolidInterval {
    edge: BoxEdge,
    low: EventNode,
    high: EventNode,
}

/// Assembles the closed sheet solid `abs(f - c) <= t` in one periodic cell.
///
/// `spec.level` is the sheet centre `c`, `thickness` is `t > 0`, and
/// `minus_split`/`plus_split` are the caller's splits of `spec` at `c - t` and
/// `c + t` in the same cell. Each skin is assembled with [`assemble_skin`] and
/// validated with [`validate_skin_assembly`]. Box-edge segments connect
/// boundary arc endpoints and solid box corners into planar cap faces; the
/// merged B-rep is checked by [`validate_brep`] before return.
///
/// # Errors
///
/// Returns [`BrepError`] for invalid thickness, level or cell mismatch, skin
/// assembly/fit failures, skin validation failures, cap boundary/event/field
/// failures, malformed cap loops, and any final Euclidean validation failure.
pub fn assemble_sheet(
    spec: &SurfaceSpec<'_>,
    thickness: f64,
    minus_split: &SplitLayout,
    plus_split: &SplitLayout,
    opts: &FitOpts,
) -> Result<SheetAssembly, BrepError> {
    let (cell, lower_level, upper_level) =
        validate_sheet_inputs(spec, thickness, minus_split, plus_split)?;
    let lower_spec = SurfaceSpec {
        field: spec.field,
        level: lower_level,
        tol: spec.tol,
    };
    let upper_spec = SurfaceSpec {
        field: spec.field,
        level: upper_level,
        tol: spec.tol,
    };
    let minus = assemble_skin(&lower_spec, minus_split, SkinSide::Minus, opts)?;
    let plus = assemble_skin(&upper_spec, plus_split, SkinSide::Plus, opts)?;
    let minus_report = validate_skin_assembly(&minus)?;
    let plus_report = validate_skin_assembly(&plus)?;
    let merged = merge_skins(&minus.brep, &plus.brep)?;
    let mut vertices = merged.vertices;
    let mut edges = merged.edges;
    let mut base_faces = merged.faces;
    let mut boundary_arcs = collect_boundary_arcs(&minus_report, 0, &edges, cell)?;
    let plus_edges = collect_boundary_arcs(&plus_report, minus.brep.edges.len(), &edges, cell)?;
    boundary_arcs.extend(plus_edges);
    let (cap_faces, box_edge_segments) = build_cap_faces(
        &boundary_arcs,
        &mut edges,
        &mut vertices,
        cell,
        spec,
        thickness,
    )?;
    let cap_face_count = cap_faces.len();
    base_faces.extend(cap_faces);
    let shells = rebuild_shells(&base_faces, edges.len())?;
    let brep = Brep {
        vertices,
        edges,
        faces: base_faces,
        shells,
    };
    validate_brep(&brep)?;
    Ok(SheetAssembly {
        brep,
        cell,
        level: spec.level,
        thickness,
        degree: opts.degree,
        minus_control_points: minus.control_points,
        plus_control_points: plus.control_points,
        minus_max_error: minus.max_error,
        plus_max_error: plus.max_error,
        cap_faces: cap_face_count,
        box_edge_segments,
    })
}

fn validate_sheet_inputs(
    spec: &SurfaceSpec<'_>,
    thickness: f64,
    minus_split: &SplitLayout,
    plus_split: &SplitLayout,
) -> Result<(Cell, f64, f64), BrepError> {
    if !spec.level.is_finite() {
        return Err(BrepError::InvalidLevel);
    }
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err(BrepError::InvalidThickness);
    }
    let lower_level = spec.level - thickness;
    let upper_level = spec.level + thickness;
    if !lower_level.is_finite() || !upper_level.is_finite() {
        return Err(BrepError::InvalidThickness);
    }
    let cell = minus_split.layout.cell;
    if cell != plus_split.layout.cell {
        return Err(BrepError::CellMismatch);
    }
    Ok((cell, lower_level, upper_level))
}

fn offset_index(index: usize, offset: usize) -> Result<usize, BrepError> {
    index.checked_add(offset).ok_or(BrepError::IndexOverflow)
}

fn offset_uses(uses: &[EdgeUse], edge_offset: usize) -> Result<Vec<EdgeUse>, BrepError> {
    let mut shifted = Vec::with_capacity(uses.len());
    for used in uses {
        shifted.push(EdgeUse {
            edge: offset_index(used.edge, edge_offset)?,
            forward: used.forward,
        });
    }
    Ok(shifted)
}

fn offset_face(face: &Face, edge_offset: usize) -> Result<Face, BrepError> {
    let mut inner = Vec::with_capacity(face.inner.len());
    for loop_uses in &face.inner {
        inner.push(offset_uses(loop_uses, edge_offset)?);
    }
    Ok(Face {
        geometry: face.geometry.clone(),
        same_sense: face.same_sense,
        outer: offset_uses(&face.outer, edge_offset)?,
        inner,
    })
}

struct MergedSkins {
    vertices: Vec<Vertex>,
    edges: Vec<Edge>,
    faces: Vec<Face>,
}

fn merge_skins(minus: &Brep, plus: &Brep) -> Result<MergedSkins, BrepError> {
    let vertex_offset = minus.vertices.len();
    let edge_offset = minus.edges.len();
    let mut vertices = minus.vertices.clone();
    vertices.extend_from_slice(&plus.vertices);
    let mut edges = minus.edges.clone();
    for edge in &plus.edges {
        edges.push(Edge {
            start: offset_index(edge.start, vertex_offset)?,
            end: offset_index(edge.end, vertex_offset)?,
            curve: edge.curve.clone(),
        });
    }
    let mut faces = minus.faces.clone();
    for face in &plus.faces {
        faces.push(offset_face(face, edge_offset)?);
    }
    Ok(MergedSkins {
        vertices,
        edges,
        faces,
    })
}

fn collect_boundary_arcs(
    report: &SkinReport,
    edge_offset: usize,
    edges: &[Edge],
    cell: Cell,
) -> Result<Vec<BoundaryArc>, BrepError> {
    let mut arcs = Vec::with_capacity(report.boundary_edges.len());
    for entry in &report.boundary_edges {
        let edge_index = offset_index(entry.edge, edge_offset)?;
        let record = edges.get(edge_index).ok_or(BrepError::TopologyMismatch)?;
        let plane = find_boundary_plane(edge_index, record, cell)?;
        let forward = !entry.forward;
        let (from, to) = if forward {
            (record.start, record.end)
        } else {
            (record.end, record.start)
        };
        arcs.push(BoundaryArc {
            plane,
            edge: edge_index,
            forward,
            from,
            to,
        });
    }
    Ok(arcs)
}

fn find_boundary_plane(edge_index: usize, edge: &Edge, cell: Cell) -> Result<usize, BrepError> {
    let controls = edge.curve.ctrl();
    if controls.is_empty() {
        return Err(BrepError::CapBoundaryNotOnPlane { edge: edge_index });
    }
    let mut matched: Option<usize> = None;
    for axis in 0..3 {
        for (target, side) in [(cell.min[axis], 0_usize), (cell.max[axis], 1_usize)] {
            let on_plane = controls.iter().all(|point| {
                (point[axis] - target).abs() <= planar::coord_plane_tolerance(target, point[axis])
            });
            if on_plane {
                if matched.is_some() {
                    return Err(BrepError::CapBoundaryNotOnPlane { edge: edge_index });
                }
                matched = Some(axis * 2 + side);
            }
        }
    }
    matched.ok_or(BrepError::CapBoundaryNotOnPlane { edge: edge_index })
}

fn box_edge_defs() -> Vec<BoxEdge> {
    let mut defs = Vec::new();
    for a_axis in 0..3 {
        for b_axis in (a_axis + 1)..3 {
            for a_side in 0..2 {
                for b_side in 0..2 {
                    if let Some(edge) = BoxEdge::new(a_axis, a_side, b_axis, b_side) {
                        defs.push(edge);
                    }
                }
            }
        }
    }
    defs
}

fn box_edge_corner_bits(edge: BoxEdge, free_side: usize) -> u8 {
    let mut bits = 0_u8;
    if edge.a_side == 1 {
        bits |= 1 << edge.a_axis;
    }
    if edge.b_side == 1 {
        bits |= 1 << edge.b_axis;
    }
    if free_side == 1 {
        bits |= 1 << edge.free_axis;
    }
    bits
}

fn corner_point(bits: u8, cell: Cell) -> [f64; 3] {
    let mut point = [0.0_f64; 3];
    for axis in 0..3 {
        point[axis] = if bits & (1 << axis) != 0 {
            cell.max[axis]
        } else {
            cell.min[axis]
        };
    }
    point
}

fn event_node_point(
    node: EventNode,
    vertices: &[Vertex],
    cell: Cell,
) -> Result<[f64; 3], BrepError> {
    match node {
        EventNode::Existing(vertex) => vertices
            .get(vertex)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch),
        EventNode::Corner(bits) => Ok(corner_point(bits, cell)),
    }
}

fn classify_boundary_vertices(
    vertices: &[Vertex],
    cell: Cell,
    boundary_vertices: &BTreeSet<usize>,
    edge_events: &mut BTreeMap<BoxEdge, BTreeSet<EventNode>>,
    corner_occupants: &mut BTreeMap<u8, usize>,
) -> Result<(), BrepError> {
    for &vertex in boundary_vertices {
        let point = vertices
            .get(vertex)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch)?;
        let mut fixed = Vec::new();
        for axis in 0..3 {
            let near_min = (point[axis] - cell.min[axis]).abs()
                <= planar::coord_plane_tolerance(cell.min[axis], point[axis]);
            let near_max = (point[axis] - cell.max[axis]).abs()
                <= planar::coord_plane_tolerance(cell.max[axis], point[axis]);
            if near_min && near_max {
                return Err(BrepError::CapBoundaryVertex { vertex });
            }
            if near_min {
                fixed.push((axis, 0_usize));
            } else if near_max {
                fixed.push((axis, 1_usize));
            }
        }
        match fixed.len() {
            0 => return Err(BrepError::CapBoundaryVertex { vertex }),
            1 => {}
            2 => {
                let Some(&(a_axis, a_side)) = fixed.first() else {
                    return Err(BrepError::TopologyMismatch);
                };
                let Some(&(b_axis, b_side)) = fixed.get(1) else {
                    return Err(BrepError::TopologyMismatch);
                };
                let edge = BoxEdge::new(a_axis, a_side, b_axis, b_side)
                    .ok_or(BrepError::TopologyMismatch)?;
                edge_events
                    .entry(edge)
                    .or_default()
                    .insert(EventNode::Existing(vertex));
            }
            3 => {
                let mut bits = 0_u8;
                for &(axis, side) in &fixed {
                    if side == 1 {
                        bits |= 1 << axis;
                    }
                }
                if corner_occupants.insert(bits, vertex).is_some() {
                    return Err(BrepError::CapEventCollision);
                }
            }
            _ => return Err(BrepError::TopologyMismatch),
        }
    }
    Ok(())
}

fn classify_box_edge(
    edge: BoxEdge,
    events: &BTreeSet<EventNode>,
    vertices: &[Vertex],
    cell: Cell,
    spec: &SurfaceSpec<'_>,
    thickness: f64,
) -> Result<Vec<SolidInterval>, BrepError> {
    let mut ordered = Vec::with_capacity(events.len());
    for &node in events {
        let point = event_node_point(node, vertices, cell)?;
        ordered.push((point[edge.free_axis], node));
    }
    ordered.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    let tolerance = planar::event_tolerance(cell.min[edge.free_axis], cell.max[edge.free_axis]);
    for pair in ordered.windows(2) {
        let [left, right] = pair else {
            continue;
        };
        if (right.0 - left.0).abs() <= tolerance {
            return Err(BrepError::CapEventCollision);
        }
    }
    let solid_tolerance = thickness + planar::PLANE_TOLERANCE_FACTOR * thickness.abs().max(1.0);
    let mut intervals = Vec::new();
    for pair in ordered.windows(2) {
        let [left, right] = pair else {
            continue;
        };
        let left_point = event_node_point(left.1, vertices, cell)?;
        let right_point = event_node_point(right.1, vertices, cell)?;
        let midpoint = [
            f64::midpoint(left_point[0], right_point[0]),
            f64::midpoint(left_point[1], right_point[1]),
            f64::midpoint(left_point[2], right_point[2]),
        ];
        let value = spec
            .field
            .eval(midpoint)
            .map_err(|_| BrepError::CapFieldEval)?;
        if !value.is_finite() {
            return Err(BrepError::CapFieldEval);
        }
        if (value - spec.level).abs() <= solid_tolerance {
            intervals.push(SolidInterval {
                edge,
                low: left.1,
                high: right.1,
            });
        }
    }
    Ok(intervals)
}

fn segment_forward(edge: BoxEdge, plane_axis: usize, plane_side: usize) -> bool {
    let (other_axis, other_side) = if plane_axis == edge.a_axis {
        (edge.b_axis, edge.b_side)
    } else {
        (edge.a_axis, edge.a_side)
    };
    let mut normal = [0.0_f64; 3];
    normal[plane_axis] = if plane_side == 1 { 1.0 } else { -1.0 };
    let mut inward = [0.0_f64; 3];
    inward[other_axis] = if other_side == 0 { 1.0 } else { -1.0 };
    let direction = planar::cross(inward, normal);
    direction
        .get(edge.free_axis)
        .copied()
        .is_some_and(|value| value > 0.0)
}

fn interval_vertex(node: EventNode, corner_ids: &BTreeMap<u8, usize>) -> Result<usize, BrepError> {
    match node {
        EventNode::Existing(vertex) => Ok(vertex),
        EventNode::Corner(bits) => corner_ids
            .get(&bits)
            .copied()
            .ok_or(BrepError::TopologyMismatch),
    }
}

fn append_box_segments(
    intervals: &[SolidInterval],
    vertices: &[Vertex],
    corner_ids: &BTreeMap<u8, usize>,
    edges: &mut Vec<Edge>,
    plane_uses: &mut [Vec<DirectedUse>],
) -> Result<(), BrepError> {
    for interval in intervals {
        let low_vertex = interval_vertex(interval.low, corner_ids)?;
        let high_vertex = interval_vertex(interval.high, corner_ids)?;
        let low_point = vertices
            .get(low_vertex)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch)?;
        let high_point = vertices
            .get(high_vertex)
            .map(|record| record.point)
            .ok_or(BrepError::TopologyMismatch)?;
        let curve = BSplineCurve::new(1, SEGMENT_KNOTS.to_vec(), vec![low_point, high_point])
            .map_err(|source| BrepError::CapCurveBuild { source })?;
        let edge_index = edges.len();
        edges.push(Edge {
            start: low_vertex,
            end: high_vertex,
            curve,
        });
        let adjacent = [
            (interval.edge.a_axis, interval.edge.a_side),
            (interval.edge.b_axis, interval.edge.b_side),
        ];
        for (plane_axis, plane_side) in adjacent {
            let forward = segment_forward(interval.edge, plane_axis, plane_side);
            let (from, to) = if forward {
                (low_vertex, high_vertex)
            } else {
                (high_vertex, low_vertex)
            };
            let plane = plane_axis * 2 + plane_side;
            plane_uses
                .get_mut(plane)
                .ok_or(BrepError::TopologyMismatch)?
                .push(DirectedUse {
                    edge: edge_index,
                    forward,
                    from,
                    to,
                });
        }
    }
    Ok(())
}

fn build_cap_faces(
    boundary_arcs: &[BoundaryArc],
    edges: &mut Vec<Edge>,
    vertices: &mut Vec<Vertex>,
    cell: Cell,
    spec: &SurfaceSpec<'_>,
    thickness: f64,
) -> Result<(Vec<Face>, usize), BrepError> {
    let mut plane_uses: Vec<Vec<DirectedUse>> = vec![Vec::new(); 6];
    let mut boundary_vertices = BTreeSet::new();
    for arc in boundary_arcs {
        plane_uses
            .get_mut(arc.plane)
            .ok_or(BrepError::TopologyMismatch)?
            .push(DirectedUse {
                edge: arc.edge,
                forward: arc.forward,
                from: arc.from,
                to: arc.to,
            });
        boundary_vertices.insert(arc.from);
        boundary_vertices.insert(arc.to);
    }
    let mut edge_events: BTreeMap<BoxEdge, BTreeSet<EventNode>> = BTreeMap::new();
    let mut corner_occupants: BTreeMap<u8, usize> = BTreeMap::new();
    classify_boundary_vertices(
        vertices,
        cell,
        &boundary_vertices,
        &mut edge_events,
        &mut corner_occupants,
    )?;
    let mut intervals = Vec::new();
    for edge in box_edge_defs() {
        let mut events = edge_events.remove(&edge).unwrap_or_default();
        for free_side in 0..2 {
            let bits = box_edge_corner_bits(edge, free_side);
            let node = corner_occupants
                .get(&bits)
                .copied()
                .map_or(EventNode::Corner(bits), EventNode::Existing);
            events.insert(node);
        }
        let edge_intervals = classify_box_edge(edge, &events, vertices, cell, spec, thickness)?;
        intervals.extend(edge_intervals);
    }
    let mut needed_corners = BTreeSet::new();
    for interval in &intervals {
        for node in [interval.low, interval.high] {
            if let EventNode::Corner(bits) = node {
                needed_corners.insert(bits);
            }
        }
    }
    let mut corner_ids = corner_occupants;
    for bits in needed_corners {
        if corner_ids.contains_key(&bits) {
            continue;
        }
        let vertex = vertices.len();
        vertices.push(Vertex {
            point: corner_point(bits, cell),
        });
        corner_ids.insert(bits, vertex);
    }
    append_box_segments(&intervals, vertices, &corner_ids, edges, &mut plane_uses)?;
    let segment_count = intervals.len();
    for uses in &mut plane_uses {
        uses.sort_by_key(|used| used.edge);
    }
    let mut cap_faces = Vec::new();
    for axis in 0..3 {
        for side in 0..2 {
            let plane = axis * 2 + side;
            let directed = plane_uses.get(plane).ok_or(BrepError::TopologyMismatch)?;
            let loops = trace_plane_loops(axis, side, directed, edges, vertices)?;
            append_plane_faces(axis, side, &loops, cell, &mut cap_faces)?;
        }
    }
    Ok((cap_faces, segment_count))
}

fn outward_normal(axis: usize, side: usize) -> [f64; 3] {
    let mut normal = [0.0_f64; 3];
    normal[axis] = if side == 1 { 1.0 } else { -1.0 };
    normal
}

fn plane_origin(cell: Cell, axis: usize, side: usize) -> [f64; 3] {
    let mut origin = cell.min;
    origin[axis] = if side == 1 {
        cell.max[axis]
    } else {
        cell.min[axis]
    };
    origin
}

fn trace_plane_loops(
    axis: usize,
    side: usize,
    directed: &[DirectedUse],
    edges: &[Edge],
    vertices: &[Vertex],
) -> Result<Vec<PlaneLoop>, BrepError> {
    let mut outgoing: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut incoming: BTreeMap<usize, usize> = BTreeMap::new();
    let mut nodes = BTreeSet::new();
    for (index, used) in directed.iter().enumerate() {
        outgoing.entry(used.from).or_default().push(index);
        *incoming.entry(used.to).or_insert(0) += 1;
        nodes.insert(used.from);
        nodes.insert(used.to);
    }
    for &node in &nodes {
        let out_count = outgoing.get(&node).map_or(0, Vec::len);
        let in_count = incoming.get(&node).copied().unwrap_or(0);
        if out_count != 1 || in_count != 1 {
            return Err(BrepError::CapLoopInconsistent { axis, side, node });
        }
    }
    let mut next_edge: BTreeMap<usize, usize> = BTreeMap::new();
    for (&node, list) in &outgoing {
        let Some(&edge_index) = list.first() else {
            return Err(BrepError::CapLoopInconsistent { axis, side, node });
        };
        next_edge.insert(node, edge_index);
    }
    let mut visited = vec![false; directed.len()];
    let normal = outward_normal(axis, side);
    let mut loops = Vec::new();
    for start in 0..directed.len() {
        if visited.get(start).copied().unwrap_or(true) {
            continue;
        }
        let mut edge_indices = Vec::new();
        let mut current = start;
        loop {
            if visited.get(current).copied().unwrap_or(true) {
                let node = directed.get(current).map_or(0, |used| used.from);
                return Err(BrepError::CapLoopInconsistent { axis, side, node });
            }
            if let Some(slot) = visited.get_mut(current) {
                *slot = true;
            }
            edge_indices.push(current);
            let used = directed.get(current).ok_or(BrepError::TopologyMismatch)?;
            let Some(&next) = next_edge.get(&used.to) else {
                return Err(BrepError::CapLoopInconsistent {
                    axis,
                    side,
                    node: used.to,
                });
            };
            if next == start {
                break;
            }
            current = next;
        }
        let mut loop_uses = Vec::with_capacity(edge_indices.len());
        for &index in &edge_indices {
            let record = directed.get(index).ok_or(BrepError::TopologyMismatch)?;
            loop_uses.push(EdgeUse {
                edge: record.edge,
                forward: record.forward,
            });
        }
        let points = planar::sample_loop(edges, vertices, &loop_uses)?;
        let area = planar::signed_area(&points, normal);
        if !area.is_finite() || area.abs() <= planar::area_tolerance(&points) {
            return Err(BrepError::CapLoopDegenerate { axis, side });
        }
        loops.push(PlaneLoop {
            uses: loop_uses,
            points,
            area,
        });
    }
    Ok(loops)
}

fn append_plane_faces(
    axis: usize,
    side: usize,
    loops: &[PlaneLoop],
    cell: Cell,
    faces: &mut Vec<Face>,
) -> Result<(), BrepError> {
    let normal = outward_normal(axis, side);
    let origin = plane_origin(cell, axis, side);
    let projected_axes = planar::projection_axes(normal);
    let mut outers = Vec::new();
    let mut holes = Vec::new();
    for (index, plane_loop) in loops.iter().enumerate() {
        if plane_loop.area > 0.0 {
            outers.push(index);
        } else {
            holes.push(index);
        }
    }
    let mut assigned: Vec<Vec<usize>> = vec![Vec::new(); outers.len()];
    for &hole_index in &holes {
        let hole = loops.get(hole_index).ok_or(BrepError::TopologyMismatch)?;
        let Some(&first_point) = hole.points.first() else {
            return Err(BrepError::CapLoopDegenerate { axis, side });
        };
        let point = [first_point[projected_axes.0], first_point[projected_axes.1]];
        let mut chosen: Option<(usize, f64)> = None;
        for (position, &outer_index) in outers.iter().enumerate() {
            let outer = loops.get(outer_index).ok_or(BrepError::TopologyMismatch)?;
            let polygon = planar::project_points(&outer.points, projected_axes);
            if planar::point_in_polygon(point, &polygon) {
                let better = match chosen {
                    None => true,
                    Some((_, best_area)) => outer.area < best_area,
                };
                if better {
                    chosen = Some((position, outer.area));
                }
            }
        }
        let Some((position, _)) = chosen else {
            return Err(BrepError::CapHoleUncontained { axis, side });
        };
        assigned
            .get_mut(position)
            .ok_or(BrepError::TopologyMismatch)?
            .push(hole_index);
    }
    for (position, &outer_index) in outers.iter().enumerate() {
        let outer = loops.get(outer_index).ok_or(BrepError::TopologyMismatch)?;
        let mut inner = Vec::new();
        for &hole_index in assigned.get(position).ok_or(BrepError::TopologyMismatch)? {
            let hole = loops.get(hole_index).ok_or(BrepError::TopologyMismatch)?;
            inner.push(hole.uses.clone());
        }
        faces.push(Face {
            geometry: FaceGeometry::Plane(Plane { origin, normal }),
            same_sense: true,
            outer: outer.uses.clone(),
            inner,
        });
    }
    Ok(())
}

fn rebuild_shells(faces: &[Face], edge_count: usize) -> Result<Vec<Shell>, BrepError> {
    let mut edge_faces: Vec<Vec<usize>> = vec![Vec::new(); edge_count];
    for (face_index, face) in faces.iter().enumerate() {
        for uses in std::iter::once(&face.outer).chain(face.inner.iter()) {
            for used in uses {
                edge_faces
                    .get_mut(used.edge)
                    .ok_or(BrepError::TopologyMismatch)?
                    .push(face_index);
            }
        }
    }
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); faces.len()];
    for connected in &edge_faces {
        if let Some((&first, rest)) = connected.split_first() {
            for &other in rest {
                if other == first {
                    continue;
                }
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
    let mut visited = vec![false; faces.len()];
    let mut shells = Vec::new();
    for start in 0..faces.len() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;
    use tpms_field::{Arena, Field, ParamId};

    fn unit_cell() -> Cell {
        Cell {
            min: [0.0; 3],
            max: [1.0; 3],
        }
    }

    fn vertex(point: [f64; 3]) -> Vertex {
        Vertex { point }
    }

    fn linear_edge_between(start: usize, end: usize, vertices: &[Vertex]) -> Edge {
        let a = vertices.get(start).expect("missing start vertex").point;
        let b = vertices.get(end).expect("missing end vertex").point;
        Edge {
            start,
            end,
            curve: BSplineCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b])
                .expect("linear segment curve"),
        }
    }

    fn constant_field(value: f64) -> Field {
        let mut arena = Arena::new();
        let root = arena.constant(value);
        Field::new(arena, root, Vec::new()).expect("constant field")
    }

    fn failing_field() -> Field {
        let mut arena = Arena::new();
        let root = arena.param(ParamId::new(0));
        Field::new(arena, root, Vec::new()).expect("missing-parameter field")
    }

    #[test]
    fn boundary_plane_matching_rejects_none_and_ambiguous_planes() {
        let cell = unit_cell();
        let exact = Edge {
            start: 0,
            end: 1,
            curve: BSplineCurve::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![[0.0, 0.2, 0.2], [0.0, 0.8, 0.8]],
            )
            .expect("boundary edge"),
        };
        assert_eq!(find_boundary_plane(3, &exact, cell), Ok(0));
        let within_tolerance = Edge {
            start: 0,
            end: 1,
            curve: BSplineCurve::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![[5e-10, 0.2, 0.2], [5e-10, 0.8, 0.8]],
            )
            .expect("near-boundary edge"),
        };
        assert_eq!(find_boundary_plane(4, &within_tolerance, cell), Ok(0));
        let outside = Edge {
            start: 0,
            end: 1,
            curve: BSplineCurve::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![[1e-6, 0.2, 0.2], [1e-6, 0.8, 0.8]],
            )
            .expect("interior edge"),
        };
        assert_eq!(
            find_boundary_plane(5, &outside, cell),
            Err(BrepError::CapBoundaryNotOnPlane { edge: 5 })
        );
        let box_edge = Edge {
            start: 0,
            end: 1,
            curve: BSplineCurve::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![[0.0, 0.0, 0.2], [0.0, 0.0, 0.8]],
            )
            .expect("box-edge segment"),
        };
        assert_eq!(
            find_boundary_plane(6, &box_edge, cell),
            Err(BrepError::CapBoundaryNotOnPlane { edge: 6 })
        );
    }

    #[test]
    fn boundary_vertices_classify_and_reject_unlocated_points() {
        let cell = unit_cell();
        let vertices = vec![
            vertex([0.0, 0.0, 0.5]),
            vertex([1.0, 1.0, 1.0]),
            vertex([0.5, 0.0, 0.5]),
            vertex([0.5, 0.5, 0.5]),
            vertex([0.0, 0.0, 0.0]),
        ];
        let boundary: BTreeSet<usize> = [0, 1, 2, 4].into_iter().collect();
        let mut edge_events: BTreeMap<BoxEdge, BTreeSet<EventNode>> = BTreeMap::new();
        let mut corner_occupants: BTreeMap<u8, usize> = BTreeMap::new();
        classify_boundary_vertices(
            &vertices,
            cell,
            &boundary,
            &mut edge_events,
            &mut corner_occupants,
        )
        .expect("boundary vertices are locatable");
        let edge = BoxEdge::new(0, 0, 1, 0).expect("valid box edge");
        assert_eq!(
            edge_events
                .get(&edge)
                .map(|events| events.iter().copied().collect::<Vec<_>>()),
            Some(vec![EventNode::Existing(0)])
        );
        assert_eq!(corner_occupants.get(&7), Some(&1));
        assert_eq!(corner_occupants.get(&0), Some(&4));
        assert_eq!(corner_occupants.len(), 2);

        let mut bad_edges = BTreeMap::new();
        let mut bad_corners = BTreeMap::new();
        let face_interior: BTreeSet<usize> = [3].into_iter().collect();
        assert_eq!(
            classify_boundary_vertices(
                &vertices,
                cell,
                &face_interior,
                &mut bad_edges,
                &mut bad_corners,
            ),
            Err(BrepError::CapBoundaryVertex { vertex: 3 })
        );
        assert!(bad_edges.is_empty());
        assert!(bad_corners.is_empty());

        let collapsed = Cell {
            min: [0.0, 0.0, 0.0],
            max: [0.0, 1.0, 1.0],
        };
        let ambiguous = vec![vertex([0.0, 0.5, 0.5])];
        let ambiguous_set: BTreeSet<usize> = [0].into_iter().collect();
        assert_eq!(
            classify_boundary_vertices(
                &ambiguous,
                collapsed,
                &ambiguous_set,
                &mut bad_edges,
                &mut bad_corners,
            ),
            Err(BrepError::CapBoundaryVertex { vertex: 0 })
        );
    }

    #[test]
    fn box_edge_intervals_classify_solid_and_typed_failures() {
        let cell = unit_cell();
        let edge = BoxEdge::new(0, 0, 1, 0).expect("valid box edge");
        let corners = vec![vertex([0.0, 0.0, 0.0]), vertex([0.0, 0.0, 1.0])];
        let mut corner_events = BTreeSet::new();
        corner_events.insert(EventNode::Corner(0));
        corner_events.insert(EventNode::Corner(4));
        let field = constant_field(0.2);
        let spec = SurfaceSpec {
            field: &field,
            level: 0.0,
            tol: 1e-10,
        };
        let empty = classify_box_edge(edge, &corner_events, &corners, cell, &spec, 0.1)
            .expect("empty interval classification");
        assert_eq!(empty.len(), 0);
        let solid = classify_box_edge(edge, &corner_events, &corners, cell, &spec, 0.2)
            .expect("solid interval classification");
        assert_eq!(solid.len(), 1);
        let interval = solid.first().expect("solid interval");
        assert_eq!(interval.edge, edge);
        assert_eq!(interval.low, EventNode::Corner(0));
        assert_eq!(interval.high, EventNode::Corner(4));

        let near = vec![
            vertex([0.0, 0.0, 0.0]),
            vertex([0.0, 0.0, 1.0]),
            vertex([0.0, 0.0, 0.5]),
            vertex([0.0, 0.0, 0.5 + 5e-10]),
        ];
        let mut close_events = BTreeSet::new();
        close_events.insert(EventNode::Existing(2));
        close_events.insert(EventNode::Existing(3));
        assert_eq!(
            classify_box_edge(edge, &close_events, &near, cell, &spec, 0.2),
            Err(BrepError::CapEventCollision)
        );

        let failing = failing_field();
        let failing_spec = SurfaceSpec {
            field: &failing,
            level: 0.0,
            tol: 1e-10,
        };
        let interval_events: BTreeSet<EventNode> = [EventNode::Existing(0), EventNode::Existing(1)]
            .into_iter()
            .collect();
        assert_eq!(
            classify_box_edge(edge, &interval_events, &corners, cell, &failing_spec, 0.5,),
            Err(BrepError::CapFieldEval)
        );
    }

    #[test]
    fn segment_orientation_is_geometric_and_opposite_on_adjacent_planes() {
        let lower = BoxEdge::new(0, 0, 1, 0).expect("valid box edge");
        assert!(segment_forward(lower, 0, 0));
        assert!(!segment_forward(lower, 1, 0));
        let upper = BoxEdge::new(0, 1, 1, 0).expect("valid box edge");
        assert!(!segment_forward(upper, 0, 1));
        assert!(segment_forward(upper, 1, 0));
        for edge in box_edge_defs() {
            let first = segment_forward(edge, edge.a_axis, edge.a_side);
            let second = segment_forward(edge, edge.b_axis, edge.b_side);
            assert_ne!(first, second, "adjacent planes traverse edge oppositely");
        }
    }

    #[test]
    fn plane_loop_tracing_accepts_triangles_and_rejects_bad_graphs() -> Result<(), BrepError> {
        let vertices = vec![
            vertex([0.0, 0.0, 0.0]),
            vertex([1.0, 0.0, 0.0]),
            vertex([0.0, 1.0, 0.0]),
        ];
        let edges = vec![
            linear_edge_between(0, 1, &vertices),
            linear_edge_between(1, 2, &vertices),
            linear_edge_between(2, 0, &vertices),
        ];
        let directed = vec![
            DirectedUse {
                edge: 0,
                forward: true,
                from: 0,
                to: 1,
            },
            DirectedUse {
                edge: 1,
                forward: true,
                from: 1,
                to: 2,
            },
            DirectedUse {
                edge: 2,
                forward: true,
                from: 2,
                to: 0,
            },
        ];
        let loops = trace_plane_loops(2, 1, &directed, &edges, &vertices)?;
        assert_eq!(loops.len(), 1);
        let triangle = loops.first().expect("triangle loop");
        assert!((triangle.area - 0.5).abs() <= 1e-12);
        assert_eq!(triangle.uses.len(), 3);

        let pair_vertices = vec![vertex([0.0, 0.0, 0.0]), vertex([1.0, 0.0, 0.0])];
        let pair_edges = vec![
            linear_edge_between(0, 1, &pair_vertices),
            linear_edge_between(1, 0, &pair_vertices),
        ];
        let out_and_back = vec![
            DirectedUse {
                edge: 0,
                forward: true,
                from: 0,
                to: 1,
            },
            DirectedUse {
                edge: 1,
                forward: true,
                from: 1,
                to: 0,
            },
        ];
        assert_eq!(
            trace_plane_loops(2, 1, &out_and_back, &pair_edges, &pair_vertices),
            Err(BrepError::CapLoopDegenerate { axis: 2, side: 1 })
        );

        let branching = vec![
            DirectedUse {
                edge: 0,
                forward: true,
                from: 0,
                to: 1,
            },
            DirectedUse {
                edge: 1,
                forward: true,
                from: 0,
                to: 2,
            },
        ];
        assert_eq!(
            trace_plane_loops(2, 1, &branching, &edges, &vertices),
            Err(BrepError::CapLoopInconsistent {
                axis: 2,
                side: 1,
                node: 0,
            })
        );
        Ok(())
    }

    fn polygon_loop(points: &[[f64; 3]], area: f64, edge: usize) -> PlaneLoop {
        PlaneLoop {
            uses: vec![EdgeUse {
                edge,
                forward: true,
            }],
            points: points.to_vec(),
            area,
        }
    }

    #[test]
    fn new_assembly_and_cap_errors_display_without_sources() {
        let cases = [
            (
                BrepError::InvalidThickness,
                "sheet thickness must be finite, positive and have finite offsets",
            ),
            (BrepError::InvalidLevel, "sheet centre level must be finite"),
            (
                BrepError::CellMismatch,
                "skin splits use different layout cells",
            ),
            (
                BrepError::CapBoundaryNotOnPlane { edge: 7 },
                "boundary edge 7 does not lie on exactly one box face",
            ),
            (
                BrepError::CapBoundaryVertex { vertex: 3 },
                "boundary vertex 3 does not lie on a box face",
            ),
            (
                BrepError::CapEventCollision,
                "two distinct box-edge events coincide within tolerance",
            ),
            (
                BrepError::CapFieldEval,
                "field evaluation failed while classifying a box-edge interval",
            ),
            (
                BrepError::CapLoopInconsistent {
                    axis: 2,
                    side: 1,
                    node: 4,
                },
                "cap graph on axis 2 side 1 is inconsistent at node 4",
            ),
            (
                BrepError::CapLoopDegenerate { axis: 0, side: 1 },
                "cap loop on axis 0 side 1 is degenerate",
            ),
            (
                BrepError::CapHoleUncontained { axis: 1, side: 0 },
                "cap hole on axis 1 side 0 lies in no outer loop",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
            assert!(error.source().is_none(), "error {error} has no source");
        }
    }

    #[test]
    fn planar_errors_display_and_cap_curve_errors_keep_sources() {
        let cases = [
            (
                BrepError::InvalidPlaneNormal { face: 2 },
                "face 2 plane normal is not a finite unit vector",
            ),
            (
                BrepError::FaceVertexOffPlane { face: 2, vertex: 5 },
                "face 2 vertex 5 is off the face plane",
            ),
            (
                BrepError::FaceEdgeOffPlane { face: 2, edge: 8 },
                "face 2 edge 8 has a control point off the face plane",
            ),
            (
                BrepError::DegeneratePlanarLoop {
                    face: 2,
                    loop_index: 1,
                },
                "face 2 loop 1 has zero or degenerate area",
            ),
            (
                BrepError::PlanarLoopOrientation {
                    face: 2,
                    loop_index: 0,
                },
                "face 2 loop 0 has the wrong planar orientation",
            ),
            (
                BrepError::PlanarHoleNotContained {
                    face: 2,
                    loop_index: 1,
                },
                "face 2 inner loop 1 is not contained in the outer loop",
            ),
            (
                BrepError::InnerLoopsOnSplineFace { face: 2 },
                "face 2 is a B-spline face with inner loops",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
            assert!(error.source().is_none(), "error {error} has no source");
        }

        let source = tpms_fit::SplineError::NonFiniteParameter;
        let build = BrepError::CapCurveBuild { source };
        assert_eq!(
            build.to_string(),
            format!("box-edge segment B-spline construction failed: {source}")
        );
        assert_eq!(
            std::error::Error::source(&build).map(ToString::to_string),
            Some(source.to_string())
        );
        let eval = BrepError::CapCurveEval { edge: 9, source };
        assert_eq!(
            eval.to_string(),
            format!("cap curve 9 evaluation failed: {source}")
        );
        assert_eq!(
            std::error::Error::source(&eval).map(ToString::to_string),
            Some(source.to_string())
        );
    }

    #[test]
    fn hole_loops_attach_to_the_smallest_containing_outer_loop() -> Result<(), BrepError> {
        let cell = Cell {
            min: [0.0; 3],
            max: [4.0; 3],
        };
        let outer_large = polygon_loop(
            &[
                [0.0, 0.0, 4.0],
                [4.0, 0.0, 4.0],
                [4.0, 4.0, 4.0],
                [0.0, 4.0, 4.0],
            ],
            16.0,
            0,
        );
        let outer_small = polygon_loop(
            &[
                [0.0, 0.0, 4.0],
                [1.0, 0.0, 4.0],
                [1.0, 1.0, 4.0],
                [0.0, 1.0, 4.0],
            ],
            1.0,
            1,
        );
        let hole = polygon_loop(
            &[
                [0.25, 0.75, 4.0],
                [0.75, 0.75, 4.0],
                [0.75, 0.25, 4.0],
                [0.25, 0.25, 4.0],
            ],
            -0.25,
            2,
        );
        let loops = vec![outer_large, outer_small, hole];
        let mut faces = Vec::new();
        append_plane_faces(2, 1, &loops, cell, &mut faces)?;
        assert_eq!(faces.len(), 2);
        let first = faces.first().expect("large cap face");
        assert_eq!(
            first.outer,
            vec![EdgeUse {
                edge: 0,
                forward: true
            }]
        );
        assert_eq!(first.inner.len(), 0);
        let second = faces.get(1).expect("small cap face");
        assert_eq!(
            second.outer,
            vec![EdgeUse {
                edge: 1,
                forward: true
            }]
        );
        assert_eq!(
            second.inner,
            vec![vec![EdgeUse {
                edge: 2,
                forward: true
            }]]
        );
        assert!(second.same_sense);
        let FaceGeometry::Plane(plane) = second.geometry else {
            panic!("expected planar cap face");
        };
        assert_eq!(plane.origin, [0.0, 0.0, 4.0]);
        assert_eq!(plane.normal, [0.0, 0.0, 1.0]);

        let uncontained = vec![
            polygon_loop(
                &[
                    [0.0, 0.0, 4.0],
                    [1.0, 0.0, 4.0],
                    [1.0, 1.0, 4.0],
                    [0.0, 1.0, 4.0],
                ],
                1.0,
                0,
            ),
            polygon_loop(
                &[
                    [2.0, 3.0, 4.0],
                    [3.0, 3.0, 4.0],
                    [3.0, 2.0, 4.0],
                    [2.0, 2.0, 4.0],
                ],
                -1.0,
                1,
            ),
        ];
        let mut rejected = Vec::new();
        assert_eq!(
            append_plane_faces(2, 1, &uncontained, cell, &mut rejected),
            Err(BrepError::CapHoleUncontained { axis: 2, side: 1 })
        );
        assert_eq!(rejected.len(), 0);
        Ok(())
    }
}
