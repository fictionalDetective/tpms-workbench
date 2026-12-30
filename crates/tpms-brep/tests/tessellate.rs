// SPDX-License-Identifier: Apache-2.0

//! D-039 tessellation tests: a hand-built planar cube and real gyroid/Schwarz P
//! sheet cells. Pins watertightness, outward volume, vertex sharing, tolerance
//! behaviour, determinism and typed failures.

use std::error::Error;
use std::f64::consts::TAU;

use tpms_brep::{
    Brep, Edge, EdgeUse, Face, FaceGeometry, Plane, Shell, TessError, TessOptions, Vertex,
    assemble_sheet, tessellate_brep, validate_brep,
};
use tpms_field::{Arena, Field, Preset};
use tpms_fit::{BSplineCurve, FitOpts};
use tpms_trace::{
    Cell, LayoutOpts, SplitLayout, SplitOpts, SurfaceSpec, build_layout, split_layout,
};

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

fn split_at(field: &Field, level: f64) -> Result<SplitLayout, Box<dyn Error>> {
    let spec = SurfaceSpec {
        field,
        level,
        tol: 1e-10,
    };
    let layout = build_layout(&spec, cell(), &LayoutOpts::default())?;
    Ok(split_layout(&spec, &layout, &SplitOpts::default())?)
}

fn build_sheet(preset: Preset, thickness: f64) -> Result<Brep, String> {
    let field = preset_field(preset).map_err(|error| error.to_string())?;
    let minus = split_at(&field, -thickness).map_err(|error| error.to_string())?;
    let plus = split_at(&field, thickness).map_err(|error| error.to_string())?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = FitOpts {
        tolerance: 1e-2,
        ..FitOpts::default()
    };
    assemble_sheet(&spec, thickness, &minus, &plus, &opts)
        .map(|assembly| assembly.brep)
        .map_err(|error| error.to_string())
}

/// Shared fitted real-sheet fixtures: fitting dominates the test time and the
/// B-rep is immutable, so each preset is built once per test binary.
fn sheet_brep(preset: Preset, thickness: f64) -> Result<Brep, Box<dyn Error>> {
    use std::sync::OnceLock;
    static SCHWARZ_P: OnceLock<Result<Brep, String>> = OnceLock::new();
    static GYROID: OnceLock<Result<Brep, String>> = OnceLock::new();
    let cache = match preset {
        Preset::SchwarzP => &SCHWARZ_P,
        Preset::Gyroid => &GYROID,
        other => {
            return build_sheet(other, thickness)
                .map_err(std::io::Error::other)
                .map_err(Into::into);
        }
    };
    cache
        .get_or_init(|| build_sheet(preset, thickness))
        .clone()
        .map_err(std::io::Error::other)
        .map_err(Into::into)
}

fn assert_half_edges_paired(vertices: usize, triangles: &[[u32; 3]]) {
    use std::collections::BTreeMap;
    let mut edges: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for triangle in triangles {
        let [a, b, c] = *triangle;
        for (from, to) in [(a, b), (b, c), (c, a)] {
            assert!(from != to, "repeated vertex");
            assert!((from as usize) < vertices && (to as usize) < vertices);
            let key = if from < to { (from, to) } else { (to, from) };
            let balance = edges.entry(key).or_insert(0);
            if from < to {
                *balance += 1;
            } else {
                *balance -= 1;
            }
        }
    }
    assert!(!edges.is_empty());
    for (edge, balance) in edges {
        assert_eq!(balance, 0, "edge {edge:?} is not paired exactly once");
    }
}

#[test]
fn cube_tessellates_into_a_closed_outward_mesh() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    validate_brep(&brep)?;
    let tess = tessellate_brep(&brep, &TessOptions::default())?;
    assert_eq!(tess.shells.len(), 1);
    assert_eq!(tess.segments_per_edge, 2);
    assert!(tess.max_sampled_deviation_mm <= 0.01);
    let mesh = tess.shells.first().ok_or("missing cube mesh")?;
    assert_eq!(mesh.shell, 0);
    // 6 square faces, each split at its 4 corners and the 4 edge midpoints:
    // an 8-gon per face, so 6 triangles per face and 20 welded vertices.
    assert_eq!(mesh.triangles.len(), 6 * 6);
    assert_half_edges_paired(mesh.vertices.len(), &mesh.triangles);
    let volume = tess.signed_volume_mm3();
    assert!((volume - 1.0).abs() < 1e-12, "unit cube volume {volume}");
    // Welded: every one of the 12 edge midpoints is shared by two faces.
    assert_eq!(mesh.vertices.len(), 8 + 12);
    Ok(())
}

#[test]
fn cube_tessellation_is_deterministic() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    let first = tessellate_brep(&brep, &TessOptions::default())?;
    let second = tessellate_brep(&brep, &TessOptions::default())?;
    assert_eq!(first, second);
    Ok(())
}

