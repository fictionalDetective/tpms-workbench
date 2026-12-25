// SPDX-License-Identifier: Apache-2.0

//! P1-18: closed sheet-cell assembly tests for gyroid and Schwarz P.
//!
//! Pins cap face counts and ordering, box-edge segments and appended corner
//! vertices, merged topology counts and Euler characteristic, unchanged skin
//! geometry modulo index offsets, determinism, input failures, and propagated
//! fit/skin failures.

use std::collections::BTreeMap;
use std::error::Error;
use std::f64::consts::TAU;

use tpms_brep::{
    Brep, BrepError, EdgeUse, Face, FaceGeometry, Plane, SheetAssembly, SkinSide, assemble_sheet,
    assemble_skin, validate_brep, validate_skin_assembly,
};
use tpms_field::{Arena, Field, Preset};
use tpms_fit::{BSplineCurve, FitError, FitOpts};
use tpms_trace::{
    Cell, LayoutOpts, SplitLayout, SplitOpts, SurfaceSpec, build_layout, split_layout,
};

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

fn fit_opts() -> FitOpts {
    FitOpts {
        tolerance: 1e-2,
        ..FitOpts::default()
    }
}

fn same_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn offset_uses(uses: &[EdgeUse], edge_offset: usize) -> Vec<EdgeUse> {
    uses.iter()
        .map(|used| EdgeUse {
            edge: used.edge + edge_offset,
            forward: used.forward,
        })
        .collect()
}

fn assert_uses_offset(actual: &[EdgeUse], expected: &[EdgeUse], edge_offset: usize) {
    assert_eq!(actual, offset_uses(expected, edge_offset).as_slice());
}

fn assert_skins_embedded(
    sheet: &SheetAssembly,
    minus: &tpms_brep::SkinAssembly,
    plus: &tpms_brep::SkinAssembly,
) -> Result<(), Box<dyn Error>> {
    let brep = &sheet.brep;
    let minus_vertices = minus.brep.vertices.len();
    let minus_edges = minus.brep.edges.len();
    let minus_faces = minus.brep.faces.len();
    let plus_vertices = plus.brep.vertices.len();
    let plus_edges = plus.brep.edges.len();
    let plus_faces = plus.brep.faces.len();

    assert_eq!(
        brep.vertices.get(..minus_vertices),
        Some(minus.brep.vertices.as_slice())
    );
    assert_eq!(
        brep.vertices
            .get(minus_vertices..minus_vertices + plus_vertices),
        Some(plus.brep.vertices.as_slice())
    );
    assert_eq!(
        brep.edges.get(..minus_edges),
        Some(minus.brep.edges.as_slice())
    );
    for (index, edge) in plus.brep.edges.iter().enumerate() {
        let merged = brep
            .edges
            .get(minus_edges + index)
            .ok_or("missing merged Plus edge")?;
        assert_eq!(merged.start, edge.start + minus_vertices);
        assert_eq!(merged.end, edge.end + minus_vertices);
        assert_eq!(merged.curve, edge.curve);
    }
    for (index, face) in minus.brep.faces.iter().enumerate() {
        assert_eq!(
            brep.faces.get(index),
            Some(face),
            "Minus face {index} must be unchanged"
        );
    }
    for (index, face) in plus.brep.faces.iter().enumerate() {
        let merged = brep
            .faces
            .get(minus_faces + index)
            .ok_or("missing merged Plus face")?;
        assert_eq!(merged.geometry, face.geometry);
        assert_eq!(merged.same_sense, face.same_sense);
        assert_uses_offset(&merged.outer, &face.outer, minus_edges);
        assert_eq!(merged.inner.len(), face.inner.len());
        for (loop_index, inner) in face.inner.iter().enumerate() {
            let merged_inner = merged
                .inner
                .get(loop_index)
                .ok_or("missing merged Plus inner loop")?;
            assert_uses_offset(merged_inner, inner, minus_edges);
        }
    }
    let skin_faces = minus_faces + plus_faces;
    assert_eq!(brep.faces.len(), skin_faces + sheet.cap_faces);
    assert_eq!(
        brep.edges.len(),
        minus_edges + plus_edges + sheet.box_edge_segments
    );
    Ok(())
}

