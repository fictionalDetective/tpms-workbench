// SPDX-License-Identifier: Apache-2.0

//! P2-00 throwaway prototype: topology-preserving continuation of the
//! constant-thickness shell B-rep to a linearly varying target.
//!
//! The production periodic layout builder assumes a periodic field, which a
//! non-periodic linear `t(x)` is not. For the spike, the constant case's closed
//! topology is reused and every construction point is moved onto the linearly
//! varying shell. Vertices and seam curves stay on their layout cut planes;
//! skin patches are re-fitted to normal-projected target samples inside their
//! own layout sub-box with fixed boundary curves (candidate 3 hybrid).

use tpms_brep::{Brep, BrepError, FaceGeometry, Plane, validate_brep};
use tpms_field::Field;
use tpms_fit::{
    BSplineCurve, BSplineSurface, ControlGrid, FitOpts, Parameterization, PatchEdges, eval_curve,
    eval_surface_first_derivs, fit_curve_fixed_knots, fit_patch,
};
use tpms_trace::{Polyline, SampleGrid, SurfaceSpec};

const NEWTON_TOLERANCE: f64 = 1e-11;
const NEWTON_ITERATIONS: usize = 40;
const REFIT_SAMPLE_SIDE: usize = 17;
const EDGE_REFIT_SAMPLES: usize = 33;
const SUB_BOX_SPLIT_MM: f64 = 5.0;
const PLANE_DETECTION_TOLERANCE_MM: f64 = 1e-7;
const CORNER_MATCH_LIMIT_MM: f64 = 1.0;

/// Continuation interface supplied by the caller.
pub struct Continuation<'a> {
    /// Base physical gyroid field `f`.
    pub base: &'a Field,
    /// Linear shell field `g1` whose zero set is the target skin.
    pub shell: &'a Field,
    /// Half-thickness at physical `x` in millimetres.
    pub half_thickness: &'a dyn Fn(f64) -> f64,
    /// Reference constant half-thickness of the template B-rep.
    pub reference_half: f64,
    /// Re-fit each skin patch interior to normal-projected target samples
    /// while holding the morphed boundary curves fixed (candidate 3 hybrid).
    /// When false, the control net is displaced directly (candidate 1).
    pub refit: bool,
    /// Cell bounds in millimetres; fitted geometry is kept inside this box.
    pub cell_min: [f64; 3],
    pub cell_max: [f64; 3],
}

struct FaceEdgeCorner {
    edge: usize,
    forward: bool,
    start_corner: usize,
    end_corner: usize,
}

/// Returns the largest normal-distance residual of the fitted B-spline skin
/// faces against the target shell |f| / ||grad f|| = t(x) / 2 (millimetres).
pub fn morph_brep(brep: &mut Brep, continuation: &Continuation<'_>) -> Result<f64, BrepError> {
    let edge_planes = original_edge_planes(brep);
    let face_corners = original_face_corners(brep)?;
    morph_vertices(brep, continuation, &edge_planes)?;
    morph_edges(brep, continuation, &edge_planes)?;
    morph_skin_faces(brep, continuation, &face_corners)?;
    validate_brep(brep)?;
    skin_residual(brep, continuation)
}

fn original_edge_planes(brep: &Brep) -> Vec<Vec<(usize, f64)>> {
    brep.edges
        .iter()
        .map(|edge| detected_planes(edge.curve.ctrl()))
        .collect()
}

