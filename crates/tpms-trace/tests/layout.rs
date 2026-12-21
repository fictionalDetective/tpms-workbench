// SPDX-License-Identifier: Apache-2.0

//! P1-08: periodic cut-plane layout builder tests.
//!
//! The gyroid phase cell pins the eight vertices, twenty-four traced arcs,
//! eight clockwise hexagonal faces, sub-box classification and prototype dart
//! order. Validation, typed failures, error formatting, defaults,
//! determinism and Schwarz P/D smoke checks cover the remaining contract.

use std::collections::BTreeSet;
use std::error::Error;
use std::f64::consts::{FRAC_PI_2, TAU};

use tpms_field::{Arena, Axis, EvalError, ExprError, ExprId, Field, ParamId, Preset};
use tpms_trace::{
    Cell, DEFAULT_LAYOUT_LINE_SCAN, DEFAULT_LAYOUT_VERTEX_TOLERANCE, DEFAULT_MIN_GRADIENT,
    DEFAULT_TRACE_INITIAL_STEP, DEFAULT_TRACE_MAX_CORRECTIONS, DEFAULT_TRACE_MAX_STEP,
    DEFAULT_TRACE_MAX_STEPS, DEFAULT_TRACE_MAX_TURN, DEFAULT_TRACE_MIN_STEP, Dart, Layout,
    LayoutEdge, LayoutError, LayoutFace, LayoutOpts, Plane, SurfaceSpec, TraceError, build_layout,
};

fn field_from_root(build: impl FnOnce(&mut Arena) -> ExprId) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn field_for_preset(preset: Preset) -> Result<Field, ExprError> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Field::new(arena, root, Vec::new())
}

fn dart(edge: usize, forward: bool) -> Dart {
    Dart { edge, forward }
}

fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

fn cell_periods(cell: Cell) -> [f64; 3] {
    [
        cell.max[0] - cell.min[0],
        cell.max[1] - cell.min[1],
        cell.max[2] - cell.min[2],
    ]
}

fn cut_offsets(cell: Cell, axis: usize) -> Result<[f64; 2], Box<dyn Error>> {
    let index = axis;
    let min = *cell
        .min
        .get(index)
        .ok_or_else(|| format!("missing cell minimum for axis {axis}"))?;
    let max = *cell
        .max
        .get(index)
        .ok_or_else(|| format!("missing cell maximum for axis {axis}"))?;
    Ok([min, min + 0.5 * (max - min)])
}

fn periodic_residual(value: f64, target: f64, period: f64) -> f64 {
    let difference = value - target;
    difference - (difference / period).round() * period
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

fn subtract3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(vector: [f64; 3]) -> f64 {
    vector[0].hypot(vector[1]).hypot(vector[2])
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tolerance * scale,
        "{label}: actual {actual:?} expected {expected:?}"
    );
}

fn assert_tangent(tangent: [f64; 3], fixed: usize, label: &str) {
    assert!(
        tangent.iter().all(|component| component.is_finite()),
        "{label}: non-finite tangent {tangent:?}"
    );
    assert_close(
        norm3(tangent),
        1.0,
        1e-12,
        &format!("{label}: tangent norm"),
    );
    assert_eq!(
        tangent.get(fixed).copied(),
        Some(0.0),
        "{label}: tangent must be parallel to the cut plane"
    );
}

struct FaceCheck<'a> {
    cell: Cell,
    face: &'a LayoutFace,
    label: &'a str,
    join_tolerance: f64,
    centroid: [f64; 3],
}

fn assert_edge(
    layout: &Layout,
    edge_index: usize,
    spec: &SurfaceSpec<'_>,
    opts: &LayoutOpts,
) -> Result<(), Box<dyn Error>> {
    let edge = layout
        .edges
        .get(edge_index)
        .ok_or_else(|| format!("missing edge {edge_index}"))?;
    let label = format!("edge {edge_index}");
    let fixed = axis_index(edge.plane.axis);
    let offsets = cut_offsets(layout.cell, fixed)?;
    assert!(
        offsets
            .iter()
            .any(|offset| edge.plane.offset.to_bits() == offset.to_bits()),
        "{label}: plane offset {:?} is not a cut plane",
        edge.plane.offset
    );
    assert!(!edge.curve.closed, "{label}: layout arcs are open");
    assert_eq!(
        edge.curve.points.len(),
        edge.curve.arc_lengths.len(),
        "{label}: point/arc-length length mismatch"
    );
    assert!(
        edge.curve.points.len() >= 2,
        "{label}: fewer than two points"
    );

    let start = layout
        .vertices
        .get(edge.start)
        .ok_or_else(|| format!("{label}: missing start vertex {}", edge.start))?;
    let end = layout
        .vertices
        .get(edge.end)
        .ok_or_else(|| format!("{label}: missing end vertex {}", edge.end))?;
    let first = edge
        .curve
        .points
        .first()
        .ok_or("missing first edge point")?;
    let last = edge.curve.points.last().ok_or("missing last edge point")?;
    assert_eq!(
        *first, start.point,
        "{label}: curve does not start at the exact start vertex"
    );
    let end_tolerance = opts.vertex_tolerance.max(1e-9);
    for (axis, period) in cell_periods(layout.cell).iter().enumerate() {
        let residual = periodic_residual(
            *last.get(axis).ok_or("missing end coordinate in curve")?,
            *end.point
                .get(axis)
                .ok_or("missing end coordinate in vertex")?,
            *period,
        );
        assert!(
            residual.abs() <= end_tolerance,
            "{label}: end image axis {axis} residual {residual:e} exceeds {end_tolerance:e}"
        );
    }

    let first_arc = edge
        .curve
        .arc_lengths
        .first()
        .copied()
        .ok_or("missing first arc length")?;
    assert_eq!(first_arc, 0.0, "{label}: first arc length");
    assert_edge_points(edge, &label, fixed, spec, opts)?;
    assert_edge_arc_increments(edge, &label)?;
    assert_edge_tangents(edge, &label, fixed, *first, *last)?;
    Ok(())
}