fn assert_closed_edge_uses(brep: &Brep) -> Result<(), Box<dyn Error>> {
    let mut uses: BTreeMap<usize, Vec<bool>> = BTreeMap::new();
    for face in &brep.faces {
        for used in face.outer.iter().chain(face.inner.iter().flatten()) {
            uses.entry(used.edge).or_default().push(used.forward);
        }
    }
    assert_eq!(uses.len(), brep.edges.len());
    for edge_index in 0..brep.edges.len() {
        let Some(list) = uses.get(&edge_index) else {
            return Err(format!("edge {edge_index} has no use").into());
        };
        match list.as_slice() {
            [first, second] => assert_ne!(*first, *second, "edge {edge_index} orientation"),
            _ => return Err(format!("edge {edge_index} has {} uses", list.len()).into()),
        }
    }
    Ok(())
}

fn cap_plane(face: &Face) -> Result<Plane, Box<dyn Error>> {
    match &face.geometry {
        FaceGeometry::Plane(plane) => Ok(*plane),
        FaceGeometry::BSpline(_) => Err("cap face is not planar".into()),
    }
}

fn outward(axis: usize, side: usize) -> [f64; 3] {
    let mut normal = [0.0_f64; 3];
    normal[axis] = if side == 1 { 1.0 } else { -1.0 };
    normal
}

fn face_plane_origin(axis: usize, side: usize) -> [f64; 3] {
    let cell = cell();
    let mut origin = cell.min;
    origin[axis] = if side == 1 {
        cell.max[axis]
    } else {
        cell.min[axis]
    };
    origin
}

fn assert_box_aligned(point: [f64; 3], free: usize) {
    let cell = cell();
    for axis in 0..3 {
        if axis == free {
            assert!(
                point[axis] >= cell.min[axis] && point[axis] <= cell.max[axis],
                "free coordinate on box edge"
            );
        } else {
            let on_min = (point[axis] - cell.min[axis]).abs() <= 1e-9;
            let on_max = (point[axis] - cell.max[axis]).abs() <= 1e-9;
            assert!(on_min || on_max, "coordinate must sit on a cell bound");
        }
    }
}

fn assert_appended_corners(brep: &Brep) -> Result<(), Box<dyn Error>> {
    let appended = brep
        .vertices
        .get(284..292)
        .ok_or("missing appended corner vertices")?;
    for (bits, vertex) in appended.iter().enumerate() {
        for (axis, value) in vertex.point.iter().enumerate() {
            let expected = if bits & (1 << axis) != 0 {
                cell().max[axis]
            } else {
                cell().min[axis]
            };
            assert_eq!(value.to_bits(), expected.to_bits());
        }
    }
    Ok(())
}

fn assert_gyroid_cap_faces(brep: &Brep) -> Result<(), Box<dyn Error>> {
    let cap_start = 192;
    let mut per_plane = [0_usize; 6];
    for (offset, face) in brep.faces.iter().skip(cap_start).enumerate() {
        let plane = cap_plane(face)?;
        assert!(
            face.same_sense,
            "cap face {offset} keeps outward same_sense"
        );
        assert_eq!(face.inner.len(), 0, "gyroid cap faces have no holes");
        assert!(
            face.outer.len() >= 2,
            "gyroid cap loops need at least two uses"
        );
        let plane_index = offset / 5;
        let axis = plane_index / 2;
        let side = plane_index % 2;
        assert_eq!(plane.normal, outward(axis, side));
        assert_eq!(plane.origin, face_plane_origin(axis, side));
        per_plane[plane_index] += 1;
    }
    assert_eq!(per_plane, [5, 5, 5, 5, 5, 5]);
    Ok(())
}