/// Maps each face-loop edge to the original surface domain corner indices,
/// computed before any geometry moves so tiny patches cannot mis-match.
fn original_face_corners(brep: &Brep) -> Result<Vec<Vec<FaceEdgeCorner>>, BrepError> {
    let mut faces = Vec::with_capacity(brep.faces.len());
    for face in &brep.faces {
        let FaceGeometry::BSpline(surface) = &face.geometry else {
            faces.push(Vec::new());
            continue;
        };
        let rows = surface.ctrl().rows();
        let cols = surface.ctrl().cols();
        if rows < 2 || cols < 2 {
            return Err(BrepError::TopologyMismatch);
        }
        let grid = surface.ctrl();
        let corner_points = [
            grid.get(0, 0).ok_or(BrepError::TopologyMismatch)?,
            grid.get(rows - 1, 0).ok_or(BrepError::TopologyMismatch)?,
            grid.get(0, cols - 1).ok_or(BrepError::TopologyMismatch)?,
            grid.get(rows - 1, cols - 1)
                .ok_or(BrepError::TopologyMismatch)?,
        ];
        let mut entries = Vec::with_capacity(face.outer.len());
        for used in &face.outer {
            let edge = brep
                .edges
                .get(used.edge)
                .ok_or(BrepError::TopologyMismatch)?;
            let (start_vertex, end_vertex) = if used.forward {
                (edge.start, edge.end)
            } else {
                (edge.end, edge.start)
            };
            let start_point = brep
                .vertices
                .get(start_vertex)
                .ok_or(BrepError::TopologyMismatch)?
                .point;
            let end_point = brep
                .vertices
                .get(end_vertex)
                .ok_or(BrepError::TopologyMismatch)?
                .point;
            let start_corner = nearest_corner(&corner_points, start_point)?;
            let end_corner = nearest_corner(&corner_points, end_point)?;
            if start_corner == end_corner {
                return Err(BrepError::TopologyMismatch);
            }
            entries.push(FaceEdgeCorner {
                edge: used.edge,
                forward: used.forward,
                start_corner,
                end_corner,
            });
        }
        faces.push(entries);
    }
    Ok(faces)
}

fn morph_vertices(
    brep: &mut Brep,
    continuation: &Continuation<'_>,
    edge_planes: &[Vec<(usize, f64)>],
) -> Result<(), BrepError> {
    let mut fixed = vec![Vec::<(usize, f64)>::new(); brep.vertices.len()];
    for face in &brep.faces {
        let FaceGeometry::Plane(plane) = face.geometry else {
            continue;
        };
        let (axis, value) = plane_axis_value(&plane)?;
        for used in face.outer.iter().chain(face.inner.iter().flatten()) {
            let edge = brep
                .edges
                .get(used.edge)
                .ok_or(BrepError::TopologyMismatch)?;
            for vertex in [edge.start, edge.end] {
                add_constraint(&mut fixed, vertex, axis, value)?;
            }
        }
    }
    for (edge_index, edge) in brep.edges.iter().enumerate() {
        let planes = edge_planes
            .get(edge_index)
            .ok_or(BrepError::TopologyMismatch)?;
        for &(axis, value) in planes {
            add_constraint(&mut fixed, edge.start, axis, value)?;
            add_constraint(&mut fixed, edge.end, axis, value)?;
        }
    }
    for (index, vertex) in brep.vertices.iter_mut().enumerate() {
        let constraints = fixed.get_mut(index).ok_or(BrepError::TopologyMismatch)?;
        constraints.sort_unstable_by_key(|&(axis, _)| axis);
        let mut point = vertex.point;
        let free: Vec<usize> = (0..3)
            .filter(|axis| {
                !constraints
                    .iter()
                    .any(|&(fixed_axis, _)| fixed_axis == *axis)
            })
            .collect();
        for &(axis, value) in constraints.iter() {
            point[axis] = value;
        }
        if !free.is_empty() {
            let bounds = SubBoxBounds {
                min: continuation.cell_min,
                max: continuation.cell_max,
            };
            point =
                project_point_constrained(continuation.shell, point, &free, &bounds, continuation)?;
        }
        clamp_to_cell(&mut point, continuation);
        vertex.point = point;
    }
    Ok(())
}

fn add_constraint(
    fixed: &mut [Vec<(usize, f64)>],
    vertex: usize,
    axis: usize,
    value: f64,
) -> Result<(), BrepError> {
    let slot = fixed.get_mut(vertex).ok_or(BrepError::TopologyMismatch)?;
    if !slot.iter().any(|&(existing, _)| existing == axis) {
        slot.push((axis, value));
    }
    Ok(())
}

