// SPDX-License-Identifier: Apache-2.0

//! P1-17: B-rep topology, skin assembly and validation tests.
//!
//! Hand-built closed tetrahedra pin the Euclidean validator and its typed
//! malformed-mutation errors. Gyroid and Schwarz P skin assemblies pin
//! canonical shared-edge class counts, periodic genus, finite boundary
//! ledgers, orientation tags, loop reversal, determinism, fit-option
//! failures and budget exhaustion; Schwarz D's split failure is pinned as the
//! known P1-09 limitation that leaves it unassembled in P1-17.

use std::collections::BTreeMap;
use std::error::Error;
use std::f64::consts::TAU;

use tpms_brep::{
    Brep, BrepError, BrepShellReport, Edge, EdgeEndpoint, EdgeUse, Face, FaceGeometry, Shell,
    SkinAssembly, SkinSide, Vertex, assemble_skin, validate_brep, validate_skin_assembly,
};
use tpms_field::{Arena, Field, Preset};
use tpms_fit::{BSplineCurve, BSplineSurface, ControlGrid, FitError, FitOpts};
use tpms_trace::{
    Cell, LayoutOpts, ProjectError, SplitError, SplitOpts, SurfaceSpec, build_layout, split_layout,
};

fn linear_curve(a: [f64; 3], b: [f64; 3]) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b])?)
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

fn linear_edge(start: usize, end: usize, vertices: &[Vertex]) -> Result<Edge, Box<dyn Error>> {
    let a = vertices.get(start).ok_or("missing start vertex")?.point;
    let b = vertices.get(end).ok_or("missing end vertex")?.point;
    Ok(Edge {
        start,
        end,
        curve: linear_curve(a, b)?,
    })
}

fn face(edges: &[(usize, bool)]) -> Result<Face, Box<dyn Error>> {
    Ok(Face {
        geometry: FaceGeometry::BSpline(bilinear_surface()?),
        same_sense: true,
        outer: edges
            .iter()
            .map(|&(edge, forward)| EdgeUse { edge, forward })
            .collect(),
        inner: Vec::new(),
    })
}

fn tetrahedron() -> Result<Brep, Box<dyn Error>> {
    let vertices = vec![
        Vertex {
            point: [0.0, 0.0, 0.0],
        },
        Vertex {
            point: [1.0, 0.0, 0.0],
        },
        Vertex {
            point: [0.0, 1.0, 0.0],
        },
        Vertex {
            point: [0.0, 0.0, 1.0],
        },
    ];
    let pairs = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];
    let mut edges = Vec::new();
    for &(start, end) in &pairs {
        edges.push(linear_edge(start, end, &vertices)?);
    }
    let faces = vec![
        face(&[(0, true), (1, true), (2, true)])?,
        face(&[(3, true), (4, false), (0, false)])?,
        face(&[(4, true), (5, false), (1, false)])?,
        face(&[(5, true), (3, false), (2, false)])?,
    ];
    Ok(Brep {
        vertices,
        edges,
        faces,
        shells: vec![Shell {
            faces: vec![0, 1, 2, 3],
        }],
    })
}

fn two_tetrahedra() -> Result<Brep, Box<dyn Error>> {
    let single = tetrahedron()?;
    let mut brep = single.clone();
    let offset = brep.vertices.len();
    for vertex in &single.vertices {
        brep.vertices.push(Vertex {
            point: [vertex.point[0] + 4.0, vertex.point[1], vertex.point[2]],
        });
    }
    for edge in &single.edges {
        let a = brep.vertices[edge.start + offset].point;
        let b = brep.vertices[edge.end + offset].point;
        brep.edges.push(Edge {
            start: edge.start + offset,
            end: edge.end + offset,
            curve: linear_curve(a, b)?,
        });
    }
    let face_offset = brep.faces.len();
    for record in &single.faces {
        let offset_loop = |uses: &[EdgeUse]| -> Vec<EdgeUse> {
            uses.iter()
                .map(|used| EdgeUse {
                    edge: used.edge + single.edges.len(),
                    forward: used.forward,
                })
                .collect()
        };
        brep.faces.push(Face {
            geometry: record.geometry.clone(),
            same_sense: record.same_sense,
            outer: offset_loop(&record.outer),
            inner: record.inner.iter().map(|uses| offset_loop(uses)).collect(),
        });
    }
    brep.shells.push(Shell {
        faces: (face_offset..brep.faces.len()).collect(),
    });
    Ok(brep)
}

