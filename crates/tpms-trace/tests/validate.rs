// SPDX-License-Identifier: Apache-2.0

//! P1-10: layout topology validator tests.
//!
//! Gyroid, Schwarz P and Schwarz D layouts pin the valid topology reports.
//! Hand-built closed surfaces cover a sphere, higher-genus-free and
//! disconnected components; deliberately broken layouts cover every typed
//! validation failure, determinism and error formatting.

use std::error::Error;
use std::f64::consts::TAU;

use tpms_field::{Arena, Axis, ExprError, Field, Preset};
use tpms_trace::{
    Cell, Dart, Layout, LayoutComponentReport, LayoutEdge, LayoutFace, LayoutOpts, LayoutReport,
    LayoutValidationError, LayoutVertex, Plane, Polyline, SurfaceSpec, build_layout,
    validate_layout,
};

fn field_for_preset(preset: Preset) -> Result<Field, ExprError> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Field::new(arena, root, Vec::new())
}

fn dart(edge: usize, forward: bool) -> Dart {
    Dart { edge, forward }
}

fn make_edge(start: usize, end: usize, points: &[[f64; 3]]) -> LayoutEdge {
    let start_point = points.get(start).copied().unwrap_or([0.0; 3]);
    let end_point = points.get(end).copied().unwrap_or([0.0; 3]);
    let delta = [
        end_point[0] - start_point[0],
        end_point[1] - start_point[1],
        end_point[2] - start_point[2],
    ];
    let length = delta[0].hypot(delta[1]).hypot(delta[2]);
    LayoutEdge {
        start,
        end,
        plane: Plane {
            axis: Axis::X,
            offset: 0.0,
        },
        curve: Polyline {
            points: vec![start_point, end_point],
            arc_lengths: vec![0.0, length],
            closed: false,
        },
        start_tangent: [0.0, 0.0, 1.0],
        end_tangent: [0.0, 0.0, 1.0],
    }
}

fn synthetic_layout(
    points: &[[f64; 3]],
    edge_ends: &[(usize, usize)],
    face_darts: &[Vec<Dart>],
) -> Layout {
    let vertices = points.iter().map(|&point| LayoutVertex { point }).collect();
    let edges = edge_ends
        .iter()
        .map(|&(start, end)| make_edge(start, end, points))
        .collect();
    let faces = face_darts
        .iter()
        .map(|darts| LayoutFace {
            darts: darts.clone(),
            sub_box: [0; 3],
        })
        .collect();
    Layout {
        cell: Cell {
            min: [0.0; 3],
            max: [1.0; 3],
        },
        vertices,
        edges,
        faces,
    }
}

type TetrahedronParts = (Vec<[f64; 3]>, Vec<(usize, usize)>, Vec<Vec<Dart>>);

