// SPDX-License-Identifier: Apache-2.0

//! Shared planar sampling, area and point-in-polygon helpers (D-027).

use tpms_fit::eval_curve;

use crate::brep::{Edge, EdgeUse, Vertex};
use crate::validate::BrepError;

/// Uniform segments sampled on every loop edge (D-027).
pub(crate) const AREA_SAMPLES: usize = 16;
/// Relative plane-distance and boundary classification tolerance (D-027).
pub(crate) const PLANE_TOLERANCE_FACTOR: f64 = 1e-9;
/// Relative degenerate-area tolerance (D-027).
pub(crate) const AREA_TOLERANCE_FACTOR: f64 = 1e-12;

/// Dot product of two 3-vectors.
pub(crate) fn dot(left: [f64; 3], right: [f64; 3]) -> f64 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

/// Cross product of two 3-vectors.
pub(crate) fn cross(left: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [
        left[1] * right[2] - left[2] * right[1],
        left[2] * right[0] - left[0] * right[2],
        left[0] * right[1] - left[1] * right[0],
    ]
}

/// Tolerance for comparing one coordinate with an axis-aligned cell bound.
pub(crate) fn coord_plane_tolerance(target: f64, coordinate: f64) -> f64 {
    PLANE_TOLERANCE_FACTOR * (1.0_f64).max(target.abs()).max(coordinate.abs())
}

/// Tolerance for distinct box-edge event coordinates (D-027).
pub(crate) fn event_tolerance(min: f64, max: f64) -> f64 {
    PLANE_TOLERANCE_FACTOR * (1.0_f64).max(min.abs()).max(max.abs())
}

/// Tolerance for a point's distance from a planar face.
pub(crate) fn plane_tolerance(origin: [f64; 3], point: [f64; 3]) -> f64 {
    let mut scale = 1.0_f64;
    for (origin_value, point_value) in origin.iter().zip(point.iter()) {
        scale = scale.max(origin_value.abs()).max(point_value.abs());
    }
    PLANE_TOLERANCE_FACTOR * scale
}

/// Absolute signed distance from a point to a plane with a unit normal.
pub(crate) fn plane_distance(origin: [f64; 3], normal: [f64; 3], point: [f64; 3]) -> f64 {
    let delta = [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ];
    dot(delta, normal).abs()
}

/// Samples a loop with [`AREA_SAMPLES`] uniform segments per edge, anchoring
/// each edge's first sample to its exact traversal-start vertex.
pub(crate) fn sample_loop(
    edges: &[Edge],
    vertices: &[Vertex],
    uses: &[EdgeUse],
) -> Result<Vec<[f64; 3]>, BrepError> {
    let sample_count =
        f64::from(u32::try_from(AREA_SAMPLES).map_err(|_| BrepError::IndexOverflow)?);
    let mut points = Vec::new();
    for used in uses {
        let edge = edges.get(used.edge).ok_or(BrepError::TopologyMismatch)?;
        let start_vertex = if used.forward { edge.start } else { edge.end };
        let start_point = vertices
            .get(start_vertex)
            .ok_or(BrepError::TopologyMismatch)?
            .point;
        let (low, high) = edge.curve.domain();
        for step in 0..=AREA_SAMPLES {
            if step == 0 {
                points.push(start_point);
                continue;
            }
            let step_f = f64::from(u32::try_from(step).map_err(|_| BrepError::IndexOverflow)?);
            let fraction = step_f / sample_count;
            let parameter = if used.forward {
                low + (high - low) * fraction
            } else {
                high - (high - low) * fraction
            };
            let point =
                eval_curve(&edge.curve, parameter).map_err(|source| BrepError::CapCurveEval {
                    edge: used.edge,
                    source,
                })?;
            points.push(point);
        }
    }
    Ok(points)
}

/// Vector area of a closed sampled loop projected onto `normal`.
pub(crate) fn signed_area(points: &[[f64; 3]], normal: [f64; 3]) -> f64 {
    let count = points.len();
    if count < 3 {
        return 0.0;
    }
    let mut cross_sum = [0.0_f64; 3];
    for index in 0..count {
        let Some(&current) = points.get(index) else {
            return f64::NAN;
        };
        let next = match index.checked_add(1) {
            Some(value) if value < count => value,
            _ => 0,
        };
        let Some(&following) = points.get(next) else {
            return f64::NAN;
        };
        let contribution = cross(current, following);
        cross_sum[0] += contribution[0];
        cross_sum[1] += contribution[1];
        cross_sum[2] += contribution[2];
    }
    let vector_area = [0.5 * cross_sum[0], 0.5 * cross_sum[1], 0.5 * cross_sum[2]];
    dot(vector_area, normal)
}

/// Area tolerance scaled by the largest absolute coordinate in the sample.
pub(crate) fn area_tolerance(points: &[[f64; 3]]) -> f64 {
    let mut max_abs = 0.0_f64;
    for point in points {
        for &value in point {
            let magnitude = value.abs();
            if !magnitude.is_finite() {
                return f64::INFINITY;
            }
            if magnitude > max_abs {
                max_abs = magnitude;
            }
        }
    }
    let scale = max_abs.max(1.0);
    AREA_TOLERANCE_FACTOR * scale * scale
}

/// Chooses the two projected axes after dropping the dominant normal axis.
pub(crate) fn projection_axes(normal: [f64; 3]) -> (usize, usize) {
    let mut drop_axis = 0_usize;
    let mut largest = normal.first().map_or(0.0, |value| value.abs());
    for (axis, value) in normal.iter().enumerate().skip(1) {
        let magnitude = value.abs();
        if magnitude > largest {
            largest = magnitude;
            drop_axis = axis;
        }
    }
    let mut axes = (0..3).filter(|&axis| axis != drop_axis);
    let first = axes.next().unwrap_or(0);
    let second = axes.next().unwrap_or(2);
    (first, second)
}

/// Projects 3D planar points to the chosen 2D coordinate axes.
pub(crate) fn project_points(points: &[[f64; 3]], axes: (usize, usize)) -> Vec<[f64; 2]> {
    points
        .iter()
        .map(|point| [point[axes.0], point[axes.1]])
        .collect()
}

/// Deterministic even-odd point-in-polygon test.
pub(crate) fn point_in_polygon(point: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    let count = polygon.len();
    if count < 3 {
        return false;
    }
    let mut inside = false;
    for index in 0..count {
        let Some(&current) = polygon.get(index) else {
            return false;
        };
        let next = match index.checked_add(1) {
            Some(value) if value < count => value,
            _ => 0,
        };
        let Some(&following) = polygon.get(next) else {
            return false;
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
