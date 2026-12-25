// SPDX-License-Identifier: Apache-2.0

//! P1-18: planar multi-loop entity and Euclidean validator tests.
//!
//! A hand-built unit cube pins a closed planar B-rep and its report. Targeted
//! mutations pin typed plane, planarity, loop structure, orientation,
//! degeneracy, containment and B-spline inner-loop failures; a two-edge lens
//! pins the legal minimum planar loop length.

use std::error::Error;

use tpms_brep::{
    Brep, BrepError, Edge, EdgeUse, Face, FaceGeometry, Plane, Shell, Vertex, validate_brep,
};
use tpms_fit::{BSplineCurve, BSplineSurface, ControlGrid};

fn linear_curve(a: [f64; 3], b: [f64; 3]) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b])?)
}

fn linear_edge(start: usize, end: usize, vertices: &[Vertex]) -> Result<Edge, Box<dyn Error>> {
    let a = vertices.get(start).ok_or("missing start vertex")?.point;
    let b = vertices.get(end).ok_or("missing end vertex")?.point;
    Ok(Edge {
        start,
        end,
        curve: linear_curve(a, b)?,
    })
}

fn bilinear_surface() -> Result<BSplineSurface, Box<dyn Error>> {
    let grid = ControlGrid::new(2, 2, vec![[0.0; 3]; 4])?;
    Ok(BSplineSurface::new(
        1,
        1,
        vec![0.0, 0.0, 1.0, 1.0],
        vec![0.0, 0.0, 1.0, 1.0],
        grid,
    )?)
}

fn plane_uses(uses: &[(usize, bool)]) -> Vec<EdgeUse> {
    uses.iter()
        .map(|&(edge, forward)| EdgeUse { edge, forward })
        .collect()
}

fn plane_face(origin: [f64; 3], normal: [f64; 3], uses: &[(usize, bool)]) -> Face {
    Face {
        geometry: FaceGeometry::Plane(Plane { origin, normal }),
        same_sense: true,
        outer: plane_uses(uses),
        inner: Vec::new(),
    }
}

fn cube() -> Result<Brep, Box<dyn Error>> {
    let points = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
    ];
    let vertices: Vec<Vertex> = points.iter().map(|&point| Vertex { point }).collect();
    let pairs = [
        (0, 1),
        (2, 3),
        (0, 2),
        (1, 3),
        (4, 5),
        (6, 7),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut edges = Vec::with_capacity(pairs.len());
    for &(start, end) in &pairs {
        edges.push(linear_edge(start, end, &vertices)?);
    }
    let faces = vec![
        plane_face(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, -1.0],
            &[(2, true), (1, true), (3, false), (0, false)],
        ),
        plane_face(
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            &[(4, true), (7, true), (5, false), (6, false)],
        ),
        plane_face(
            [0.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            &[(0, true), (9, true), (4, false), (8, false)],
        ),
        plane_face(
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            &[(10, true), (5, true), (11, false), (1, false)],
        ),
        plane_face(
            [0.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            &[(8, true), (6, true), (10, false), (2, false)],
        ),
        plane_face(
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            &[(3, true), (11, true), (7, false), (9, false)],
        ),
    ];
    Ok(Brep {
        vertices,
        edges,
        faces,
        shells: vec![Shell {
            faces: (0..6).collect(),
        }],
    })
}

fn reversed(uses: &[EdgeUse]) -> Vec<EdgeUse> {
    uses.iter()
        .rev()
        .map(|used| EdgeUse {
            edge: used.edge,
            forward: !used.forward,
        })
        .collect()
}

fn expect_error(brep: &Brep, expected: BrepError) {
    assert_eq!(validate_brep(brep).err(), Some(expected));
}

fn push_edge(
    brep: &mut Brep,
    start: usize,
    end: usize,
    start_point: [f64; 3],
    end_point: [f64; 3],
) -> Result<usize, Box<dyn Error>> {
    let edge = linear_edge(start, end, &brep.vertices)?;
    assert_eq!(brep.vertices.get(start).map(|v| v.point), Some(start_point));
    assert_eq!(brep.vertices.get(end).map(|v| v.point), Some(end_point));
    brep.edges.push(edge);
    Ok(brep.edges.len() - 1)
}

#[test]
fn planar_cube_validates_as_one_closed_shell() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    let report = validate_brep(&brep)?;
    assert_eq!(report.vertices, 8);
    assert_eq!(report.edges, 12);
    assert_eq!(report.faces, 6);
    assert_eq!(report.shells.len(), 1);
    let shell = report.shells.first().ok_or("missing shell")?;
    assert_eq!(shell.vertices, 8);
    assert_eq!(shell.edges, 12);
    assert_eq!(shell.faces, 6);
    assert_eq!(shell.euler_characteristic, 2);
    assert_eq!(shell.genus, 0);
    assert_eq!(report.euler_characteristic, 2);
    assert_eq!(report.genus, 0);
    Ok(())
}