fn tetrahedron_spec() -> TetrahedronParts {
    let points = vec![
        [1.0, 1.0, 1.0],
        [1.0, -1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
    ];
    let edge_ends = vec![(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let faces = vec![
        vec![dart(0, true), dart(3, true), dart(1, false)],
        vec![dart(1, true), dart(5, true), dart(2, false)],
        vec![dart(2, true), dart(4, false), dart(0, false)],
        vec![dart(4, true), dart(5, false), dart(3, false)],
    ];
    (points, edge_ends, faces)
}

fn tetrahedron() -> Layout {
    let (points, edge_ends, faces) = tetrahedron_spec();
    synthetic_layout(&points, &edge_ends, &faces)
}

fn two_disjoint_tetrahedra() -> Layout {
    let (mut points, base_edges, base_faces) = tetrahedron_spec();
    let offset = points.len();
    points.extend([
        [5.0, 1.0, 1.0],
        [5.0, -1.0, -1.0],
        [3.0, 1.0, -1.0],
        [3.0, -1.0, 1.0],
    ]);
    let mut edge_ends = base_edges.clone();
    let edge_base = edge_ends.len();
    for &(start, end) in &base_edges {
        edge_ends.push((start + offset, end + offset));
    }
    let mut faces = base_faces.clone();
    for face in &base_faces {
        let shifted = face
            .iter()
            .map(|dart| Dart {
                edge: dart.edge + edge_base,
                forward: dart.forward,
            })
            .collect();
        faces.push(shifted);
    }
    synthetic_layout(&points, &edge_ends, &faces)
}

fn pinched_tetrahedra() -> Layout {
    let points = vec![
        [1.0, 1.0, 1.0],
        [1.0, -1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [5.0, 1.0, 1.0],
        [5.0, -1.0, -1.0],
        [3.0, 1.0, -1.0],
    ];
    let edge_ends = vec![
        (0, 1),
        (0, 2),
        (0, 3),
        (1, 2),
        (1, 3),
        (2, 3),
        (0, 4),
        (0, 5),
        (0, 6),
        (4, 5),
        (4, 6),
        (5, 6),
    ];
    let faces = vec![
        vec![dart(0, true), dart(3, true), dart(1, false)],
        vec![dart(1, true), dart(5, true), dart(2, false)],
        vec![dart(2, true), dart(4, false), dart(0, false)],
        vec![dart(4, true), dart(5, false), dart(3, false)],
        vec![dart(6, true), dart(9, true), dart(7, false)],
        vec![dart(7, true), dart(11, true), dart(8, false)],
        vec![dart(8, true), dart(10, false), dart(6, false)],
        vec![dart(10, true), dart(11, false), dart(9, false)],
    ];
    synthetic_layout(&points, &edge_ends, &faces)
}

#[test]
fn gyroid_schwarz_p_and_schwarz_d_layouts_validate() -> Result<(), Box<dyn Error>> {
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let opts = LayoutOpts::default();
    let gyroid = LayoutReport {
        vertices: 8,
        edges: 24,
        faces: 8,
        darts: 48,
        components: vec![LayoutComponentReport {
            vertices: 8,
            edges: 24,
            faces: 8,
            euler_characteristic: -8,
            genus: 5,
        }],
    };
    let schwarz_p = LayoutReport {
        vertices: 12,
        edges: 24,
        faces: 8,
        darts: 48,
        components: vec![LayoutComponentReport {
            vertices: 12,
            edges: 24,
            faces: 8,
            euler_characteristic: -4,
            genus: 3,
        }],
    };
    let schwarz_d_component = LayoutComponentReport {
        vertices: 4,
        edges: 12,
        faces: 8,
        euler_characteristic: 0,
        genus: 1,
    };
    let schwarz_d = LayoutReport {
        vertices: 8,
        edges: 24,
        faces: 16,
        darts: 48,
        components: vec![schwarz_d_component, schwarz_d_component],
    };
    let cases = [
        (Preset::Gyroid, gyroid),
        (Preset::SchwarzP, schwarz_p),
        (Preset::SchwarzD, schwarz_d),
    ];
    for (preset, expected) in cases {
        let field = field_for_preset(preset)?;
        let spec = SurfaceSpec {
            field: &field,
            level: 0.0,
            tol: 1e-10,
        };
        let layout = build_layout(&spec, cell, &opts)?;
        let report = validate_layout(&layout)?;
        assert_eq!(report, expected, "{} report", preset.name());
        assert_eq!(
            report.euler_characteristic(),
            expected.euler_characteristic(),
            "{} chi",
            preset.name()
        );
        assert_eq!(report.genus(), expected.genus(), "{} genus", preset.name());
        assert_eq!(
            validate_layout(&layout)?,
            report,
            "{} determinism",
            preset.name()
        );
    }
    Ok(())
}

#[test]
fn hand_built_closed_surfaces_report_sphere_and_components() -> Result<(), Box<dyn Error>> {
    let sphere = validate_layout(&tetrahedron())?;
    assert_eq!(sphere.vertices, 4);
    assert_eq!(sphere.edges, 6);
    assert_eq!(sphere.faces, 4);
    assert_eq!(sphere.darts, 12);
    let tetrahedron_report = LayoutComponentReport {
        vertices: 4,
        edges: 6,
        faces: 4,
        euler_characteristic: 2,
        genus: 0,
    };
    assert_eq!(sphere.components, vec![tetrahedron_report]);
    assert_eq!(sphere.euler_characteristic(), 2);
    assert_eq!(sphere.genus(), 0);

    let two = validate_layout(&two_disjoint_tetrahedra())?;
    assert_eq!(two.vertices, 8);
    assert_eq!(two.edges, 12);
    assert_eq!(two.faces, 8);
    assert_eq!(two.darts, 24);
    assert_eq!(two.components, vec![tetrahedron_report, tetrahedron_report]);
    assert_eq!(two.euler_characteristic(), 4);
    assert_eq!(two.genus(), 0);
    Ok(())
}

#[test]
fn invalid_cells_and_empty_layouts_fail_typed() {
    let mut layout = tetrahedron();
    layout.cell = Cell {
        min: [0.0; 3],
        max: [1.0, 0.0, 1.0],
    };
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::InvalidCell)
    );
    layout.cell = Cell {
        min: [0.0; 3],
        max: [f64::NAN, 1.0, 1.0],
    };
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::InvalidCell)
    );

    let mut empty = tetrahedron();
    empty.vertices.clear();
    assert_eq!(
        validate_layout(&empty),
        Err(LayoutValidationError::EmptyLayout)
    );
    let mut empty = tetrahedron();
    empty.edges.clear();
    assert_eq!(
        validate_layout(&empty),
        Err(LayoutValidationError::EmptyLayout)
    );
    let mut empty = tetrahedron();
    empty.faces.clear();
    assert_eq!(
        validate_layout(&empty),
        Err(LayoutValidationError::EmptyLayout)
    );
}