fn assert_edge_points(
    edge: &LayoutEdge,
    label: &str,
    fixed: usize,
    spec: &SurfaceSpec<'_>,
    opts: &LayoutOpts,
) -> Result<(), Box<dyn Error>> {
    for (point_index, point) in edge.curve.points.iter().enumerate() {
        assert!(
            point.iter().all(|coordinate| coordinate.is_finite()),
            "{label}: non-finite point {point_index}"
        );
        assert_eq!(
            point.get(fixed).copied(),
            Some(edge.plane.offset),
            "{label}: point {point_index} left the cut plane"
        );
        let value = spec.field.eval(*point)?;
        assert!(
            value.is_finite(),
            "{label}: non-finite field at point {point_index}"
        );
        let gradient = spec.field.grad(*point)?;
        assert!(
            gradient.iter().all(|component| component.is_finite()),
            "{label}: non-finite gradient at point {point_index}"
        );
        let [gx, gy, gz] = gradient;
        let (gu, gv) = match edge.plane.axis {
            Axis::X => (gy, gz),
            Axis::Y => (gx, gz),
            Axis::Z => (gx, gy),
        };
        let gradient_norm = gu.hypot(gv);
        assert!(
            gradient_norm.is_finite() && gradient_norm >= opts.min_gradient,
            "{label}: in-plane gradient norm {gradient_norm:e} at point {point_index}"
        );
        let estimated = (value - spec.level).abs() / gradient_norm;
        assert!(
            estimated < spec.tol,
            "{label}: point {point_index} estimated distance {estimated:e} >= tol {:e}",
            spec.tol
        );
    }
    Ok(())
}

fn assert_edge_arc_increments(edge: &LayoutEdge, label: &str) -> Result<(), Box<dyn Error>> {
    for (segment_index, pair) in edge.curve.points.windows(2).enumerate() {
        let [from, to] = pair else {
            continue;
        };
        let previous = edge
            .curve
            .arc_lengths
            .get(segment_index)
            .copied()
            .ok_or("missing arc length")?;
        let current = edge
            .curve
            .arc_lengths
            .get(segment_index + 1)
            .copied()
            .ok_or("missing arc length")?;
        assert!(current.is_finite(), "{label}: non-finite arc length");
        assert_close(
            current - previous,
            distance3(*from, *to),
            1e-12,
            &format!("{label}: arc increment {segment_index}"),
        );
    }
    Ok(())
}

fn assert_edge_tangents(
    edge: &LayoutEdge,
    label: &str,
    fixed: usize,
    first: [f64; 3],
    last: [f64; 3],
) -> Result<(), Box<dyn Error>> {
    assert_tangent(edge.start_tangent, fixed, &format!("{label}: start"));
    assert_tangent(edge.end_tangent, fixed, &format!("{label}: end"));
    let second = edge
        .curve
        .points
        .get(1)
        .ok_or("missing second edge point")?;
    let start_chord = subtract3(*second, first);
    let start_alignment = dot3(start_chord, edge.start_tangent) / norm3(start_chord);
    assert!(
        start_alignment > 0.5,
        "{label}: start tangent alignment {start_alignment} is not leaving the vertex"
    );
    let previous = edge
        .curve
        .points
        .get(edge.curve.points.len() - 2)
        .ok_or("missing penultimate edge point")?;
    let end_chord = subtract3(*previous, last);
    let end_alignment = dot3(end_chord, edge.end_tangent) / norm3(end_chord);
    assert!(
        end_alignment > 0.5,
        "{label}: end tangent alignment {end_alignment} is not leaving the vertex"
    );
    Ok(())
}