fn expect_brep_error(result: Result<tpms_brep::BrepReport, BrepError>, expected: BrepError) {
    assert_eq!(result.err(), Some(expected));
}

#[test]
fn tetrahedron_validates_and_two_shells_report() -> Result<(), Box<dyn Error>> {
    let one = tetrahedron()?;
    let report = validate_brep(&one)?;
    assert_eq!(
        report,
        tpms_brep::BrepReport {
            vertices: 4,
            edges: 6,
            faces: 4,
            shells: vec![BrepShellReport {
                shell: 0,
                vertices: 4,
                edges: 6,
                faces: 4,
                euler_characteristic: 2,
                genus: 0,
            }],
            euler_characteristic: 2,
            genus: 0,
        }
    );
    let two = two_tetrahedra()?;
    let report = validate_brep(&two)?;
    assert_eq!(report.shells.len(), 2);
    assert_eq!(report.vertices, 8);
    assert_eq!(report.edges, 12);
    assert_eq!(report.faces, 8);
    assert_eq!(report.euler_characteristic, 4);
    assert_eq!(report.genus, 0);
    for (index, shell) in report.shells.iter().enumerate() {
        assert_eq!(shell.shell, index);
        assert_eq!(shell.euler_characteristic, 2);
        assert_eq!(shell.genus, 0);
    }
    Ok(())
}

#[test]
fn empty_and_unused_records_fail_typed() -> Result<(), Box<dyn Error>> {
    let empty = Brep {
        vertices: Vec::new(),
        edges: Vec::new(),
        faces: Vec::new(),
        shells: Vec::new(),
    };
    expect_brep_error(validate_brep(&empty), BrepError::EmptyBrep);

    let mut bad = tetrahedron()?;
    bad.vertices.push(Vertex {
        point: [9.0, 9.0, 9.0],
    });
    expect_brep_error(validate_brep(&bad), BrepError::UnusedVertex { vertex: 4 });

    let mut bad = tetrahedron()?;
    bad.vertices[2].point[1] = f64::NAN;
    expect_brep_error(
        validate_brep(&bad),
        BrepError::NonFiniteVertex { vertex: 2 },
    );
    Ok(())
}

#[test]
fn edge_endpoint_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = tetrahedron()?;
    bad.edges[1].end = 99;
    expect_brep_error(
        validate_brep(&bad),
        BrepError::EdgeEndpointOutOfRange {
            edge: 1,
            endpoint: EdgeEndpoint::End,
            vertex: 99,
        },
    );

    let mut bad = tetrahedron()?;
    bad.edges[0].end = 0;
    bad.edges[0].curve = linear_curve([0.0; 3], [0.0; 3])?;
    expect_brep_error(validate_brep(&bad), BrepError::EdgeSelfLoop { edge: 0 });

    let mut bad = tetrahedron()?;
    bad.edges[2].curve = linear_curve([0.0, 1.0, 0.0], [9.0, 0.0, 0.0])?;
    expect_brep_error(
        validate_brep(&bad),
        BrepError::EdgeEndpointMismatch {
            edge: 2,
            endpoint: EdgeEndpoint::End,
        },
    );
    Ok(())
}

#[test]
fn face_loop_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = tetrahedron()?;
    bad.faces[0].outer.truncate(2);
    expect_brep_error(
        validate_brep(&bad),
        BrepError::DegenerateFaceLoop { face: 0, uses: 2 },
    );

    let mut bad = tetrahedron()?;
    bad.faces[0].outer[1].forward = false;
    expect_brep_error(
        validate_brep(&bad),
        BrepError::OpenFaceLoop {
            face: 0,
            position: 1,
        },
    );

    let mut bad = tetrahedron()?;
    bad.faces[0].outer.push(EdgeUse {
        edge: 99,
        forward: true,
    });
    expect_brep_error(
        validate_brep(&bad),
        BrepError::InvalidFaceEdge {
            face: 0,
            position: 3,
            edge: 99,
        },
    );

    let mut bad = tetrahedron()?;
    bad.faces[0] = Face {
        geometry: FaceGeometry::BSpline(bilinear_surface()?),
        same_sense: true,
        outer: vec![
            EdgeUse {
                edge: 0,
                forward: true,
            },
            EdgeUse {
                edge: 0,
                forward: false,
            },
            EdgeUse {
                edge: 0,
                forward: true,
            },
            EdgeUse {
                edge: 0,
                forward: false,
            },
        ],
        inner: Vec::new(),
    };
    expect_brep_error(
        validate_brep(&bad),
        BrepError::DuplicateFaceEdge { face: 0, edge: 0 },
    );

    let mut bad = tetrahedron()?;
    bad.edges.push(linear_edge(1, 2, &bad.vertices)?);
    bad.edges.push(linear_edge(1, 0, &bad.vertices)?);
    bad.faces[0] = Face {
        geometry: FaceGeometry::BSpline(bilinear_surface()?),
        same_sense: true,
        outer: vec![
            EdgeUse {
                edge: 0,
                forward: true,
            },
            EdgeUse {
                edge: 1,
                forward: true,
            },
            EdgeUse {
                edge: 6,
                forward: false,
            },
            EdgeUse {
                edge: 7,
                forward: true,
            },
        ],
        inner: Vec::new(),
    };
    expect_brep_error(
        validate_brep(&bad),
        BrepError::RepeatedFaceVertex { face: 0, vertex: 1 },
    );
    Ok(())
}