#[test]
fn planar_plane_and_planarity_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = cube()?;
    bad.faces[0].geometry = FaceGeometry::Plane(Plane {
        origin: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 2.0],
    });
    expect_error(&bad, BrepError::InvalidPlaneNormal { face: 0 });

    let mut bad = cube()?;
    bad.faces[0].geometry = FaceGeometry::Plane(Plane {
        origin: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 0.0],
    });
    expect_error(&bad, BrepError::InvalidPlaneNormal { face: 0 });

    let mut bad = cube()?;
    bad.faces[0].geometry = FaceGeometry::Plane(Plane {
        origin: [f64::NAN, 0.0, 0.0],
        normal: [0.0, 0.0, -1.0],
    });
    expect_error(&bad, BrepError::NonFiniteFaceGeometry { face: 0 });

    let mut bad = cube()?;
    bad.faces[0].geometry = FaceGeometry::Plane(Plane {
        origin: [0.0, 0.0, 0.0],
        normal: [0.0, f64::INFINITY, -1.0],
    });
    expect_error(&bad, BrepError::NonFiniteFaceGeometry { face: 0 });

    let mut bad = cube()?;
    bad.faces[0].geometry = FaceGeometry::Plane(Plane {
        origin: [0.0, 0.0, 0.25],
        normal: [0.0, 0.0, -1.0],
    });
    expect_error(&bad, BrepError::FaceVertexOffPlane { face: 0, vertex: 0 });

    let mut bad = cube()?;
    let p0 = bad.vertices.first().ok_or("missing vertex 0")?.point;
    let p2 = bad.vertices.get(2).ok_or("missing vertex 2")?.point;
    let lifted = BSplineCurve::new(
        2,
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        vec![p0, [0.0, 0.5, 0.2], p2],
    )?;
    bad.edges.get_mut(2).ok_or("missing edge 2")?.curve = lifted;
    expect_error(&bad, BrepError::FaceEdgeOffPlane { face: 0, edge: 2 });

    let mut bad = cube()?;
    bad.faces[0].geometry = FaceGeometry::BSpline(bilinear_surface()?);
    let outer = bad.faces[0].outer.clone();
    bad.faces[0].inner = vec![outer];
    expect_error(&bad, BrepError::InnerLoopsOnSplineFace { face: 0 });
    Ok(())
}

#[test]
fn planar_loop_structure_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = cube()?;
    bad.faces[0].outer.truncate(1);
    expect_error(&bad, BrepError::DegenerateFaceLoop { face: 0, uses: 1 });

    let mut bad = cube()?;
    bad.faces[0].inner = vec![vec![EdgeUse {
        edge: 0,
        forward: true,
    }]];
    expect_error(&bad, BrepError::DegenerateFaceLoop { face: 0, uses: 1 });

    let mut bad = cube()?;
    let outer = bad.faces[0].outer.clone();
    bad.faces[0].inner = vec![outer];
    expect_error(&bad, BrepError::DuplicateFaceEdge { face: 0, edge: 2 });

    let mut bad = cube()?;
    bad.vertices.push(Vertex {
        point: [0.25, 0.25, 0.0],
    });
    bad.vertices.push(Vertex {
        point: [0.75, 0.25, 0.0],
    });
    let first = push_edge(&mut bad, 0, 8, [0.0, 0.0, 0.0], [0.25, 0.25, 0.0])?;
    let second = push_edge(&mut bad, 8, 9, [0.25, 0.25, 0.0], [0.75, 0.25, 0.0])?;
    let third = push_edge(&mut bad, 9, 0, [0.75, 0.25, 0.0], [0.0, 0.0, 0.0])?;
    bad.faces[0].inner = vec![vec![
        EdgeUse {
            edge: first,
            forward: true,
        },
        EdgeUse {
            edge: second,
            forward: true,
        },
        EdgeUse {
            edge: third,
            forward: true,
        },
    ]];
    expect_error(&bad, BrepError::RepeatedFaceVertex { face: 0, vertex: 0 });
    Ok(())
}