fn assert_face(
    layout: &Layout,
    face_index: usize,
    spec: &SurfaceSpec<'_>,
    opts: &LayoutOpts,
    dart_use: &mut [[usize; 2]],
) -> Result<(), Box<dyn Error>> {
    let face = layout
        .faces
        .get(face_index)
        .ok_or_else(|| format!("missing face {face_index}"))?;
    let label = format!("face {face_index}");
    assert!(!face.darts.is_empty(), "{label}: empty face cycle");
    for bit in face.sub_box {
        assert!(bit < 2, "{label}: invalid sub-box bit {bit}");
    }
    for dart in &face.darts {
        let slot = usize::from(!dart.forward);
        let counts = dart_use
            .get_mut(dart.edge)
            .ok_or_else(|| format!("{label}: dart references missing edge {}", dart.edge))?;
        let count = counts
            .get_mut(slot)
            .ok_or_else(|| format!("{label}: missing dart direction slot"))?;
        *count += 1;
    }

    let join_tolerance = opts.vertex_tolerance.max(1e-12);
    let mut segments = assemble_face_segments(layout, face, &label, join_tolerance)?;
    let centroid = boundary_centroid(&segments, &label);
    let check = FaceCheck {
        cell: layout.cell,
        face,
        label: &label,
        join_tolerance,
        centroid,
    };
    unwrap_face_to_sub_box(&check, &mut segments);
    assert_face_contained(&check, &segments);
    let boundary = boundary_loop(&segments, check.label)?;
    assert_face_orientation(&check, spec, &boundary)?;
    Ok(())
}

fn assemble_face_segments(
    layout: &Layout,
    face: &LayoutFace,
    label: &str,
    join_tolerance: f64,
) -> Result<Vec<Vec<[f64; 3]>>, Box<dyn Error>> {
    let periods = cell_periods(layout.cell);
    let mut segments: Vec<Vec<[f64; 3]>> = Vec::with_capacity(face.darts.len());
    let mut previous_end: Option<[f64; 3]> = None;
    let mut first_start: Option<[f64; 3]> = None;
    for dart in &face.darts {
        let edge = layout
            .edges
            .get(dart.edge)
            .ok_or_else(|| format!("{label}: missing edge {}", dart.edge))?;
        let mut points = edge.curve.points.clone();
        if !dart.forward {
            points.reverse();
        }
        let start = *points.first().ok_or("missing dart start")?;
        if let Some(previous) = previous_end {
            let mut shift = [0.0; 3];
            for (axis, period) in periods.iter().enumerate() {
                let turns = (previous[axis] - start[axis]) / *period;
                shift[axis] = turns.round() * *period;
            }
            for point in &mut points {
                for (axis, value) in point.iter_mut().enumerate() {
                    *value += shift[axis];
                }
            }
            let joined = *points.first().ok_or("missing joined start")?;
            assert!(
                distance3(joined, previous) <= join_tolerance,
                "{label}: dart join gap {:e} exceeds {join_tolerance:e}",
                distance3(joined, previous)
            );
        } else {
            first_start = Some(start);
        }
        previous_end = points.last().copied();
        segments.push(points);
    }
    let first = first_start.ok_or("missing face start")?;
    let last = previous_end.ok_or("missing face end")?;
    for (axis, period) in periods.iter().enumerate() {
        let residual = periodic_residual(last[axis], first[axis], *period);
        assert!(
            residual.abs() <= join_tolerance,
            "{label}: closure residual on axis {axis} is {residual:e}"
        );
    }
    Ok(segments)
}

fn boundary_centroid(segments: &[Vec<[f64; 3]>], label: &str) -> [f64; 3] {
    let mut weighted = [0.0; 3];
    let mut total = 0.0;
    for segment in segments {
        for pair in segment.windows(2) {
            let [from, to] = pair else {
                continue;
            };
            let length = distance3(*from, *to);
            if length > 0.0 {
                total += length;
                for axis in 0..3 {
                    weighted[axis] += length * 0.5 * (from[axis] + to[axis]);
                }
            }
        }
    }
    assert!(total > 0.0, "{label}: zero boundary length");
    [
        weighted[0] / total,
        weighted[1] / total,
        weighted[2] / total,
    ]
}

fn unwrap_face_to_sub_box(check: &FaceCheck<'_>, segments: &mut [Vec<[f64; 3]>]) {
    let periods = cell_periods(check.cell);
    let mut fundamental = [0.0; 3];
    for (axis, period) in periods.iter().enumerate() {
        let relative = (check.centroid[axis] - check.cell.min[axis]).rem_euclid(*period);
        let expected_bit = usize::from(relative > 0.5 * *period);
        assert_eq!(
            check.face.sub_box[axis], expected_bit,
            "{}: sub-box bit mismatch on axis {axis}",
            check.label
        );
        fundamental[axis] = check.cell.min[axis] + relative;
    }
    let mut shift = [0.0; 3];
    for (axis, period) in periods.iter().enumerate() {
        let turns = (fundamental[axis] - check.centroid[axis]) / *period;
        shift[axis] = turns.round() * *period;
    }
    for segment in segments {
        for point in segment {
            for axis in 0..3 {
                point[axis] += shift[axis];
            }
        }
    }
}