#[test]
fn invalid_tolerances_fail_typed() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    for tolerance in [0.0, -0.01, f64::NAN, f64::INFINITY] {
        let error = tessellate_brep(
            &brep,
            &TessOptions {
                chordal_tolerance_mm: tolerance,
            },
        )
        .expect_err("invalid tolerance must fail");
        assert!(
            matches!(error, TessError::InvalidTolerance { .. }),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn tolerance_too_small_fails_typed() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    // A straight edge can meet any tolerance, so use a real curved sheet and a
    // tolerance far below what 256 segments per edge can represent.
    drop(brep);
    let brep = sheet_brep(Preset::SchwarzP, 0.5)?;
    let error = tessellate_brep(
        &brep,
        &TessOptions {
            chordal_tolerance_mm: 1e-12,
        },
    )
    .expect_err("impossible tolerance must fail");
    assert!(
        matches!(error, TessError::ToleranceNotMet { segments: 256, .. }),
        "{error}"
    );
    Ok(())
}

#[test]
fn invalid_brep_is_rejected_before_tessellation() -> Result<(), Box<dyn Error>> {
    let mut brep = cube()?;
    brep.faces.pop();
    let error = tessellate_brep(&brep, &TessOptions::default())
        .expect_err("an open shell must fail validation");
    assert!(matches!(error, TessError::Validation(_)), "{error}");
    Ok(())
}

#[test]
fn schwarz_p_sheet_tessellates_watertight_and_outward() -> Result<(), Box<dyn Error>> {
    let brep = sheet_brep(Preset::SchwarzP, 0.5)?;
    let tess = tessellate_brep(&brep, &TessOptions::default())?;
    assert_eq!(tess.shell_count(), 1);
    assert!(tess.segments_per_edge >= 2 && tess.segments_per_edge <= 256);
    assert!(tess.segments_per_edge.is_power_of_two());
    assert!(tess.max_sampled_deviation_mm <= 0.01);
    let mesh = tess.shells.first().ok_or("missing Schwarz P mesh")?;
    assert_half_edges_paired(mesh.vertices.len(), &mesh.triangles);
    assert!(
        mesh.triangles.len() > 1000,
        "{} triangles",
        mesh.triangles.len()
    );
    // The cell is [0, 2*pi]^3, so the sheet volume fraction is the density.
    let phase_volume = tess.signed_volume_mm3();
    let cell_volume = TAU * TAU * TAU;
    let density = phase_volume / cell_volume;
    // P1-23/CLI measured 70.86 / 80.26 of the phase cell; signed volume must be
    // in the same range, confirming outward orientation and closure.
    assert!(
        (density - 0.294).abs() < 0.02,
        "Schwarz P relative density {density}"
    );
    // Every vertex is finite.
    assert!(
        mesh.vertices
            .iter()
            .all(|point| point.iter().all(|coordinate| coordinate.is_finite()))
    );
    Ok(())
}

#[test]
fn gyroid_sheet_tessellates_every_shell_watertight() -> Result<(), Box<dyn Error>> {
    let brep = sheet_brep(Preset::Gyroid, 0.5)?;
    let tess = tessellate_brep(&brep, &TessOptions::default())?;
    let expected_shells = brep.shells.len();
    assert_eq!(tess.shell_count(), expected_shells);
    for (index, mesh) in tess.shells.iter().enumerate() {
        assert_eq!(mesh.shell, index);
        assert_ne!(mesh.triangles.len(), 0);
        assert_half_edges_paired(mesh.vertices.len(), &mesh.triangles);
    }
    let phase_volume = tess.signed_volume_mm3();
    let density = phase_volume / (TAU * TAU * TAU);
    // P1-23/CLI gyroid volume 80.28 on the phase cell -> 0.3236.
    assert!(
        (density - 0.324).abs() < 0.02,
        "gyroid relative density {density}"
    );
    assert_eq!(tess, tessellate_brep(&brep, &TessOptions::default())?);
    Ok(())
}

#[test]
fn a_tighter_tolerance_does_not_increase_the_sampled_deviation() -> Result<(), Box<dyn Error>> {
    let brep = sheet_brep(Preset::SchwarzP, 0.5)?;
    let loose = tessellate_brep(
        &brep,
        &TessOptions {
            chordal_tolerance_mm: 0.08,
        },
    )?;
    let tight = tessellate_brep(
        &brep,
        &TessOptions {
            chordal_tolerance_mm: 0.01,
        },
    )?;
    assert!(loose.segments_per_edge <= tight.segments_per_edge);
    assert!(tight.max_sampled_deviation_mm <= 0.01);
    assert!(loose.max_sampled_deviation_mm <= 0.08);
    assert!(loose.triangle_count() <= tight.triangle_count());
    assert!(tight.signed_volume_mm3().is_finite());
    Ok(())
}
