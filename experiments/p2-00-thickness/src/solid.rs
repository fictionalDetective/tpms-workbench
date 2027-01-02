// SPDX-License-Identifier: Apache-2.0

//! P2-00 throwaway prototype: generic implicit-solid cell caps.
//!
//! Adapted from `crates/tpms-brep/src/sheet.rs` (D-027) to cap the zero set of
//! an arbitrary physical field `g` that is negative inside the solid and
//! positive outside. Kept outside the cargo workspace as required by the
//! P2-00 spike card.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use tpms_brep::{
    Brep, BrepError, Edge, EdgeUse, Face, FaceGeometry, Plane, Shell, SkinReport, SkinSide, Vertex,
    assemble_skin, validate_brep, validate_skin_assembly,
};
use tpms_field::Field;
use tpms_fit::{BSplineCurve, FitOpts};
use tpms_trace::{Cell, SplitLayout, SurfaceSpec};

use crate::planar;

const SEGMENT_KNOTS: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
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

/// Result of assembling one closed true-thickness shell cell.
pub struct ShellCell {
    pub brep: Brep,
    pub cell: Cell,
    pub degree: usize,
    pub control_points: usize,
    pub max_error: f64,
    pub cap_faces: usize,
    pub box_edge_segments: usize,
    pub skin_faces: usize,
    pub shells: usize,
}

/// Assembles the closed shell `{p : minus(p) >= 0 and plus(p) <= 0}` in one
/// periodic cell.
///
/// `minus_spec` is the lower offset sheet (`f - c + h = 0`, outward normal
/// `-grad`), assembled with [`SkinSide::Minus`]; `plus_spec` is the upper
/// offset sheet (`f - c - h = 0`, outward normal `+grad`), assembled with
/// [`SkinSide::Plus`]. Both skins are validated, then box-edge segments and
/// planar caps close the finite cell. [`validate_brep`] checks the result.
pub fn assemble_shell_cell(
    minus_spec: &SurfaceSpec<'_>,
    minus_split: &SplitLayout,
    plus_spec: &SurfaceSpec<'_>,
    plus_split: &SplitLayout,
    opts: &FitOpts,
) -> Result<ShellCell, BrepError> {
    if !minus_spec.level.is_finite() || !plus_spec.level.is_finite() {
        return Err(BrepError::InvalidLevel);
    }
    let cell = minus_split.layout.cell;
    if cell != plus_split.layout.cell {
        return Err(BrepError::CellMismatch);
    }
    let minus = assemble_skin(minus_spec, minus_split, SkinSide::Minus, opts)?;
    let plus = assemble_skin(plus_spec, plus_split, SkinSide::Plus, opts)?;
    let minus_report = validate_skin_assembly(&minus)?;
    let plus_report = validate_skin_assembly(&plus)?;
    let merged = merge_skins(&minus.brep, &plus.brep)?;
    let mut vertices = merged.vertices;
    let mut edges = merged.edges;
    let mut base_faces = merged.faces;
    let skin_faces = base_faces.len();
    let plus_edge_offset = minus.brep.edges.len();
    let mut boundary_arcs = collect_boundary_arcs(&minus_report, 0, &edges, cell)?;
    let plus_arcs = collect_boundary_arcs(&plus_report, plus_edge_offset, &edges, cell)?;
    boundary_arcs.extend(plus_arcs);
    let (cap_faces, box_edge_segments) = build_cap_faces(
        &boundary_arcs,
        &mut edges,
        &mut vertices,
        cell,
        minus_spec.field,
        plus_spec.field,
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
    let shell_count = brep.shells.len();
    Ok(ShellCell {
        brep,
        cell,
        degree: opts.degree,
        control_points: minus.control_points.max(plus.control_points),
        max_error: minus.max_error.max(plus.max_error),
        cap_faces: cap_face_count,
        box_edge_segments,
        skin_faces,
        shells: shell_count,
    })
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
    minus_field: &Field,
    plus_field: &Field,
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
    const SOLID_TOLERANCE: f64 = 1e-12;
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
        let minus_value = minus_field
            .eval(midpoint)
            .map_err(|_| BrepError::CapFieldEval)?;
        let plus_value = plus_field
            .eval(midpoint)
            .map_err(|_| BrepError::CapFieldEval)?;
        if !minus_value.is_finite() || !plus_value.is_finite() {
            return Err(BrepError::CapFieldEval);
        }
        if plus_value <= SOLID_TOLERANCE && minus_value >= -SOLID_TOLERANCE {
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
    minus_field: &Field,
    plus_field: &Field,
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
        let edge_intervals =
            classify_box_edge(edge, &events, vertices, cell, minus_field, plus_field)?;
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