fn assert_face_contained(check: &FaceCheck<'_>, segments: &[Vec<[f64; 3]>]) {
    let periods = cell_periods(check.cell);
    for segment in segments {
        for (axis, period) in periods.iter().enumerate() {
            let low = if check.face.sub_box[axis] == 0 {
                check.cell.min[axis]
            } else {
                check.cell.min[axis] + 0.5 * *period
            };
            let high = if check.face.sub_box[axis] == 0 {
                check.cell.min[axis] + 0.5 * *period
            } else {
                check.cell.max[axis]
            };
            for point in segment {
                let value = point[axis];
                assert!(
                    value.is_finite()
                        && value >= low - check.join_tolerance
                        && value <= high + check.join_tolerance,
                    "{}: coordinate {value} on axis {axis} outside [{low}, {high}]",
                    check.label
                );
            }
        }
    }
}

fn boundary_loop(segments: &[Vec<[f64; 3]>], label: &str) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    let mut boundary: Vec<[f64; 3]> = Vec::new();
    for (segment_index, segment) in segments.iter().enumerate() {
        for (point_index, point) in segment.iter().enumerate() {
            if segment_index > 0 && point_index == 0 {
                continue;
            }
            boundary.push(*point);
        }
    }
    if boundary.is_empty() {
        return Err(format!("{label}: missing face boundary").into());
    }
    Ok(boundary)
}

fn assert_face_orientation(
    check: &FaceCheck<'_>,
    spec: &SurfaceSpec<'_>,
    boundary: &[[f64; 3]],
) -> Result<(), Box<dyn Error>> {
    let base = *boundary.first().ok_or("missing face boundary")?;
    let mut area_vector = [0.0; 3];
    for pair in boundary.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        let cross = cross3(subtract3(*from, base), subtract3(*to, base));
        for axis in 0..3 {
            area_vector[axis] += 0.5 * cross[axis];
        }
    }
    let area_norm = norm3(area_vector);
    assert!(area_norm > 1e-12, "{}: zero area vector", check.label);
    let mut average_normal = [0.0; 3];
    for point in boundary {
        let gradient = spec.field.grad(*point)?;
        let gradient_norm = norm3(gradient);
        assert!(
            gradient_norm > 0.0,
            "{}: zero gradient on boundary",
            check.label
        );
        for axis in 0..3 {
            average_normal[axis] += gradient[axis] / gradient_norm;
        }
    }
    let normal_norm = norm3(average_normal);
    assert!(
        normal_norm > 1e-12,
        "{}: cancelled average normal",
        check.label
    );
    let orientation = dot3(area_vector, average_normal) / (area_norm * normal_norm);
    assert!(
        orientation < -0.5,
        "{}: boundary orientation cosine {orientation} is not clockwise from +grad f",
        check.label
    );
    Ok(())
}

fn assert_layout(
    layout: &Layout,
    spec: &SurfaceSpec<'_>,
    opts: &LayoutOpts,
) -> Result<(), Box<dyn Error>> {
    for (vertex_index, vertex) in layout.vertices.iter().enumerate() {
        assert!(
            vertex.point.iter().all(|coordinate| coordinate.is_finite()),
            "vertex {vertex_index}: non-finite point {:?}",
            vertex.point
        );
    }
    for edge_index in 0..layout.edges.len() {
        assert_edge(layout, edge_index, spec, opts)?;
    }
    let mut dart_use = vec![[0_usize; 2]; layout.edges.len()];
    for face_index in 0..layout.faces.len() {
        assert_face(layout, face_index, spec, opts, &mut dart_use)?;
    }
    for (edge_index, counts) in dart_use.iter().enumerate() {
        assert_eq!(
            *counts,
            [1, 1],
            "edge {edge_index}: darts must be used once per direction, got {counts:?}"
        );
    }
    Ok(())
}

fn missing_parameter_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.add(x, parameter);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn gyroid_inputs() -> Result<(Field, Cell, LayoutOpts), Box<dyn Error>> {
    let field = field_for_preset(Preset::Gyroid)?;
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    Ok((field, cell, LayoutOpts::default()))
}