fn morph_edges(
    brep: &mut Brep,
    continuation: &Continuation<'_>,
    edge_planes: &[Vec<(usize, f64)>],
) -> Result<(), BrepError> {
    let mut cap_planes = vec![Vec::<(usize, f64)>::new(); brep.edges.len()];
    for face in &brep.faces {
        let FaceGeometry::Plane(plane) = face.geometry else {
            continue;
        };
        let (axis, value) = plane_axis_value(&plane)?;
        for used in face.outer.iter().chain(face.inner.iter().flatten()) {
            let slot = cap_planes
                .get_mut(used.edge)
                .ok_or(BrepError::TopologyMismatch)?;
            if !slot.iter().any(|&(existing, _)| existing == axis) {
                slot.push((axis, value));
            }
        }
    }
    let mut new_curves = Vec::with_capacity(brep.edges.len());
    for (edge_index, edge) in brep.edges.iter().enumerate() {
        let start = brep
            .vertices
            .get(edge.start)
            .ok_or(BrepError::TopologyMismatch)?
            .point;
        let end = brep
            .vertices
            .get(edge.end)
            .ok_or(BrepError::TopologyMismatch)?
            .point;
        let original = edge.curve.ctrl();
        let mut controls = original.to_vec();
        let degree = edge.curve.degree();
        let is_box_segment = degree == 1 && controls.len() == 2;
        if is_box_segment {
            if let Some(first) = controls.first_mut() {
                *first = start;
            }
            if let Some(last) = controls.last_mut() {
                *last = end;
            }
        } else {
            let mut constraints = cap_planes
                .get(edge_index)
                .ok_or(BrepError::TopologyMismatch)?
                .clone();
            let source_planes = edge_planes
                .get(edge_index)
                .ok_or(BrepError::TopologyMismatch)?;
            for &(axis, value) in source_planes {
                if !constraints.iter().any(|&(existing, _)| existing == axis) {
                    constraints.push((axis, value));
                }
            }
            constraints.sort_unstable_by_key(|&(axis, _)| axis);
            let free: Vec<usize> = (0..3)
                .filter(|axis| {
                    !constraints
                        .iter()
                        .any(|&(fixed_axis, _)| fixed_axis == *axis)
                })
                .collect();
            let bounds = edge_sub_box_bounds(original, &constraints);
            let (domain_start, domain_end) = edge.curve.domain();
            let mut sample_points = Vec::with_capacity(EDGE_REFIT_SAMPLES);
            for sample_index in 0..EDGE_REFIT_SAMPLES {
                let fraction = sample_index as f64 / (EDGE_REFIT_SAMPLES - 1) as f64;
                let parameter = domain_start + (domain_end - domain_start) * fraction;
                let mut point = if sample_index == 0 {
                    start
                } else if sample_index == EDGE_REFIT_SAMPLES - 1 {
                    end
                } else {
                    let base = eval_curve(&edge.curve, parameter)
                        .map_err(|_| BrepError::TopologyMismatch)?;
                    let mut seed = base;
                    for &(axis, value) in &constraints {
                        seed[axis] = value;
                    }
                    let initial = clamp_point(seed, &bounds, continuation);
                    if free.is_empty() {
                        initial
                    } else {
                        project_point_constrained(
                            continuation.shell,
                            initial,
                            &free,
                            &bounds,
                            continuation,
                        )?
                    }
                };
                clamp_to_sub_box(&mut point, &bounds, continuation);
                sample_points.push(point);
            }
            if let Some(first) = sample_points.first_mut() {
                *first = start;
            }
            if let Some(last) = sample_points.last_mut() {
                *last = end;
            }
            let polyline = polyline_from_points(&sample_points)?;
            let (curve, _report) = fit_curve_fixed_knots(
                &polyline,
                degree,
                edge.curve.knots(),
                Parameterization::ChordLength,
            )
            .map_err(BrepError::Fit)?;
            let mut fitted = curve.ctrl().to_vec();
            if let Some(first) = fitted.first_mut() {
                *first = start;
            }
            if let Some(last) = fitted.last_mut() {
                *last = end;
            }
            controls = fitted;
        }
        let curve = BSplineCurve::new(degree, edge.curve.knots().to_vec(), controls)
            .map_err(|_| BrepError::TopologyMismatch)?;
        new_curves.push(Some(curve));
    }
    for (edge, curve) in brep.edges.iter_mut().zip(new_curves) {
        if let Some(curve) = curve {
            edge.curve = curve;
        }
    }
    Ok(())
}