#[test]
fn planar_orientation_and_area_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = cube()?;
    let outer = bad.faces[0].outer.clone();
    bad.faces[0].outer = reversed(&outer);
    expect_error(
        &bad,
        BrepError::PlanarLoopOrientation {
            face: 0,
            loop_index: 0,
        },
    );

    let mut bad = cube()?;
    bad.vertices.push(Vertex {
        point: [0.25, 0.25, 0.0],
    });
    bad.vertices.push(Vertex {
        point: [0.75, 0.25, 0.0],
    });
    bad.vertices.push(Vertex {
        point: [0.75, 0.75, 0.0],
    });
    let first = push_edge(&mut bad, 8, 9, [0.25, 0.25, 0.0], [0.75, 0.25, 0.0])?;
    let second = push_edge(&mut bad, 9, 10, [0.75, 0.25, 0.0], [0.75, 0.75, 0.0])?;
    let third = push_edge(&mut bad, 10, 8, [0.75, 0.75, 0.0], [0.25, 0.25, 0.0])?;
    bad.faces[0].inner = vec![vec![
        EdgeUse {
            edge: third,
            forward: false,
        },
        EdgeUse {
            edge: second,
            forward: false,
        },
        EdgeUse {
            edge: first,
            forward: false,
        },
    ]];
    expect_error(
        &bad,
        BrepError::PlanarLoopOrientation {
            face: 0,
            loop_index: 1,
        },
    );

    let mut bad = cube()?;
    let duplicate = linear_edge(0, 1, &bad.vertices)?;
    bad.edges.push(duplicate);
    bad.faces[0].outer = vec![
        EdgeUse {
            edge: 0,
            forward: true,
        },
        EdgeUse {
            edge: 12,
            forward: false,
        },
    ];
    expect_error(
        &bad,
        BrepError::DegeneratePlanarLoop {
            face: 0,
            loop_index: 0,
        },
    );
    Ok(())
}

#[test]
fn planar_hole_containment_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = cube()?;
    bad.vertices.push(Vertex {
        point: [2.0, 0.0, 0.0],
    });
    bad.vertices.push(Vertex {
        point: [3.0, 0.0, 0.0],
    });
    bad.vertices.push(Vertex {
        point: [3.0, 1.0, 0.0],
    });
    let first = push_edge(&mut bad, 8, 9, [2.0, 0.0, 0.0], [3.0, 0.0, 0.0])?;
    let second = push_edge(&mut bad, 9, 10, [3.0, 0.0, 0.0], [3.0, 1.0, 0.0])?;
    let third = push_edge(&mut bad, 10, 8, [3.0, 1.0, 0.0], [2.0, 0.0, 0.0])?;
    bad.faces[0].inner = vec![vec![
        EdgeUse {
            edge: first,
            forward: true,
        },
        EdgeUse {
            edge: second,
            forward: true,
        },
        EdgeUse {
            edge: third,
            forward: true,
        },
    ]];
    expect_error(
        &bad,
        BrepError::PlanarHoleNotContained {
            face: 0,
            loop_index: 1,
        },
    );
    Ok(())
}

#[test]
fn two_edge_lens_loop_is_a_valid_planar_face() -> Result<(), Box<dyn Error>> {
    let vertices = vec![
        Vertex {
            point: [-1.0, 0.0, 0.0],
        },
        Vertex {
            point: [1.0, 0.0, 0.0],
        },
    ];
    let upper = BSplineCurve::new(
        2,
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        vec![[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
    )?;
    let lower = BSplineCurve::new(
        2,
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        vec![[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]],
    )?;
    let edges = vec![
        Edge {
            start: 0,
            end: 1,
            curve: upper,
        },
        Edge {
            start: 0,
            end: 1,
            curve: lower,
        },
    ];
    let faces = vec![
        plane_face([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], &[(0, true), (1, false)]),
        plane_face([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], &[(1, true), (0, false)]),
    ];
    let brep = Brep {
        vertices,
        edges,
        faces,
        shells: vec![Shell { faces: vec![0, 1] }],
    };
    for face in &brep.faces {
        assert_eq!(face.outer.len(), 2, "two-edge lens loops are legal");
    }
    let report = validate_brep(&brep)?;
    assert_eq!(report.vertices, 2);
    assert_eq!(report.edges, 2);
    assert_eq!(report.faces, 2);
    let shell = report.shells.first().ok_or("missing lens shell")?;
    assert_eq!(shell.euler_characteristic, 2);
    assert_eq!(shell.genus, 0);
    Ok(())
}