#[test]
fn shell_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = tetrahedron()?;
    bad.shells = vec![Shell { faces: Vec::new() }];
    expect_brep_error(validate_brep(&bad), BrepError::EmptyShell { shell: 0 });

    let mut bad = tetrahedron()?;
    bad.shells[0].faces.push(99);
    expect_brep_error(
        validate_brep(&bad),
        BrepError::ShellFaceOutOfRange { shell: 0, face: 99 },
    );

    let mut bad = tetrahedron()?;
    bad.shells[0].faces = vec![1, 0, 2, 3];
    expect_brep_error(validate_brep(&bad), BrepError::ShellFaceOrder { shell: 0 });

    let mut bad = tetrahedron()?;
    bad.shells = vec![
        Shell { faces: vec![0, 1] },
        Shell {
            faces: vec![1, 2, 3],
        },
    ];
    expect_brep_error(
        validate_brep(&bad),
        BrepError::FaceShellCount { face: 1, count: 2 },
    );

    let mut bad = two_tetrahedra()?;
    bad.shells = vec![Shell {
        faces: (0..8).collect(),
    }];
    expect_brep_error(
        validate_brep(&bad),
        BrepError::ShellDisconnected { shell: 0 },
    );

    Ok(())
}

#[test]
fn edge_incidence_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let mut bad = tetrahedron()?;
    bad.faces.pop();
    bad.shells[0].faces.pop();
    expect_brep_error(
        validate_brep(&bad),
        BrepError::EdgeUseCount { edge: 2, uses: 1 },
    );

    let mut bad = tetrahedron()?;
    bad.faces[1].outer = vec![
        EdgeUse {
            edge: 0,
            forward: true,
        },
        EdgeUse {
            edge: 4,
            forward: true,
        },
        EdgeUse {
            edge: 3,
            forward: false,
        },
    ];
    expect_brep_error(validate_brep(&bad), BrepError::EdgeOrientation { edge: 0 });

    let mut bad = tetrahedron()?;
    bad.shells = vec![Shell { faces: vec![0, 1] }, Shell { faces: vec![2, 3] }];
    expect_brep_error(validate_brep(&bad), BrepError::EdgeSpansShells { edge: 1 });

    Ok(())
}

fn preset_field(preset: Preset) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn cell() -> Cell {
    Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    }
}

fn split_gyroid() -> Result<(Field, tpms_trace::SplitLayout), Box<dyn Error>> {
    let field = preset_field(Preset::Gyroid)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let layout = build_layout(&spec, cell(), &LayoutOpts::default())?;
    let split = split_layout(&spec, &layout, &SplitOpts::default())?;
    Ok((field, split))
}

fn reversed_loop(uses: &[EdgeUse]) -> Vec<EdgeUse> {
    uses.iter()
        .rev()
        .map(|used| EdgeUse {
            edge: used.edge,
            forward: !used.forward,
        })
        .collect()
}

fn assert_boundary_ledger(assembly: &SkinAssembly, report: &tpms_brep::SkinReport) {
    let brep = &assembly.brep;
    for pair in report.boundary_edges.windows(2) {
        let [left, right] = pair else { continue };
        assert!(
            left.edge < right.edge,
            "boundary ledger must be sorted by edge index"
        );
    }
    for entry in &report.boundary_edges {
        let record = brep
            .edges
            .get(entry.edge)
            .expect("boundary ledger edge must exist");
        assert_eq!(entry.start, record.start);
        assert_eq!(entry.end, record.end);
        let face = brep
            .faces
            .get(entry.face)
            .expect("boundary ledger face must exist");
        let used = face
            .outer
            .iter()
            .chain(face.inner.iter().flatten())
            .filter(|use_record| use_record.edge == entry.edge)
            .count();
        assert_eq!(used, 1, "boundary edge must have exactly one face use");
    }
    let component_boundaries: usize = report
        .components
        .iter()
        .map(|component| component.boundary_edges)
        .sum();
    assert_eq!(component_boundaries, report.boundary_edges.len());
}