fn assert_straight_segments(brep: &Brep, first_segment: usize) -> Result<(), Box<dyn Error>> {
    for edge_index in first_segment..brep.edges.len() {
        let edge = brep.edges.get(edge_index).ok_or("missing segment edge")?;
        assert_eq!(edge.curve.degree(), 1);
        assert_eq!(edge.curve.knots(), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(edge.curve.ctrl().len(), 2);
        let start = brep
            .vertices
            .get(edge.start)
            .ok_or("missing segment start")?
            .point;
        let end = brep
            .vertices
            .get(edge.end)
            .ok_or("missing segment end")?
            .point;
        let ctrl = edge.curve.ctrl();
        let first = ctrl.first().ok_or("missing first segment control")?;
        let last = ctrl.last().ok_or("missing last segment control")?;
        assert!(same_bits(*first, start));
        assert!(same_bits(*last, end));
        let mut differing = Vec::new();
        for axis in 0..3 {
            if start[axis].to_bits() != end[axis].to_bits() {
                differing.push(axis);
            }
        }
        assert_eq!(differing.len(), 1, "segment must run along a box edge");
        let free = differing.first().copied().ok_or("missing free axis")?;
        assert!(start[free] < end[free], "segment stored low to high");
        assert_box_aligned(start, free);
        assert_box_aligned(end, free);
    }
    Ok(())
}

fn assert_gyroid_report(report: &tpms_brep::BrepReport, brep: &Brep) -> Result<(), Box<dyn Error>> {
    assert_eq!(report.vertices, 292);
    assert_eq!(report.edges, 516);
    assert_eq!(report.faces, 222);
    assert_eq!(report.shells.len(), 3);
    let main = report.shells.first().ok_or("missing main shell")?;
    assert_eq!((main.vertices, main.edges, main.faces), (276, 492, 210));
    assert_eq!(main.euler_characteristic, -6);
    assert_eq!(main.genus, 4);
    assert_eq!(
        brep.shells.first().ok_or("missing main shell")?.faces.len(),
        210
    );
    // All-max Minus pocket at the (TAU,TAU,TAU) corner.
    let minus_pocket = report.shells.get(1).ok_or("missing Minus pocket")?;
    assert_eq!(
        (
            minus_pocket.vertices,
            minus_pocket.edges,
            minus_pocket.faces
        ),
        (8, 12, 6)
    );
    assert_eq!(minus_pocket.euler_characteristic, 2);
    assert_eq!(minus_pocket.genus, 0);
    assert_eq!(
        brep.shells.get(1).map(|shell| shell.faces.as_slice()),
        Some([30, 31, 32, 199, 210, 219].as_slice())
    );
    // All-min Plus pocket at the (0,0,0) corner.
    let plus_pocket = report.shells.get(2).ok_or("missing Plus pocket")?;
    assert_eq!(
        (plus_pocket.vertices, plus_pocket.edges, plus_pocket.faces),
        (8, 12, 6)
    );
    assert_eq!(plus_pocket.euler_characteristic, 2);
    assert_eq!(plus_pocket.genus, 0);
    assert_eq!(
        brep.shells.get(2).map(|shell| shell.faces.as_slice()),
        Some([114, 115, 116, 196, 206, 216].as_slice())
    );
    assert_eq!(report.euler_characteristic, -2);
    assert_eq!(report.genus, 4);
    Ok(())
}

#[test]
fn gyroid_sheet_is_closed_with_straight_segments_and_corners() -> Result<(), Box<dyn Error>> {
    let field = preset_field(Preset::Gyroid)?;
    let minus_split = split_at(&field, -0.5)?;
    let plus_split = split_at(&field, 0.5)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = fit_opts();
    let sheet = assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &opts)?;
    let repeat = assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &opts)?;
    assert_eq!(
        sheet, repeat,
        "sheet assembly must be deterministic bitwise"
    );
    assert_eq!(sheet.cell, cell());
    assert_eq!(sheet.level.to_bits(), 0.0_f64.to_bits());
    assert_eq!(sheet.thickness.to_bits(), 0.5_f64.to_bits());
    assert_eq!(sheet.degree, opts.degree);
    assert!(sheet.minus_control_points >= opts.min_control_points);
    assert!(sheet.minus_control_points <= opts.max_control_points);
    assert!(sheet.plus_control_points >= opts.min_control_points);
    assert!(sheet.plus_control_points <= opts.max_control_points);
    assert!(sheet.minus_max_error > 0.0 && sheet.minus_max_error <= opts.tolerance);
    assert!(sheet.plus_max_error > 0.0 && sheet.plus_max_error <= opts.tolerance);
    assert_eq!(sheet.cap_faces, 30);
    assert_eq!(sheet.box_edge_segments, 36);

    let brep = &sheet.brep;
    assert_eq!(brep.vertices.len(), 292);
    assert_eq!(brep.edges.len(), 516);
    assert_eq!(brep.faces.len(), 222);
    // Empirical shell decomposition: one genus-4 main shell and two small
    // closed corner pockets (all-min Plus pocket and all-max Minus pocket).
    assert_eq!(brep.shells.len(), 3);

    let minus_spec = SurfaceSpec {
        field: &field,
        level: -0.5,
        tol: 1e-10,
    };
    let plus_spec = SurfaceSpec {
        field: &field,
        level: 0.5,
        tol: 1e-10,
    };
    let minus = assemble_skin(&minus_spec, &minus_split, SkinSide::Minus, &opts)?;
    let plus = assemble_skin(&plus_spec, &plus_split, SkinSide::Plus, &opts)?;
    assert_eq!(sheet.minus_control_points, minus.control_points);
    assert_eq!(sheet.plus_control_points, plus.control_points);
    assert_eq!(sheet.minus_max_error.to_bits(), minus.max_error.to_bits());
    assert_eq!(sheet.plus_max_error.to_bits(), plus.max_error.to_bits());
    assert_eq!(minus.brep.vertices.len(), 142);
    assert_eq!(minus.brep.edges.len(), 240);
    assert_eq!(minus.brep.faces.len(), 96);
    assert_eq!(plus.brep.vertices.len(), 142);
    assert_eq!(plus.brep.edges.len(), 240);
    assert_eq!(plus.brep.faces.len(), 96);
    let minus_report = validate_skin_assembly(&minus)?;
    let plus_report = validate_skin_assembly(&plus)?;
    assert_eq!(minus_report.boundary_edges.len(), 96);
    assert_eq!(plus_report.boundary_edges.len(), 96);
    assert_skins_embedded(&sheet, &minus, &plus)?;

    // The eight box corners are the last eight vertices in ascending bit order.
    assert_appended_corners(brep)?;
    assert_gyroid_cap_faces(brep)?;
    assert_straight_segments(brep, 480)?;
    let report = validate_brep(brep)?;
    assert_gyroid_report(&report, brep)?;
    assert_closed_edge_uses(brep)?;
    Ok(())
}