fn morph_skin_faces(
    brep: &mut Brep,
    continuation: &Continuation<'_>,
    face_corners: &[Vec<FaceEdgeCorner>],
) -> Result<(), BrepError> {
    let mut replacements = Vec::with_capacity(brep.faces.len());
    for (face_index, face) in brep.faces.iter().enumerate() {
        let FaceGeometry::BSpline(surface) = &face.geometry else {
            replacements.push(None);
            continue;
        };
        let (u0, u1) = surface.domain_u();
        let (v0, v1) = surface.domain_v();
        let center = tpms_fit::eval_surface(surface, 0.5 * (u0 + u1), 0.5 * (v0 + v1))
            .map_err(|_| BrepError::TopologyMismatch)?;
        let sign = skin_sign(continuation, center)?;
        let grid = surface.ctrl();
        let rows = grid.rows();
        let cols = grid.cols();
        if rows < 2 || cols < 2 {
            return Err(BrepError::TopologyMismatch);
        }
        let bounds = face_sub_box_bounds(grid.points(), continuation)?;
        let mut points = if continuation.refit {
            grid.points().to_vec()
        } else {
            let mut displaced = Vec::with_capacity(grid.points().len());
            for point in grid.points() {
                let mut moved = displace_control(*point, continuation, sign)?;
                clamp_to_sub_box(&mut moved, &bounds, continuation);
                displaced.push(moved);
            }
            displaced
        };
        let corner_indices = [
            (0_usize, 0_usize),
            (rows - 1, 0),
            (0, cols - 1),
            (rows - 1, cols - 1),
        ];
        let entries = face_corners
            .get(face_index)
            .ok_or(BrepError::TopologyMismatch)?;
        if entries.len() != face.outer.len() {
            return Err(BrepError::TopologyMismatch);
        }
        for entry in entries {
            let edge = brep
                .edges
                .get(entry.edge)
                .ok_or(BrepError::TopologyMismatch)?;
            let (si, sj) = *corner_indices
                .get(entry.start_corner)
                .ok_or(BrepError::TopologyMismatch)?;
            let (ei, ej) = *corner_indices
                .get(entry.end_corner)
                .ok_or(BrepError::TopologyMismatch)?;
            let stored = edge.curve.ctrl();
            let mut controls = Vec::with_capacity(stored.len());
            if entry.forward {
                controls.extend_from_slice(stored);
            } else {
                controls.extend(stored.iter().rev().copied());
            }
            if si == ei {
                if controls.len() != cols {
                    return Err(BrepError::TopologyMismatch);
                }
                let increasing = ej > sj;
                for (k, &control) in controls.iter().enumerate() {
                    let col = if increasing { k } else { cols - 1 - k };
                    points[si * cols + col] = control;
                }
            } else if sj == ej {
                if controls.len() != rows {
                    return Err(BrepError::TopologyMismatch);
                }
                let increasing = ei > si;
                for (k, &control) in controls.iter().enumerate() {
                    let row = if increasing { k } else { rows - 1 - k };
                    points[row * cols + sj] = control;
                }
            } else {
                return Err(BrepError::TopologyMismatch);
            }
        }
        let new_surface = if continuation.refit {
            refit_skin_face(surface, &points, continuation, &bounds)?
        } else {
            let new_grid =
                ControlGrid::new(rows, cols, points).map_err(|_| BrepError::TopologyMismatch)?;
            BSplineSurface::new(
                surface.deg_u(),
                surface.deg_v(),
                surface.knots_u().to_vec(),
                surface.knots_v().to_vec(),
                new_grid,
            )
            .map_err(|_| BrepError::TopologyMismatch)?
        };
        replacements.push(Some(FaceGeometry::BSpline(new_surface)));
    }
    for (face, replacement) in brep.faces.iter_mut().zip(replacements) {
        if let Some(geometry) = replacement {
            face.geometry = geometry;
        }
    }
    Ok(())
}