fn same_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn assert_shared_edge_identity(
    assembly: &SkinAssembly,
    report: &tpms_brep::SkinReport,
) -> Result<(), Box<dyn Error>> {
    let brep = &assembly.brep;
    let mut uses: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for (face_index, face) in brep.faces.iter().enumerate() {
        assert_eq!(face.outer.len(), 4, "quad face loops have four edge uses");
        assert!(face.inner.is_empty(), "skin faces have no inner loops");
        for used in &face.outer {
            uses.entry(used.edge)
                .or_default()
                .push((face_index, used.forward));
        }
    }
    assert_eq!(uses.len(), brep.edges.len());
    let mut boundary_uses = 0_usize;
    for (edge_index, edge) in brep.edges.iter().enumerate() {
        let Some(list) = uses.get(&edge_index) else {
            return Err(format!("edge {edge_index} has no face uses").into());
        };
        match list.as_slice() {
            [(_, _)] => boundary_uses += 1,
            [(_, first), (_, second)] => {
                assert_ne!(first, second, "shared edge {edge_index} orientations");
            }
            _ => return Err(format!("edge {edge_index} has {} uses", list.len()).into()),
        }
        assert_eq!(edge.curve.degree(), assembly.degree);
        assert_eq!(edge.curve.ctrl().len(), assembly.control_points);
        let first = edge.curve.ctrl().first().ok_or("empty edge controls")?;
        let last_control = edge.curve.ctrl().last().ok_or("empty edge controls")?;
        let start = brep
            .vertices
            .get(edge.start)
            .ok_or("missing edge start")?
            .point;
        let end = brep.vertices.get(edge.end).ok_or("missing edge end")?.point;
        assert!(
            same_bits(*first, start),
            "edge {edge_index} first control must match its start vertex bitwise"
        );
        assert!(
            same_bits(*last_control, end),
            "edge {edge_index} last control must match its end vertex bitwise"
        );
    }
    assert_eq!(boundary_uses, report.boundary_edges.len());
    for (face_index, face) in brep.faces.iter().enumerate() {
        let FaceGeometry::BSpline(surface) = &face.geometry else {
            return Err(format!("face {face_index} is not a B-spline face").into());
        };
        assert_eq!(surface.deg_u(), assembly.degree, "face {face_index} deg_u");
        assert_eq!(surface.deg_v(), assembly.degree, "face {face_index} deg_v");
        assert_eq!(
            surface.ctrl().rows(),
            assembly.control_points,
            "face {face_index} control rows"
        );
        assert_eq!(
            surface.ctrl().cols(),
            assembly.control_points,
            "face {face_index} control cols"
        );
    }
    Ok(())
}