fn expected_gyroid_faces() -> [([Dart; 6], [usize; 3]); 8] {
    [
        (
            [
                dart(0, true),
                dart(19, true),
                dart(14, true),
                dart(6, false),
                dart(21, false),
                dart(8, false),
            ],
            [1, 1, 0],
        ),
        (
            [
                dart(0, false),
                dart(17, true),
                dart(11, true),
                dart(6, true),
                dart(23, false),
                dart(13, false),
            ],
            [0, 1, 0],
        ),
        (
            [
                dart(1, true),
                dart(18, true),
                dart(15, true),
                dart(7, false),
                dart(20, false),
                dart(9, false),
            ],
            [0, 0, 1],
        ),
        (
            [
                dart(1, false),
                dart(16, true),
                dart(10, true),
                dart(7, true),
                dart(22, false),
                dart(12, false),
            ],
            [1, 0, 1],
        ),
        (
            [
                dart(2, true),
                dart(22, true),
                dart(14, false),
                dart(4, false),
                dart(16, false),
                dart(8, true),
            ],
            [1, 0, 0],
        ),
        (
            [
                dart(2, false),
                dart(20, true),
                dart(11, false),
                dart(4, true),
                dart(18, false),
                dart(13, true),
            ],
            [0, 0, 0],
        ),
        (
            [
                dart(3, true),
                dart(23, true),
                dart(15, false),
                dart(5, false),
                dart(17, false),
                dart(9, true),
            ],
            [0, 1, 1],
        ),
        (
            [
                dart(3, false),
                dart(21, true),
                dart(10, false),
                dart(5, true),
                dart(19, false),
                dart(12, true),
            ],
            [1, 1, 1],
        ),
    ]
}

fn assert_gyroid_vertices(layout: &Layout, cell: Cell) -> Result<(), Box<dyn Error>> {
    assert_eq!(layout.vertices.len(), 8, "gyroid cell vertices");
    let mut vertex_bits = BTreeSet::new();
    for (vertex_index, vertex) in layout.vertices.iter().enumerate() {
        let mut bits = [0_usize; 3];
        for (axis, bit) in bits.iter_mut().enumerate() {
            let cuts = cut_offsets(cell, axis)?;
            let coordinate = *vertex.point.get(axis).ok_or("missing vertex coordinate")?;
            let low_matches = coordinate.to_bits() == cuts[0].to_bits();
            let high_matches = coordinate.to_bits() == cuts[1].to_bits();
            assert!(
                low_matches ^ high_matches,
                "vertex {vertex_index}: coordinate {coordinate} is not snapped to a cut plane on axis {axis}"
            );
            *bit = usize::from(high_matches);
        }
        assert!(
            vertex_bits.insert(bits),
            "duplicate vertex sub-box bits {bits:?}"
        );
    }
    assert_eq!(vertex_bits.len(), 8, "all cut-plane corner combinations");
    Ok(())
}

fn assert_gyroid_edges(layout: &Layout) {
    assert_eq!(layout.edges.len(), 24, "gyroid cell edges");
    let mut edges_per_axis = [0_usize; 3];
    for edge in &layout.edges {
        let axis = axis_index(edge.plane.axis);
        if let Some(count) = edges_per_axis.get_mut(axis) {
            *count += 1;
        }
        assert_close(
            edge.curve.total_length(),
            3.62695,
            1e-3,
            "gyroid arc length",
        );
    }
    assert_eq!(edges_per_axis, [8, 8, 8], "edges per normal axis");
}

#[test]
fn gyroid_cell_builds_expected_planar_graph_and_subboxes() -> Result<(), Box<dyn Error>> {
    let (field, cell, opts) = gyroid_inputs()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let layout = build_layout(&spec, cell, &opts)?;
    assert_eq!(layout.cell, cell);
    assert_layout(&layout, &spec, &opts)?;

    assert_gyroid_vertices(&layout, cell)?;
    assert_gyroid_edges(&layout);

    assert_eq!(layout.faces.len(), 8, "gyroid cell faces");
    let expected_faces = expected_gyroid_faces();
    let mut face_sub_boxes = BTreeSet::new();
    for (face_index, (face, (expected_darts, expected_sub_box))) in
        layout.faces.iter().zip(expected_faces.iter()).enumerate()
    {
        assert_eq!(
            face.darts.as_slice(),
            expected_darts.as_slice(),
            "face {face_index}: darts must match the P1-00 prototype"
        );
        assert_eq!(
            face.sub_box, *expected_sub_box,
            "face {face_index}: sub-box must match the P1-00 prototype"
        );
        assert!(
            face_sub_boxes.insert(face.sub_box),
            "face {face_index}: duplicate sub-box {:?}",
            face.sub_box
        );
    }
    assert_eq!(face_sub_boxes.len(), 8, "one face per sub-box");

    let repeat = build_layout(&spec, cell, &opts)?;
    assert_eq!(layout, repeat, "layout construction must be deterministic");
    Ok(())
}

fn assert_invalid_options(
    spec: &SurfaceSpec<'_>,
    cell: Cell,
    label: &str,
    mutate: impl FnOnce(&mut LayoutOpts),
) {
    let mut opts = LayoutOpts::default();
    mutate(&mut opts);
    let result = build_layout(spec, cell, &opts);
    assert!(
        matches!(result, Err(LayoutError::InvalidOptions)),
        "{label}: expected InvalidOptions, got {result:?}"
    );
}