/// Candidate 3 hybrid step: sample the target shell around the template
/// surface and fit a fixed-boundary B-spline patch to the samples.
fn refit_skin_face(
    original: &BSplineSurface,
    snapped_points: &[[f64; 3]],
    continuation: &Continuation<'_>,
    bounds: &SubBoxBounds,
) -> Result<BSplineSurface, BrepError> {
    let rows = original.ctrl().rows();
    let cols = original.ctrl().cols();
    let degree = original.deg_u();
    if original.deg_v() != degree || degree < 1 {
        return Err(BrepError::TopologyMismatch);
    }
    let boundary = |indices: &[usize], knots: &[f64]| -> Result<BSplineCurve, BrepError> {
        let mut ctrl = Vec::with_capacity(indices.len());
        for &index in indices {
            ctrl.push(
                *snapped_points
                    .get(index)
                    .ok_or(BrepError::TopologyMismatch)?,
            );
        }
        BSplineCurve::new(degree, knots.to_vec(), ctrl).map_err(|_| BrepError::TopologyMismatch)
    };
    let c0_indices: Vec<usize> = (0..rows).map(|i| i * cols).collect();
    let c1_indices: Vec<usize> = (0..rows).map(|i| i * cols + cols - 1).collect();
    let edges = PatchEdges {
        c0: boundary(&c0_indices, original.knots_u())?,
        c1: boundary(&c1_indices, original.knots_u())?,
        d0: boundary(&(0..cols).collect::<Vec<_>>(), original.knots_v())?,
        d1: boundary(
            &((rows - 1) * cols..rows * cols).collect::<Vec<_>>(),
            original.knots_v(),
        )?,
    };
    let (u0, u1) = original.domain_u();
    let (v0, v1) = original.domain_v();
    let side = REFIT_SAMPLE_SIDE;
    let mut points = Vec::with_capacity(side * side);
    for i in 0..side {
        let u = u0 + (u1 - u0) * (i as f64) / ((side - 1) as f64);
        for j in 0..side {
            let v = v0 + (v1 - v0) * (j as f64) / ((side - 1) as f64);
            let point = if i == 0 && j == 0 {
                edges.c0.ctrl()[0]
            } else if i == side - 1 && j == 0 {
                edges.c0.ctrl()[edges.c0.ctrl().len() - 1]
            } else if i == 0 && j == side - 1 {
                edges.c1.ctrl()[0]
            } else if i == side - 1 && j == side - 1 {
                edges.c1.ctrl()[edges.c1.ctrl().len() - 1]
            } else if i == 0 {
                eval_boundary(&edges.d0, v, v0, v1)?
            } else if i == side - 1 {
                eval_boundary(&edges.d1, v, v0, v1)?
            } else if j == 0 {
                eval_boundary(&edges.c0, u, u0, u1)?
            } else if j == side - 1 {
                eval_boundary(&edges.c1, u, u0, u1)?
            } else {
                let mut sampled = sample_target(original, continuation, u, v, bounds)?;
                clamp_to_sub_box(&mut sampled, bounds, continuation);
                sampled
            };
            points.push(point);
        }
    }
    let grid = SampleGrid {
        nu: side,
        nv: side,
        points,
        min_quality: 0.0,
        min_quality_cell: (0, 0),
        max_projection_residual: 0.0,
        orientation: 1.0,
        area: 0.0,
    };
    let spec = SurfaceSpec {
        field: continuation.shell,
        level: 0.0,
        tol: 1e-9,
    };
    let opts = FitOpts {
        degree,
        tolerance: 0.05,
        ..FitOpts::default()
    };
    let (surface, _report) = fit_patch(&grid, &edges, &spec, &opts).map_err(BrepError::Fit)?;
    let fitted = surface.ctrl();
    let mut clamped = fitted.points().to_vec();
    for i in 0..rows {
        for j in 0..cols {
            let boundary = i == 0 || j == 0 || i == rows - 1 || j == cols - 1;
            if boundary {
                continue;
            }
            if let Some(point) = clamped.get_mut(i * cols + j) {
                clamp_to_sub_box(point, bounds, continuation);
            }
        }
    }
    let clamped_grid =
        ControlGrid::new(rows, cols, clamped).map_err(|_| BrepError::TopologyMismatch)?;
    BSplineSurface::new(
        degree,
        degree,
        surface.knots_u().to_vec(),
        surface.knots_v().to_vec(),
        clamped_grid,
    )
    .map_err(|_| BrepError::TopologyMismatch)
}

fn eval_boundary(
    curve: &BSplineCurve,
    parameter: f64,
    low: f64,
    high: f64,
) -> Result<[f64; 3], BrepError> {
    let (c0, c1) = curve.domain();
    let fraction = if high > low {
        (parameter - low) / (high - low)
    } else {
        0.0
    };
    let t = c0 + (c1 - c0) * fraction;
    tpms_fit::eval_curve(curve, t).map_err(|_| BrepError::TopologyMismatch)
}