#[test]
fn schwarz_p_sheet_has_six_annular_caps_and_no_corners() -> Result<(), Box<dyn Error>> {
    let field = preset_field(Preset::SchwarzP)?;
    let minus_split = split_at(&field, -0.5)?;
    let plus_split = split_at(&field, 0.5)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = fit_opts();
    let sheet = assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &opts)?;
    let repeat = assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &opts)?;
    assert_eq!(sheet, repeat, "Schwarz P sheet must be deterministic");
    assert_eq!(sheet.cell, cell());
    assert_eq!(sheet.level.to_bits(), 0.0_f64.to_bits());
    assert_eq!(sheet.thickness.to_bits(), 0.5_f64.to_bits());
    assert_eq!(sheet.degree, opts.degree);
    assert!(sheet.minus_max_error > 0.0 && sheet.minus_max_error <= opts.tolerance);
    assert!(sheet.plus_max_error > 0.0 && sheet.plus_max_error <= opts.tolerance);
    assert_eq!(sheet.cap_faces, 6);
    assert_eq!(sheet.box_edge_segments, 0);

    let brep = &sheet.brep;
    assert_eq!(brep.vertices.len(), 136);
    assert_eq!(brep.edges.len(), 240);
    assert_eq!(brep.faces.len(), 102);
    assert_eq!(brep.shells.len(), 1);

    let minus_spec = SurfaceSpec {
        field: &field,
        level: -0.5,
        tol: 1e-10,
    };
    let plus_spec = SurfaceSpec {
        field: &field,
        level: 0.5,
        tol: 1e-10,
    };
    let minus = assemble_skin(&minus_spec, &minus_split, SkinSide::Minus, &opts)?;
    let plus = assemble_skin(&plus_spec, &plus_split, SkinSide::Plus, &opts)?;
    assert_eq!(sheet.minus_control_points, minus.control_points);
    assert_eq!(sheet.plus_control_points, plus.control_points);
    assert_eq!(minus.brep.vertices.len(), 68);
    assert_eq!(minus.brep.edges.len(), 120);
    assert_eq!(minus.brep.faces.len(), 48);
    assert_eq!(plus.brep.vertices.len(), 68);
    assert_eq!(plus.brep.edges.len(), 120);
    assert_eq!(plus.brep.faces.len(), 48);
    let minus_report = validate_skin_assembly(&minus)?;
    let plus_report = validate_skin_assembly(&plus)?;
    assert_eq!(minus_report.boundary_edges.len(), 48);
    assert_eq!(plus_report.boundary_edges.len(), 48);
    assert_skins_embedded(&sheet, &minus, &plus)?;
    assert!(
        sheet.brep.vertices.iter().all(|vertex| !vertex
            .point
            .iter()
            .all(|value| value.to_bits() == 0.0_f64.to_bits() || value.to_bits() == TAU.to_bits())),
        "no box corners are created for Schwarz P"
    );

    for (offset, face) in brep.faces.iter().skip(96).enumerate() {
        let plane = cap_plane(face)?;
        let plane_index = offset;
        let axis = plane_index / 2;
        let side = plane_index % 2;
        assert!(face.same_sense);
        assert_eq!(plane.normal, outward(axis, side));
        assert_eq!(plane.origin, face_plane_origin(axis, side));
        assert_eq!(face.outer.len(), 8, "outer section loop has eight arcs");
        assert_eq!(face.inner.len(), 1, "one hole loop per cap face");
        let hole = face.inner.first().ok_or("missing hole loop")?;
        assert_eq!(hole.len(), 8, "hole section loop has eight arcs");
    }

    let report = validate_brep(brep)?;
    assert_eq!(report.vertices, 136);
    assert_eq!(report.edges, 240);
    assert_eq!(report.faces, 102);
    assert_eq!(report.shells.len(), 1);
    let shell = report.shells.first().ok_or("missing shell")?;
    assert_eq!(shell.vertices, 136);
    assert_eq!(shell.edges, 240);
    assert_eq!(shell.faces, 102);
    assert_eq!(shell.euler_characteristic, -2);
    assert_eq!(shell.genus, 2);
    assert_eq!(report.euler_characteristic, -2);
    assert_eq!(report.genus, 2);
    assert_closed_edge_uses(brep)?;
    Ok(())
}