fn assert_surface_validation(spec: SurfaceSpec<'_>, cell: Cell, opts: &LayoutOpts) {
    for level in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec { level, ..spec };
        assert!(
            matches!(
                build_layout(&bad, cell, opts),
                Err(LayoutError::Trace(TraceError::InvalidLevel))
            ),
            "level {level:?} must fail validation before field evaluation"
        );
    }
    for tol in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec { tol, ..spec };
        assert!(
            matches!(
                build_layout(&bad, cell, opts),
                Err(LayoutError::Trace(TraceError::InvalidTolerance))
            ),
            "tolerance {tol:?} must fail validation before field evaluation"
        );
    }
}

fn assert_cell_validation(spec: &SurfaceSpec<'_>, opts: &LayoutOpts) {
    let adjacent = 1.0 + f64::EPSILON;
    let bad_cells = [
        Cell {
            min: [f64::NAN, 0.0, 0.0],
            max: [TAU; 3],
        },
        Cell {
            min: [0.0, 0.0, 0.0],
            max: [TAU, f64::INFINITY, TAU],
        },
        Cell {
            min: [1.0; 3],
            max: [adjacent; 3],
        },
        Cell {
            min: [2.0, 0.0, 0.0],
            max: [1.0, TAU, TAU],
        },
        Cell {
            min: [0.0, 0.0, 0.0],
            max: [0.0, TAU, TAU],
        },
    ];
    for cell in bad_cells {
        assert!(
            matches!(
                build_layout(spec, cell, opts),
                Err(LayoutError::InvalidCell)
            ),
            "cell {cell:?} must be rejected before field evaluation"
        );
    }
}

fn assert_scan_and_tolerance_options(spec: &SurfaceSpec<'_>, cell: Cell) {
    assert_invalid_options(spec, cell, "line scan zero", |o| o.line_scan = 0);
    assert_invalid_options(spec, cell, "line scan too large", |o| {
        o.line_scan = 1025;
    });
    assert_invalid_options(spec, cell, "zero vertex tolerance", |o| {
        o.vertex_tolerance = 0.0;
    });
    assert_invalid_options(spec, cell, "negative vertex tolerance", |o| {
        o.vertex_tolerance = -1.0;
    });
    assert_invalid_options(spec, cell, "NaN vertex tolerance", |o| {
        o.vertex_tolerance = f64::NAN;
    });
    assert_invalid_options(spec, cell, "infinite vertex tolerance", |o| {
        o.vertex_tolerance = f64::INFINITY;
    });
}

fn assert_step_options(spec: &SurfaceSpec<'_>, cell: Cell) {
    let base = LayoutOpts::default();
    assert_invalid_options(spec, cell, "zero initial step", |o| {
        o.initial_step = 0.0;
    });
    assert_invalid_options(spec, cell, "negative initial step", |o| {
        o.initial_step = -0.1;
    });
    assert_invalid_options(spec, cell, "non-finite initial step", |o| {
        o.initial_step = f64::NAN;
    });
    assert_invalid_options(spec, cell, "initial step below minimum", |o| {
        o.initial_step = 0.5 * base.min_step;
    });
    assert_invalid_options(spec, cell, "initial step above maximum", |o| {
        o.initial_step = 2.0 * base.max_step;
    });
    assert_invalid_options(spec, cell, "zero minimum step", |o| {
        o.min_step = 0.0;
    });
    assert_invalid_options(spec, cell, "negative minimum step", |o| {
        o.min_step = -1.0;
    });
    assert_invalid_options(spec, cell, "infinite minimum step", |o| {
        o.min_step = f64::INFINITY;
    });
    assert_invalid_options(spec, cell, "minimum step above maximum", |o| {
        o.min_step = 2.0 * base.max_step;
    });
    assert_invalid_options(spec, cell, "zero maximum step", |o| {
        o.max_step = 0.0;
    });
    assert_invalid_options(spec, cell, "negative maximum step", |o| {
        o.max_step = -1.0;
    });
    assert_invalid_options(spec, cell, "NaN maximum step", |o| {
        o.max_step = f64::NAN;
    });
    assert_invalid_options(spec, cell, "maximum step below minimum", |o| {
        o.max_step = 0.5 * base.min_step;
    });
    assert_invalid_options(spec, cell, "zero maximum steps", |o| {
        o.max_steps = 0;
    });
    assert_invalid_options(spec, cell, "zero max corrections", |o| {
        o.max_corrections = 0;
    });
}