fn sample_target(
    original: &BSplineSurface,
    continuation: &Continuation<'_>,
    u: f64,
    v: f64,
    bounds: &SubBoxBounds,
) -> Result<[f64; 3], BrepError> {
    let eval =
        eval_surface_first_derivs(original, u, v).map_err(|_| BrepError::TopologyMismatch)?;
    let base_point = eval.point;
    let value = continuation
        .base
        .eval(base_point)
        .map_err(|_| BrepError::CapFieldEval)?;
    let sign = if value >= 0.0 { 1.0 } else { -1.0 };
    let gradient = continuation
        .base
        .grad(base_point)
        .map_err(|_| BrepError::CapFieldEval)?;
    let norm =
        (gradient[0] * gradient[0] + gradient[1] * gradient[1] + gradient[2] * gradient[2]).sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return Err(BrepError::CapFieldEval);
    }
    let delta = sign * ((continuation.half_thickness)(base_point[0]) - continuation.reference_half);
    let seed = [
        base_point[0] + delta * gradient[0] / norm,
        base_point[1] + delta * gradient[1] / norm,
        base_point[2] + delta * gradient[2] / norm,
    ];
    let seed = clamp_point(seed, bounds, continuation);
    let mut point = seed;
    for _ in 0..NEWTON_ITERATIONS {
        let g = continuation
            .shell
            .eval(point)
            .map_err(|_| BrepError::CapFieldEval)?;
        if !g.is_finite() {
            return Err(BrepError::CapFieldEval);
        }
        if g.abs() < NEWTON_TOLERANCE {
            break;
        }
        let grad = continuation
            .shell
            .grad(point)
            .map_err(|_| BrepError::CapFieldEval)?;
        let norm_sq = grad[0] * grad[0] + grad[1] * grad[1] + grad[2] * grad[2];
        if !norm_sq.is_finite() || norm_sq <= 0.0 {
            return Err(BrepError::CapFieldEval);
        }
        let mut scale = 1.0_f64;
        let mut accepted = false;
        for _ in 0..12 {
            let step = -scale * g / norm_sq;
            let next = clamp_point(
                [
                    point[0] + step * grad[0],
                    point[1] + step * grad[1],
                    point[2] + step * grad[2],
                ],
                bounds,
                continuation,
            );
            let next_g = continuation
                .shell
                .eval(next)
                .map_err(|_| BrepError::CapFieldEval)?;
            if next_g.is_finite() && next_g.abs() < g.abs() {
                point = next;
                accepted = true;
                break;
            }
            scale *= 0.5;
        }
        if !accepted {
            break;
        }
    }
    let residual = continuation
        .shell
        .eval(point)
        .map_err(|_| BrepError::CapFieldEval)?;
    if !residual.is_finite() || residual.abs() > 0.005 {
        return Ok(seed);
    }
    Ok(point)
}

/// Per-axis inclusive bounds of one layout sub-box (or the whole cell when a
/// template face straddles the midpoint).
struct SubBoxBounds {
    min: [f64; 3],
    max: [f64; 3],
}

fn edge_sub_box_bounds(original: &[[f64; 3]], constraints: &[(usize, f64)]) -> SubBoxBounds {
    let mut min = [0.0_f64; 3];
    let mut max = [SUB_BOX_SPLIT_MM; 3];
    for axis in 0..3 {
        if let Some(&(_, value)) = constraints.iter().find(|&&(a, _)| a == axis) {
            min[axis] = value;
            max[axis] = value;
            continue;
        }
        let mut all_low = true;
        let mut all_high = true;
        for point in original {
            if point[axis] > SUB_BOX_SPLIT_MM + PLANE_DETECTION_TOLERANCE_MM {
                all_low = false;
            }
            if point[axis] < SUB_BOX_SPLIT_MM - PLANE_DETECTION_TOLERANCE_MM {
                all_high = false;
            }
        }
        if all_low {
            min[axis] = 0.0;
            max[axis] = SUB_BOX_SPLIT_MM;
        } else if all_high {
            min[axis] = SUB_BOX_SPLIT_MM;
            max[axis] = 10.0;
        } else {
            // A free axis on both sides of the split is not a layout edge.
            min[axis] = 0.0;
            max[axis] = 10.0;
        }
    }
    SubBoxBounds { min, max }
}