#[test]
fn gyroid_skin_both_sides_and_determinism() -> Result<(), Box<dyn Error>> {
    let (field, split) = split_gyroid()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = FitOpts {
        tolerance: 1e-2,
        ..FitOpts::default()
    };
    let minus = assemble_skin(&spec, &split, SkinSide::Minus, &opts)?;
    let plus = assemble_skin(&spec, &split, SkinSide::Plus, &opts)?;
    let repeat = assemble_skin(&spec, &split, SkinSide::Minus, &opts)?;
    assert_eq!(minus, repeat, "skin assembly must be deterministic bitwise");

    assert_eq!(minus.side, SkinSide::Minus);
    assert_eq!(plus.side, SkinSide::Plus);
    assert_eq!(minus.cell, cell());
    assert_eq!(plus.cell, cell());
    assert_eq!(minus.degree, opts.degree);
    assert_eq!(plus.degree, opts.degree);
    assert_eq!(minus.control_points, 4);
    assert_eq!(plus.control_points, 4);
    assert!(minus.max_error > 0.0 && minus.max_error <= opts.tolerance);
    assert_eq!(minus.max_error.to_bits(), plus.max_error.to_bits());

    assert_eq!(minus.brep.vertices, plus.brep.vertices);
    assert_eq!(minus.brep.edges, plus.brep.edges);
    assert_eq!(minus.brep.faces.len(), 48);
    assert_eq!(plus.brep.faces.len(), 48);
    for (index, (left, right)) in minus.brep.faces.iter().zip(&plus.brep.faces).enumerate() {
        assert!(left.same_sense, "Minus face {index} keeps loop orientation");
        assert!(
            !right.same_sense,
            "Plus face {index} reverses loop orientation"
        );
        assert_eq!(left.geometry, right.geometry);
        assert_eq!(right.outer, reversed_loop(&left.outer));
    }

    let minus_report = validate_skin_assembly(&minus)?;
    let plus_report = validate_skin_assembly(&plus)?;
    for (assembly, report) in [(&minus, &minus_report), (&plus, &plus_report)] {
        assert_eq!(report.faces, 48);
        assert_eq!(report.vertex_classes, 40);
        assert_eq!(report.edge_classes, 96);
        assert_eq!(report.components.len(), 1);
        let component = report.components.first().ok_or("missing component")?;
        assert_eq!(component.faces, 48);
        assert_eq!(component.vertices, 40);
        assert_eq!(component.edges, 96);
        assert_eq!(component.euler_characteristic, -8);
        assert_eq!(component.genus, 5);
        assert_eq!(component.boundary_edges, 48);
        assert_eq!(report.euler_characteristic, -8);
        assert_eq!(report.genus, 5);
        assert_eq!(report.boundary_edges.len(), 48);
        assert_eq!(report.shells, assembly.brep.shells.len());
        assert_boundary_ledger(assembly, report);
        assert_shared_edge_identity(assembly, report)?;
    }
    assert_eq!(
        plus_report.boundary_edges.len(),
        minus_report.boundary_edges.len()
    );
    for (left, right) in minus_report
        .boundary_edges
        .iter()
        .zip(&plus_report.boundary_edges)
    {
        assert_eq!(left.edge, right.edge);
        assert_eq!(left.start, right.start);
        assert_eq!(left.end, right.end);
        assert_eq!(left.face, right.face);
        assert_eq!(left.forward, !right.forward);
    }
    assert!(matches!(
        validate_brep(&minus.brep),
        Err(BrepError::EdgeUseCount { uses: 1, .. })
    ));
    Ok(())
}

#[test]
fn gyroid_fit_and_validation_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let (field, split) = split_gyroid()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = FitOpts {
        tolerance: 1e-2,
        ..FitOpts::default()
    };
    assert_fit_failures(&spec, &split, &opts);
    let assembly = assemble_skin(&spec, &split, SkinSide::Minus, &opts)?;
    assert_skin_validation_failures(assembly);
    Ok(())
}

fn assert_fit_failures(spec: &SurfaceSpec<'_>, split: &tpms_trace::SplitLayout, opts: &FitOpts) {
    let bad = FitOpts { degree: 0, ..*opts };
    assert_eq!(
        assemble_skin(spec, split, SkinSide::Minus, &bad).err(),
        Some(BrepError::Fit(FitError::UnsupportedDegree { degree: 0 }))
    );
    let bad = FitOpts {
        tolerance: f64::INFINITY,
        ..*opts
    };
    assert_eq!(
        assemble_skin(spec, split, SkinSide::Minus, &bad).err(),
        Some(BrepError::Fit(FitError::InvalidTolerance {
            tolerance: f64::INFINITY,
        }))
    );
    let bad = FitOpts {
        min_control_points: 3,
        ..*opts
    };
    assert_eq!(
        assemble_skin(spec, split, SkinSide::Minus, &bad).err(),
        Some(BrepError::Fit(FitError::InvalidControlPointBounds {
            min: 3,
            max: 64,
        }))
    );
    let bad = FitOpts {
        max_control_points: 2,
        ..*opts
    };
    assert_eq!(
        assemble_skin(spec, split, SkinSide::Minus, &bad).err(),
        Some(BrepError::Fit(FitError::InvalidControlPointBounds {
            min: 4,
            max: 2,
        }))
    );
    let bad = FitOpts {
        min_control_points: 1000,
        max_control_points: 1000,
        ..*opts
    };
    assert_eq!(
        assemble_skin(spec, split, SkinSide::Minus, &bad).err(),
        Some(BrepError::Fit(FitError::TooFewPoints {
            needed: 1000,
            available: 65,
        }))
    );
    let tight = FitOpts {
        tolerance: 1e-12,
        max_control_points: 4,
        ..*opts
    };
    match assemble_skin(spec, split, SkinSide::Minus, &tight) {
        Err(BrepError::ToleranceNotMet {
            control_points,
            max_error,
            face,
            tolerance,
        }) => {
            assert_eq!(control_points, 4);
            assert_eq!(tolerance.to_bits(), 1e-12_f64.to_bits());
            assert!(max_error.is_finite() && max_error > tolerance);
            assert!(face < 48);
        }
        other => panic!("expected ToleranceNotMet, got {other:?}"),
    }
}