fn assert_geometry_options(spec: &SurfaceSpec<'_>, cell: Cell) {
    assert_invalid_options(spec, cell, "zero minimum gradient", |o| {
        o.min_gradient = 0.0;
    });
    assert_invalid_options(spec, cell, "negative minimum gradient", |o| {
        o.min_gradient = -1.0;
    });
    assert_invalid_options(spec, cell, "infinite minimum gradient", |o| {
        o.min_gradient = f64::INFINITY;
    });
    assert_invalid_options(spec, cell, "zero max turn", |o| {
        o.max_turn = 0.0;
    });
    assert_invalid_options(spec, cell, "negative max turn", |o| {
        o.max_turn = -0.1;
    });
    assert_invalid_options(spec, cell, "NaN max turn", |o| {
        o.max_turn = f64::NAN;
    });
    assert_invalid_options(spec, cell, "max turn at half pi", |o| {
        o.max_turn = FRAC_PI_2;
    });
    assert_invalid_options(spec, cell, "max turn above half pi", |o| {
        o.max_turn = FRAC_PI_2 + 0.1;
    });
}

#[test]
fn configuration_and_options_are_validated_before_evaluation() -> Result<(), Box<dyn Error>> {
    let field = missing_parameter_field()?;
    let valid_spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-6,
    };
    let valid_cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let valid_opts = LayoutOpts::default();

    assert_surface_validation(valid_spec, valid_cell, &valid_opts);
    assert_cell_validation(&valid_spec, &valid_opts);
    assert_scan_and_tolerance_options(&valid_spec, valid_cell);
    assert_step_options(&valid_spec, valid_cell);
    assert_geometry_options(&valid_spec, valid_cell);

    let error = build_layout(&valid_spec, valid_cell, &valid_opts)
        .err()
        .ok_or("valid configuration should fail on the missing parameter")?;
    assert!(
        matches!(
            error,
            LayoutError::Trace(TraceError::Eval(EvalError::UnknownParam(id))) if id.index() == 0
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        error.source().is_some(),
        "wrapped evaluation error must expose its source"
    );
    Ok(())
}

#[test]
fn field_evaluation_failures_are_preserved() -> Result<(), Box<dyn Error>> {
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let opts = LayoutOpts::default();

    // Valid configuration reaches field evaluation and preserves EvalError.
    let missing = missing_parameter_field()?;
    let missing_spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-10,
    };
    assert!(matches!(
        build_layout(&missing_spec, cell, &opts),
        Err(LayoutError::Trace(TraceError::Eval(
            EvalError::UnknownParam(id)
        ))) if id.index() == 0
    ));

    // exp(1000) overflows to +inf during the line scan.
    let exp_field = field_from_root(|arena| {
        let x = arena.var(Axis::X);
        arena.exp(x)
    })?;
    let exp_spec = SurfaceSpec {
        field: &exp_field,
        level: 0.0,
        tol: 1e-10,
    };
    let exp_cell = Cell {
        min: [1000.0, 0.0, 0.0],
        max: [1001.0, 1.0, 1.0],
    };
    match build_layout(&exp_spec, exp_cell, &opts) {
        Err(LayoutError::Trace(TraceError::NonFiniteField { value, .. })) => {
            assert!(value.is_infinite(), "expected infinite field value");
        }
        other => panic!("expected NonFiniteField, got {other:?}"),
    }

    // 1e308 - (-1e308) overflows although both operands are finite.
    let huge_field = field_from_root(|arena| arena.constant(1e308))?;
    let huge_spec = SurfaceSpec {
        field: &huge_field,
        level: -1e308,
        tol: 1e-10,
    };
    match build_layout(&huge_spec, cell, &opts) {
        Err(LayoutError::Trace(TraceError::NonFiniteResidual { residual, .. })) => {
            assert!(residual.is_infinite(), "expected infinite residual");
        }
        other => panic!("expected NonFiniteResidual, got {other:?}"),
    }

    // The derivative overflows while f and its line root stay finite.
    let steep_field = field_from_root(|arena| {
        let x = arena.var(Axis::X);
        let power = arena.powi(x, 100);
        let scale = arena.constant(1e308);
        arena.mul(scale, power)
    })?;
    let steep_spec = SurfaceSpec {
        field: &steep_field,
        level: 4e307,
        tol: 1e-10,
    };
    let steep_cell = Cell {
        min: [0.98, 0.0, 0.0],
        max: [0.995, 0.02, 0.02],
    };
    match build_layout(&steep_spec, steep_cell, &opts) {
        Err(LayoutError::Trace(TraceError::NonFiniteGradient { gradient, .. })) => {
            assert!(
                gradient.iter().any(|component| !component.is_finite()),
                "expected non-finite gradient"
            );
        }
        other => panic!("expected NonFiniteGradient, got {other:?}"),
    }
    Ok(())
}

