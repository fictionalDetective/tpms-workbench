// SPDX-License-Identifier: Apache-2.0

//! Shared synthetic curved-solid fixture for the STEP integration tests and the
//! dev-only `FreeCAD` validation fixture generator (P1-22).

use std::error::Error;

use tpms_brep::{Brep, Edge, EdgeUse, Face, FaceGeometry, Plane, Shell, Vertex};
use tpms_fit::{BSplineCurve, BSplineSurface, ControlGrid};

const COORDS: [f64; 4] = [0.0, 10.0 / 3.0, 20.0 / 3.0, 10.0];

fn linear_curve(start: [f64; 3], end: [f64; 3]) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(
        1,
        vec![0.0, 0.0, 1.0, 1.0],
        vec![start, end],
    )?)
}

fn cubic_curve(controls: [[f64; 3]; 4]) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(
        3,
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        controls.to_vec(),
    )?)
}

fn top_surface() -> Result<BSplineSurface, Box<dyn Error>> {
    let mut controls = Vec::with_capacity(16);
    for (row, &x) in COORDS.iter().enumerate() {
        for (col, &y) in COORDS.iter().enumerate() {
            let interior = (1..=2).contains(&row) && (1..=2).contains(&col);
            controls.push([x, y, if interior { 12.0 } else { 10.0 }]);
        }
    }
    let grid = ControlGrid::new(4, 4, controls)?;
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    Ok(BSplineSurface::new(3, 3, knots.clone(), knots, grid)?)
}

fn edge_uses(uses: &[(usize, bool)]) -> Vec<EdgeUse> {
    uses.iter()
        .map(|&(edge, forward)| EdgeUse { edge, forward })
        .collect()
}

fn vertex_list() -> Vec<Vertex> {
    [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, 0.0, 10.0],
        [10.0, 0.0, 10.0],
        [10.0, 10.0, 10.0],
        [0.0, 10.0, 10.0],
    ]
    .into_iter()
    .map(|point| Vertex { point })
    .collect()
}

fn top_edge_controls() -> [[[f64; 3]; 4]; 4] {
    let [c0, c1, c2, c3] = COORDS;
    [
        [
            [c0, 0.0, 10.0],
            [c1, 0.0, 10.0],
            [c2, 0.0, 10.0],
            [c3, 0.0, 10.0],
        ],
        [
            [10.0, c0, 10.0],
            [10.0, c1, 10.0],
            [10.0, c2, 10.0],
            [10.0, c3, 10.0],
        ],
        [
            [c3, 10.0, 10.0],
            [c2, 10.0, 10.0],
            [c1, 10.0, 10.0],
            [c0, 10.0, 10.0],
        ],
        [
            [0.0, c3, 10.0],
            [0.0, c2, 10.0],
            [0.0, c1, 10.0],
            [0.0, c0, 10.0],
        ],
    ]
}

fn linear_edge(vertices: &[Vertex], start: usize, end: usize) -> Result<Edge, Box<dyn Error>> {
    let start_vertex = vertices.get(start).ok_or("missing start vertex")?;
    let end_vertex = vertices.get(end).ok_or("missing end vertex")?;
    Ok(Edge {
        start,
        end,
        curve: linear_curve(start_vertex.point, end_vertex.point)?,
    })
}

fn curved_edges(vertices: &[Vertex]) -> Result<Vec<Edge>, Box<dyn Error>> {
    let linear_pairs = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let top_pairs = [(4, 5), (5, 6), (6, 7), (7, 4)];
    let mut edges = Vec::with_capacity(12);
    for &(start, end) in linear_pairs.iter().take(4) {
        edges.push(linear_edge(vertices, start, end)?);
    }
    for (&(start, end), controls) in top_pairs.iter().zip(top_edge_controls()) {
        edges.push(Edge {
            start,
            end,
            curve: cubic_curve(controls)?,
        });
    }
    for &(start, end) in linear_pairs.iter().skip(4) {
        edges.push(linear_edge(vertices, start, end)?);
    }
    Ok(edges)
}

fn planar_face(
    origin: [f64; 3],
    normal: [f64; 3],
    same_sense: bool,
    uses: &[(usize, bool)],
) -> Face {
    Face {
        geometry: FaceGeometry::Plane(Plane { origin, normal }),
        same_sense,
        outer: edge_uses(uses),
        inner: Vec::new(),
    }
}

fn curved_faces() -> Result<Vec<Face>, Box<dyn Error>> {
    Ok(vec![
        planar_face(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, -1.0],
            true,
            &[(3, false), (2, false), (1, false), (0, false)],
        ),
        planar_face(
            [0.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            true,
            &[(0, true), (9, true), (4, false), (8, false)],
        ),
        planar_face(
            [10.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            false,
            &[(1, true), (10, true), (5, false), (9, false)],
        ),
        planar_face(
            [0.0, 10.0, 0.0],
            [0.0, 1.0, 0.0],
            true,
            &[(2, true), (11, true), (6, false), (10, false)],
        ),
        planar_face(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            false,
            &[(8, true), (7, false), (11, false), (3, true)],
        ),
        Face {
            geometry: FaceGeometry::BSpline(top_surface()?),
            same_sense: true,
            outer: edge_uses(&[(4, true), (5, true), (6, true), (7, true)]),
            inner: Vec::new(),
        },
    ])
}

/// Ten-millimetre box `[0,10]^3` with five planar faces and one bicubic top
/// patch `z = 10 + 18 u (1-u) v (1-v)` (control net boundary `z=10`, interior
/// `z=12`). Exact enclosed volume is `1050 mm^3`.
pub fn curved_solid() -> Result<Brep, Box<dyn Error>> {
    let vertices = vertex_list();
    let edges = curved_edges(&vertices)?;
    let faces = curved_faces()?;
    Ok(Brep {
        vertices,
        edges,
        faces,
        shells: vec![Shell {
            faces: vec![0, 1, 2, 3, 4, 5],
        }],
    })
}