fn assert_skin_validation_failures(assembly: SkinAssembly) {
    let mut wrong_orientation = assembly.clone();
    wrong_orientation.brep.faces[0].same_sense = false;
    assert_eq!(
        validate_skin_assembly(&wrong_orientation),
        Err(BrepError::OrientationMismatch { face: 0 })
    );

    let mut open_loop = assembly.clone();
    open_loop.brep.faces[0].outer[0].forward = !open_loop.brep.faces[0].outer[0].forward;
    assert_eq!(
        validate_skin_assembly(&open_loop),
        Err(BrepError::OpenFaceLoop {
            face: 0,
            position: 1,
        })
    );

    let mut short_loop = assembly;
    short_loop.brep.faces[0].outer.truncate(2);
    assert_eq!(
        validate_skin_assembly(&short_loop),
        Err(BrepError::DegenerateFaceLoop { face: 0, uses: 2 })
    );
}

#[test]
fn schwarz_p_skin_topology_and_determinism() -> Result<(), Box<dyn Error>> {
    let field = preset_field(Preset::SchwarzP)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let layout = build_layout(&spec, cell(), &LayoutOpts::default())?;
    let split = split_layout(&spec, &layout, &SplitOpts::default())?;
    let opts = FitOpts {
        tolerance: 1e-2,
        ..FitOpts::default()
    };
    let assembly = assemble_skin(&spec, &split, SkinSide::Minus, &opts)?;
    let repeat = assemble_skin(&spec, &split, SkinSide::Minus, &opts)?;
    assert_eq!(assembly, repeat, "Schwarz P skin must be deterministic");
    assert_eq!(assembly.degree, opts.degree);
    assert!(assembly.control_points >= opts.min_control_points);
    assert!(assembly.control_points <= opts.max_control_points);
    assert!(assembly.max_error > 0.0 && assembly.max_error <= opts.tolerance);

    let report = validate_skin_assembly(&assembly)?;
    assert_eq!(assembly.brep.faces.len(), 48);
    assert_eq!(report.faces, 48);
    assert_eq!(report.vertex_classes, 44);
    assert_eq!(report.edge_classes, 96);
    assert_eq!(report.components.len(), 1);
    let component = report.components.first().ok_or("missing component")?;
    assert_eq!(component.faces, 48);
    assert_eq!(component.vertices, 44);
    assert_eq!(component.edges, 96);
    assert_eq!(component.euler_characteristic, -4);
    assert_eq!(component.genus, 3);
    assert_eq!(report.euler_characteristic, -4);
    assert_eq!(report.genus, 3);
    assert_eq!(report.boundary_edges.len(), 48);
    assert_eq!(component.boundary_edges, 48);
    assert_boundary_ledger(&assembly, &report);
    assert_shared_edge_identity(&assembly, &report)?;
    Ok(())
}

#[test]
fn schwarz_d_split_failure_stays_typed() -> Result<(), Box<dyn Error>> {
    let field = preset_field(Preset::SchwarzD)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let layout = build_layout(&spec, cell(), &LayoutOpts::default())?;
    if layout.faces.is_empty() {
        return Err("Schwarz D layout must have faces".into());
    }
    match split_layout(&spec, &layout, &SplitOpts::default()) {
        Err(SplitError::CentreProjection {
            face: 0,
            source: ProjectError::Runaway { .. },
        }) => {}
        other => panic!("expected Schwarz D split CentreProjection Runaway, got {other:?}"),
    }
    let raised_step = SplitOpts {
        projection: tpms_trace::ProjectOpts {
            max_step: 4.0,
            ..tpms_trace::ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    match split_layout(&spec, &layout, &raised_step) {
        Err(SplitError::SheetJump {
            face: 0,
            side: 0,
            ratio,
            limit,
        }) => {
            assert_eq!(limit.to_bits(), raised_step.max_jump_ratio.to_bits());
            assert!(ratio.is_finite() && ratio > limit);
        }
        other => panic!("expected Schwarz D split SheetJump, got {other:?}"),
    }
    Ok(())
}