#[test]
fn sheet_input_and_fit_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let field = preset_field(Preset::SchwarzP)?;
    let minus_split = split_at(&field, -0.5)?;
    let plus_split = split_at(&field, 0.5)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = fit_opts();
    for thickness in [0.0, -0.25, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            assemble_sheet(&spec, thickness, &minus_split, &plus_split, &opts).err(),
            Some(BrepError::InvalidThickness),
            "thickness {thickness} must fail typed"
        );
    }
    let overflow_spec = SurfaceSpec {
        field: &field,
        level: f64::MAX,
        tol: 1e-10,
    };
    assert_eq!(
        assemble_sheet(&overflow_spec, f64::MAX, &minus_split, &plus_split, &opts).err(),
        Some(BrepError::InvalidThickness),
        "c + t overflow makes the upper skin level non-finite"
    );
    for level in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec {
            field: &field,
            level,
            tol: 1e-10,
        };
        assert_eq!(
            assemble_sheet(&bad, 0.5, &minus_split, &plus_split, &opts).err(),
            Some(BrepError::InvalidLevel),
            "level {level} must fail typed"
        );
    }

    let mut other_cell = plus_split.clone();
    other_cell.layout.cell.max[2] = TAU + 1.0;
    assert_eq!(
        assemble_sheet(&spec, 0.5, &minus_split, &other_cell, &opts).err(),
        Some(BrepError::CellMismatch)
    );

    let bad_opts = FitOpts { degree: 0, ..opts };
    assert_eq!(
        assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &bad_opts).err(),
        Some(BrepError::Fit(FitError::UnsupportedDegree { degree: 0 }))
    );

    // Explicit constructor check for the segment curve contract.
    let curve = BSplineCurve::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![[0.0; 3], [1.0, 0.0, 0.0]])?;
    assert_eq!(curve.knots(), [0.0, 0.0, 1.0, 1.0]);
    Ok(())
}