#[test]
fn trace_option_failures_are_preserved() -> Result<(), Box<dyn Error>> {
    let (field, cell, opts) = gyroid_inputs()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };

    let small_gradient_opts = LayoutOpts {
        min_gradient: 10.0,
        ..opts
    };
    match build_layout(&spec, cell, &small_gradient_opts) {
        Err(LayoutError::Trace(TraceError::GradientTooSmall { .. })) => {}
        other => panic!("expected GradientTooSmall, got {other:?}"),
    }

    let tight_turn_opts = LayoutOpts {
        max_turn: 1e-12,
        ..opts
    };
    match build_layout(&spec, cell, &tight_turn_opts) {
        Err(LayoutError::Trace(TraceError::StepFailed { .. })) => {}
        other => panic!("expected StepFailed, got {other:?}"),
    }

    let coarse_correction_opts = LayoutOpts {
        initial_step: 0.1,
        min_step: 0.1,
        max_step: 0.1,
        max_corrections: 1,
        ..opts
    };
    match build_layout(&spec, cell, &coarse_correction_opts) {
        Err(LayoutError::Trace(TraceError::CorrectionFailed { .. })) => {}
        other => panic!("expected CorrectionFailed, got {other:?}"),
    }

    let short_trace_opts = LayoutOpts {
        max_steps: 1,
        ..opts
    };
    match build_layout(&spec, cell, &short_trace_opts) {
        Err(LayoutError::Trace(TraceError::MaxStepsExceeded { .. })) => {}
        other => panic!("expected MaxStepsExceeded, got {other:?}"),
    }
    Ok(())
}

#[test]
fn layout_error_display_and_sources_are_stable() {
    let errors = [
        LayoutError::Trace(TraceError::InvalidOptions),
        LayoutError::InvalidCell,
        LayoutError::InvalidOptions,
        LayoutError::DegenerateVertex {
            point: [0.0, 0.0, 0.0],
        },
        LayoutError::ArcConflict {
            plane: Plane {
                axis: Axis::X,
                offset: 0.0,
            },
            vertex: 0,
        },
        LayoutError::FaceAssembly { face: 0 },
        LayoutError::SubBoxAmbiguous {
            face: 0,
            centroid: [0.0, 0.0, 0.0],
        },
        LayoutError::FaceNotContained {
            face: 0,
            sub_box: [0, 0, 0],
        },
    ];
    for (index, error) in errors.iter().enumerate() {
        assert!(
            !error.to_string().is_empty(),
            "layout error {index} has empty Display"
        );
        let has_source = error.source().is_some();
        assert_eq!(
            has_source,
            matches!(error, LayoutError::Trace(_)),
            "layout error {index}: source presence"
        );
    }
    let conflict = LayoutError::ArcConflict {
        plane: Plane {
            axis: Axis::X,
            offset: 0.0,
        },
        vertex: 0,
    };
    assert!(
        conflict.to_string().contains("plane x = 0"),
        "unexpected ArcConflict display: {conflict}"
    );
}

#[test]
fn layout_defaults_are_stable() {
    let opts = LayoutOpts::default();
    assert_eq!(DEFAULT_LAYOUT_LINE_SCAN, 64);
    assert_eq!(
        DEFAULT_LAYOUT_VERTEX_TOLERANCE.to_bits(),
        1e-6_f64.to_bits()
    );
    assert_eq!(
        opts,
        LayoutOpts {
            line_scan: DEFAULT_LAYOUT_LINE_SCAN,
            vertex_tolerance: DEFAULT_LAYOUT_VERTEX_TOLERANCE,
            initial_step: DEFAULT_TRACE_INITIAL_STEP,
            min_step: DEFAULT_TRACE_MIN_STEP,
            max_step: DEFAULT_TRACE_MAX_STEP,
            max_steps: DEFAULT_TRACE_MAX_STEPS,
            max_corrections: DEFAULT_TRACE_MAX_CORRECTIONS,
            min_gradient: DEFAULT_MIN_GRADIENT,
            max_turn: DEFAULT_TRACE_MAX_TURN,
        }
    );
}

#[test]
fn schwarz_p_and_d_phase_cells_pass_smoke_checks() -> Result<(), Box<dyn Error>> {
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let opts = LayoutOpts::default();
    for preset in [Preset::SchwarzP, Preset::SchwarzD] {
        let field = field_for_preset(preset)?;
        let spec = SurfaceSpec {
            field: &field,
            level: 0.0,
            tol: 1e-10,
        };
        let layout = build_layout(&spec, cell, &opts)?;
        assert!(
            !layout.vertices.is_empty(),
            "{}: no vertices",
            preset.name()
        );
        assert!(!layout.edges.is_empty(), "{}: no edges", preset.name());
        assert!(!layout.faces.is_empty(), "{}: no faces", preset.name());
        assert_layout(&layout, &spec, &opts)?;
        let repeat = build_layout(&spec, cell, &opts)?;
        assert_eq!(layout, repeat, "{}: determinism", preset.name());
    }
    Ok(())
}