fn face_sub_box_bounds(
    points: &[[f64; 3]],
    continuation: &Continuation<'_>,
) -> Result<SubBoxBounds, BrepError> {
    let mut min = continuation.cell_min;
    let mut max = continuation.cell_max;
    for axis in 0..3 {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for point in points {
            low = low.min(point[axis]);
            high = high.max(point[axis]);
        }
        if high <= SUB_BOX_SPLIT_MM + PLANE_DETECTION_TOLERANCE_MM {
            min[axis] = continuation.cell_min[axis];
            max[axis] = SUB_BOX_SPLIT_MM;
        } else if low >= SUB_BOX_SPLIT_MM - PLANE_DETECTION_TOLERANCE_MM {
            min[axis] = SUB_BOX_SPLIT_MM;
            max[axis] = continuation.cell_max[axis];
        } else {
            let middle = 0.5 * (continuation.cell_min[axis] + continuation.cell_max[axis]);
            if 0.5 * (low + high) >= middle {
                min[axis] = middle;
            } else {
                max[axis] = middle;
            }
        }
    }
    Ok(SubBoxBounds { min, max })
}

fn clamp_point(
    mut point: [f64; 3],
    bounds: &SubBoxBounds,
    continuation: &Continuation<'_>,
) -> [f64; 3] {
    clamp_to_sub_box(&mut point, bounds, continuation);
    point
}

fn clamp_to_sub_box(point: &mut [f64; 3], bounds: &SubBoxBounds, continuation: &Continuation<'_>) {
    for axis in 0..3 {
        let low = bounds.min[axis].max(continuation.cell_min[axis]);
        let high = bounds.max[axis].min(continuation.cell_max[axis]);
        point[axis] = point[axis].clamp(low, high);
    }
}

fn clamp_to_cell(point: &mut [f64; 3], continuation: &Continuation<'_>) {
    for axis in 0..3 {
        point[axis] = point[axis].clamp(continuation.cell_min[axis], continuation.cell_max[axis]);
    }
}

fn detected_planes(controls: &[[f64; 3]]) -> Vec<(usize, f64)> {
    let mut planes = Vec::new();
    for axis in 0..3 {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for point in controls {
            low = low.min(point[axis]);
            high = high.max(point[axis]);
        }
        if (high - low).abs() <= PLANE_DETECTION_TOLERANCE_MM {
            planes.push((axis, 0.5 * (low + high)));
        }
    }
    planes
}

fn nearest_corner(corners: &[[f64; 3]; 4], point: [f64; 3]) -> Result<usize, BrepError> {
    let mut best = 0_usize;
    let mut best_distance = f64::INFINITY;
    for (index, corner) in corners.iter().enumerate() {
        let distance = (corner[0] - point[0]).powi(2)
            + (corner[1] - point[1]).powi(2)
            + (corner[2] - point[2]).powi(2);
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    let limit = CORNER_MATCH_LIMIT_MM * CORNER_MATCH_LIMIT_MM;
    if !best_distance.is_finite() || best_distance > limit {
        return Err(BrepError::TopologyMismatch);
    }
    Ok(best)
}

/// Returns the largest normal-distance residual of the fitted B-spline skin
/// faces against the target shell |f| / ||grad f|| = t(x) / 2 (millimetres).
pub fn skin_residual(brep: &Brep, continuation: &Continuation<'_>) -> Result<f64, BrepError> {
    let mut max_residual = 0.0_f64;
    for face in &brep.faces {
        let FaceGeometry::BSpline(surface) = &face.geometry else {
            continue;
        };
        let (u0, u1) = surface.domain_u();
        let (v0, v1) = surface.domain_v();
        for i in 0..9 {
            for j in 0..9 {
                let u = u0 + (u1 - u0) * (i as f64 + 0.5) / 9.0;
                let v = v0 + (v1 - v0) * (j as f64 + 0.5) / 9.0;
                let point = tpms_fit::eval_surface(surface, u, v)
                    .map_err(|_| BrepError::TopologyMismatch)?;
                let value = continuation
                    .base
                    .eval(point)
                    .map_err(|_| BrepError::CapFieldEval)?;
                let gradient = continuation
                    .base
                    .grad(point)
                    .map_err(|_| BrepError::CapFieldEval)?;
                let norm = (gradient[0] * gradient[0]
                    + gradient[1] * gradient[1]
                    + gradient[2] * gradient[2])
                    .sqrt();
                if !norm.is_finite() || norm <= 0.0 {
                    return Err(BrepError::CapFieldEval);
                }
                let signed = value / norm;
                let target = (continuation.half_thickness)(point[0]);
                let residual = (signed.abs() - target).abs();
                if residual > max_residual {
                    max_residual = residual;
                }
            }
        }
    }
    Ok(max_residual)
}

fn displace_control(
    point: [f64; 3],
    continuation: &Continuation<'_>,
    sign: f64,
) -> Result<[f64; 3], BrepError> {
    let gradient = continuation
        .base
        .grad(point)
        .map_err(|_| BrepError::CapFieldEval)?;
    let norm =
        (gradient[0] * gradient[0] + gradient[1] * gradient[1] + gradient[2] * gradient[2]).sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return Err(BrepError::CapFieldEval);
    }
    let delta = sign * ((continuation.half_thickness)(point[0]) - continuation.reference_half);
    Ok([
        point[0] + delta * gradient[0] / norm,
        point[1] + delta * gradient[1] / norm,
        point[2] + delta * gradient[2] / norm,
    ])
}