#[test]
fn malformed_vertices_and_edges_fail_typed() {
    let mut layout = tetrahedron();
    if let Some(vertex) = layout.vertices.get_mut(1) {
        vertex.point[2] = f64::INFINITY;
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::InvalidVertex { vertex: 1 })
    );

    let mut layout = tetrahedron();
    layout.vertices.push(LayoutVertex { point: [0.5; 3] });
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::IsolatedVertex { vertex: 4 })
    );

    let mut layout = tetrahedron();
    if let Some(edge) = layout.edges.get_mut(2) {
        edge.end = 9;
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::MissingVertex { edge: 2, vertex: 9 })
    );
}

#[test]
fn malformed_faces_fail_typed() {
    let mut layout = tetrahedron();
    if let Some(face) = layout.faces.get_mut(0) {
        face.sub_box[2] = 2;
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::InvalidSubBox { face: 0 })
    );

    let mut layout = tetrahedron();
    if let Some(face) = layout.faces.get_mut(0) {
        face.darts.truncate(2);
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::DegenerateFace { face: 0 })
    );

    let mut layout = tetrahedron();
    if let Some(face) = layout.faces.get_mut(1)
        && let Some(dart) = face.darts.first_mut()
    {
        dart.edge = 77;
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::MissingEdge { face: 1, edge: 77 })
    );

    let mut layout = tetrahedron();
    if let Some(face) = layout.faces.get_mut(0)
        && let Some(second) = face.darts.get(1).copied()
        && let Some(first) = face.darts.first_mut()
    {
        *first = second;
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::DegenerateFace { face: 0 })
    );

    let mut layout = tetrahedron();
    if let Some(face) = layout.faces.get_mut(0)
        && let Some(second) = face.darts.get_mut(1)
    {
        *second = dart(4, true);
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::FaceNotClosed { face: 0, dart: 1 })
    );
}

#[test]
fn edge_use_and_orientation_failures_are_typed() {
    let mut layout = tetrahedron();
    layout.faces.remove(0);
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::EdgeUse { edge: 0, uses: 1 })
    );

    let mut layout = tetrahedron();
    if let Some(first_face) = layout.faces.first().cloned() {
        layout.faces.push(first_face);
    }
    assert_eq!(
        validate_layout(&layout),
        Err(LayoutValidationError::EdgeUse { edge: 0, uses: 3 })
    );

    let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let edge_ends = [(0, 1), (1, 2), (2, 0)];
    let face = vec![dart(0, true), dart(1, true), dart(2, true)];
    let pillow = synthetic_layout(&points, &edge_ends, &[face.clone(), face]);
    assert_eq!(
        validate_layout(&pillow),
        Err(LayoutValidationError::EdgeOrientation {
            edge: 0,
            forward: 2,
            backward: 0,
        })
    );
}

#[test]
fn pinched_component_fails_euler_characteristic() {
    assert_eq!(
        validate_layout(&pinched_tetrahedra()),
        Err(LayoutValidationError::EulerCharacteristic {
            component: 0,
            vertices: 7,
            edges: 12,
            faces: 8,
            chi: 3,
        })
    );
}

#[test]
fn validation_error_display_and_error_trait_are_stable() {
    let cases: Vec<(LayoutValidationError, &str)> = vec![
        (
            LayoutValidationError::InvalidCell,
            "layout cell must have finite, strictly increasing bounds with a representable midpoint",
        ),
        (LayoutValidationError::EmptyLayout, "layout graph is empty"),
        (
            LayoutValidationError::InvalidVertex { vertex: 1 },
            "layout vertex 1 has a non-finite coordinate",
        ),
        (
            LayoutValidationError::MissingVertex { edge: 2, vertex: 3 },
            "layout edge 2 references missing vertex 3",
        ),
        (
            LayoutValidationError::IsolatedVertex { vertex: 4 },
            "layout vertex 4 is not incident to any edge",
        ),
        (
            LayoutValidationError::InvalidSubBox { face: 5 },
            "layout face 5 has a sub-box bit outside 0..=1",
        ),
        (
            LayoutValidationError::DegenerateFace { face: 6 },
            "layout face 6 is degenerate or repeats a dart or start vertex",
        ),
        (
            LayoutValidationError::MissingEdge { face: 7, edge: 8 },
            "layout face 7 references missing edge 8",
        ),
        (
            LayoutValidationError::FaceNotClosed { face: 9, dart: 2 },
            "layout face 9 is not closed at dart 2",
        ),
        (
            LayoutValidationError::EdgeUse { edge: 3, uses: 1 },
            "layout edge 3 must be used twice across faces, got 1",
        ),
        (
            LayoutValidationError::EdgeOrientation {
                edge: 4,
                forward: 2,
                backward: 0,
            },
            "layout edge 4 must be used once in each direction, got 2 forward and 0 backward",
        ),
        (
            LayoutValidationError::EulerCharacteristic {
                component: 0,
                vertices: 7,
                edges: 12,
                faces: 8,
                chi: 3,
            },
            "layout component 0 has invalid Euler characteristic 3 (V 7, E 12, F 8); expected an even value at most 2",
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(error.to_string(), expected, "{error:?}");
        let dynamic: &dyn Error = &error;
        assert!(dynamic.source().is_none(), "{error:?}: unexpected source");
    }
}