fn skin_sign(continuation: &Continuation<'_>, point: [f64; 3]) -> Result<f64, BrepError> {
    let value = continuation
        .base
        .eval(point)
        .map_err(|_| BrepError::CapFieldEval)?;
    if !value.is_finite() {
        return Err(BrepError::CapFieldEval);
    }
    Ok(if value >= 0.0 { 1.0 } else { -1.0 })
}

fn polyline_from_points(points: &[[f64; 3]]) -> Result<Polyline, BrepError> {
    let mut arc_lengths = Vec::with_capacity(points.len());
    let mut total = 0.0_f64;
    arc_lengths.push(0.0);
    for pair in points.windows(2) {
        let (left, right) = match pair {
            [a, b] => (*a, *b),
            _ => return Err(BrepError::TopologyMismatch),
        };
        let delta = [right[0] - left[0], right[1] - left[1], right[2] - left[2]];
        total += (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        arc_lengths.push(total);
    }
    Ok(Polyline {
        points: points.to_vec(),
        arc_lengths,
        closed: false,
    })
}

fn project_point_constrained(
    field: &Field,
    mut point: [f64; 3],
    free: &[usize],
    bounds: &SubBoxBounds,
    continuation: &Continuation<'_>,
) -> Result<[f64; 3], BrepError> {
    clamp_to_sub_box(&mut point, bounds, continuation);
    for _ in 0..NEWTON_ITERATIONS {
        let value = field.eval(point).map_err(|_| BrepError::CapFieldEval)?;
        if !value.is_finite() {
            return Err(BrepError::CapFieldEval);
        }
        if value.abs() < 1e-10 {
            break;
        }
        let gradient = field.grad(point).map_err(|_| BrepError::CapFieldEval)?;
        let mut norm_sq = 0.0_f64;
        for &axis in free {
            let component = gradient.get(axis).copied().ok_or(BrepError::CapFieldEval)?;
            norm_sq += component * component;
        }
        if !norm_sq.is_finite() || norm_sq <= 0.0 {
            break;
        }
        let mut scale = 1.0_f64;
        let mut accepted = false;
        for _ in 0..16 {
            let step = -scale * value / norm_sq;
            let mut next = point;
            for &axis in free {
                let component = gradient.get(axis).copied().ok_or(BrepError::CapFieldEval)?;
                let slot = next.get_mut(axis).ok_or(BrepError::CapFieldEval)?;
                *slot += step * component;
            }
            clamp_to_sub_box(&mut next, bounds, continuation);
            let next_value = field.eval(next).map_err(|_| BrepError::CapFieldEval)?;
            if next_value.is_finite() && next_value.abs() < value.abs() {
                point = next;
                accepted = true;
                break;
            }
            scale *= 0.5;
        }
        if !accepted {
            break;
        }
    }
    Ok(point)
}

fn plane_axis_value(plane: &Plane) -> Result<(usize, f64), BrepError> {
    let axis = (0..3)
        .max_by(|&a, &b| plane.normal[a].abs().total_cmp(&plane.normal[b].abs()))
        .ok_or(BrepError::TopologyMismatch)?;
    if (plane.normal[axis].abs() - 1.0).abs() > 1e-9 {
        return Err(BrepError::TopologyMismatch);
    }
    Ok((axis, plane.origin[axis]))
}
