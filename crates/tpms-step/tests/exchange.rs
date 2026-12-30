// SPDX-License-Identifier: Apache-2.0

//! D-039 exchange writer tests: binary STL from a hand-built cube B-rep and the
//! deterministic versioned CSV golden file with its typed failures.

use std::error::Error;

use tpms_brep::{
    Brep, Edge, EdgeUse, Face, FaceGeometry, Plane, Shell, TessError, Vertex, validate_brep,
};
use tpms_fit::BSplineCurve;
use tpms_step::{
    CSV_VERSION, CsvError, CsvOptions, CsvRecord, CsvSection, CsvValue, DEFAULT_STL_TOLERANCE_MM,
    STL_HEADER, StlError, StlOptions, format_csv_number, write_csv, write_stl,
};

const GOLDEN_CSV: &str = include_str!("golden/exports_v1.csv");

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

fn plane_face(origin: [f64; 3], normal: [f64; 3], uses: &[(usize, bool)]) -> Face {
    Face {
        geometry: FaceGeometry::Plane(Plane { origin, normal }),
        same_sense: true,
        outer: uses
            .iter()
            .map(|&(edge, forward)| EdgeUse { edge, forward })
            .collect(),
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

fn f32_at(bytes: &[u8], offset: usize) -> Result<f32, Box<dyn Error>> {
    let slice: [u8; 4] = bytes
        .get(offset..offset + 4)
        .ok_or("missing f32")?
        .try_into()?;
    Ok(f32::from_le_bytes(slice))
}

fn f64_from_f32(value: f32) -> f64 {
    f64::from(value)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn cube_stl_is_binary_watertight_and_outward() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    validate_brep(&brep)?;
    let output = write_stl(&brep, &StlOptions::default())?;
    assert_eq!(DEFAULT_STL_TOLERANCE_MM, 0.01);
    assert_eq!(output.chordal_tolerance_mm, 0.01);
    assert_eq!(output.shell_count, 1);
    assert_eq!(output.segments_per_edge, 2);
    assert!(output.max_sampled_deviation_mm <= 0.01);
    assert_eq!(output.triangle_count, 36);
    assert_eq!(output.bytes.len(), 84 + 50 * output.triangle_count);

    // Header: exactly 80 bytes, deterministic, does not start with "solid".
    let header = output.bytes.get(..80).ok_or("missing header")?;
    assert_eq!(&header[..STL_HEADER.len()], STL_HEADER.as_bytes());
    assert!(header[STL_HEADER.len()..].iter().all(|&byte| byte == b' '));
    assert_ne!(&header[..5], b"solid");

    let count_bytes: [u8; 4] = output
        .bytes
        .get(80..84)
        .ok_or("missing count")?
        .try_into()?;
    assert_eq!(u32::from_le_bytes(count_bytes), 36);

    let mut signed_volume = 0.0_f64;
    for triangle in 0..output.triangle_count {
        let base = 84 + 50 * triangle;
        let normal = [
            f64_from_f32(f32_at(&output.bytes, base)?),
            f64_from_f32(f32_at(&output.bytes, base + 4)?),
            f64_from_f32(f32_at(&output.bytes, base + 8)?),
        ];
        let length = dot(normal, normal).sqrt();
        assert!((length - 1.0).abs() < 1e-6, "normal length {length}");
        let mut corners = [[0.0_f64; 3]; 3];
        for (slot, corner) in corners.iter_mut().enumerate() {
            let offset = base + 12 + 12 * slot;
            *corner = [
                f64_from_f32(f32_at(&output.bytes, offset)?),
                f64_from_f32(f32_at(&output.bytes, offset + 4)?),
                f64_from_f32(f32_at(&output.bytes, offset + 8)?),
            ];
        }
        let attribute = output
            .bytes
            .get(base + 48..base + 50)
            .ok_or("missing attribute")?;
        assert_eq!(attribute, [0, 0]);
        let geometric = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
        let geometric_length = dot(geometric, geometric).sqrt();
        assert!(geometric_length > 0.0);
        let along = dot(
            normal,
            [
                geometric[0] / geometric_length,
                geometric[1] / geometric_length,
                geometric[2] / geometric_length,
            ],
        );
        assert!(along > 0.999, "normal does not follow winding: {along}");
        signed_volume += dot(corners[0], cross(corners[1], corners[2])) / 6.0;
    }
    assert!(
        (signed_volume - 1.0).abs() < 1e-5,
        "unit cube STL volume {signed_volume}"
    );
    assert!((output.signed_volume_mm3 - 1.0).abs() < 1e-12);
    Ok(())
}

#[test]
fn cube_stl_bytes_are_deterministic() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    let first = write_stl(&brep, &StlOptions::default())?;
    let second = write_stl(&brep, &StlOptions::default())?;
    assert_eq!(first.bytes, second.bytes);
    assert_eq!(first, second);
    Ok(())
}

#[test]
fn stl_rejects_invalid_tolerance_and_brep() -> Result<(), Box<dyn Error>> {
    let brep = cube()?;
    let error = write_stl(
        &brep,
        &StlOptions {
            chordal_tolerance_mm: 0.0,
        },
    )
    .expect_err("zero tolerance must fail");
    assert!(
        matches!(
            error,
            StlError::Tessellation(TessError::InvalidTolerance { .. })
        ),
        "{error}"
    );
    let mut open = cube()?;
    open.faces.pop();
    let error = write_stl(&open, &StlOptions::default()).expect_err("open shell must fail");
    assert!(
        matches!(error, StlError::Tessellation(TessError::Validation(_))),
        "{error}"
    );
    Ok(())
}

fn sample_records() -> Vec<CsvRecord> {
    vec![
        CsvRecord::boolean(
            CsvSection::Validation,
            "cell[0,0,0]",
            "fit_within_limit",
            true,
            "fits within 1e-3 * L",
        ),
        CsvRecord::number(
            CsvSection::Metrics,
            "cell[0,0,0]",
            "fit_max_error_mm",
            0.009_773_441,
            "mm",
            "",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            "specimen",
            "family",
            "Gyroid",
            "",
            "",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            "export",
            "note",
            "say \"hi\", then leave",
            "",
            "quoted",
        ),
        CsvRecord::number(
            CsvSection::Metrics,
            "cell[0,0,0]",
            "density_target",
            0.35,
            "",
            "",
        ),
        CsvRecord::boolean(
            CsvSection::Validation,
            "project",
            "compound_valid",
            true,
            "",
        ),
        CsvRecord::number(
            CsvSection::Metrics,
            "cell[0,0,0]",
            "thickness_min_mm",
            0.974_648_819,
            "mm",
            "",
        ),
        CsvRecord::number(CsvSection::Metrics, "cell[0,0,0]", "tiny", -1e-12, "", ""),
        CsvRecord::text(CsvSection::Parameters, "project", "mode", "Uniform", "", ""),
        CsvRecord::boolean(
            CsvSection::Validation,
            "cell[0,0,0]",
            "density_within_tolerance",
            false,
            "",
        ),
    ]
}

#[test]
fn csv_matches_the_version_1_golden_file() -> Result<(), Box<dyn Error>> {
    assert_eq!(CSV_VERSION, 1);
    let text = write_csv(&sample_records(), &CsvOptions::default())?;
    assert_eq!(text, GOLDEN_CSV);
    // The golden file itself is canonical: feeding its rows back in order
    // produces identical text.
    let again = write_csv(&sample_records(), &CsvOptions::default())?;
    assert_eq!(again, text);
    assert!(text.ends_with('\n'));
    assert!(!text.contains('\r'));
    Ok(())
}

#[test]
fn csv_section_filter_uses_canonical_order() -> Result<(), Box<dyn Error>> {
    let records = sample_records();
    let options = CsvOptions::with_sections([CsvSection::Validation, CsvSection::Parameters]);
    let text = write_csv(&records, &options)?;
    let mut sections: Vec<&str> = text
        .lines()
        .skip(1)
        .filter_map(|line| line.split(',').nth(1))
        .collect();
    sections.dedup();
    assert_eq!(sections, ["Parameters", "Validation"]);
    let empty = write_csv(&records, &CsvOptions::with_sections([]))?;
    assert_eq!(empty, format!("{}\n", tpms_step::CSV_HEADER));
    Ok(())
}

#[test]
fn csv_number_format_normalises_negative_zero() -> Result<(), Box<dyn Error>> {
    assert_eq!(format_csv_number(0.0, 0, "m")?, "0.000000000");
    assert_eq!(format_csv_number(-0.0, 0, "m")?, "0.000000000");
    assert_eq!(format_csv_number(-1e-12, 0, "m")?, "0.000000000");
    assert_eq!(format_csv_number(-0.000_000_001, 0, "m")?, "-0.000000001");
    assert_eq!(format_csv_number(1.0, 0, "m")?, "1.000000000");
    Ok(())
}

#[test]
fn csv_quotes_commas_quotes_and_newlines() -> Result<(), Box<dyn Error>> {
    let records = vec![CsvRecord {
        section: CsvSection::Parameters,
        scope: "scope, one".to_owned(),
        metric: "metric \"two\"".to_owned(),
        value: CsvValue::Text("line1\nline2".to_owned()),
        unit: "unit\r\nx".to_owned(),
        note: String::new(),
    }];
    let text = write_csv(&records, &CsvOptions::default())?;
    assert!(text.contains(
        "1,Parameters,\"scope, one\",\"metric \"\"two\"\"\",\"line1\nline2\",\"unit\r\nx\",\n"
    ));
    Ok(())
}

#[test]
fn csv_rejects_non_finite_numbers_and_empty_fields() {
    let nan_record = vec![CsvRecord::number(
        CsvSection::Metrics,
        "cell",
        "density",
        f64::NAN,
        "",
        "",
    )];
    let error = write_csv(&nan_record, &CsvOptions::default()).expect_err("NaN must fail");
    assert!(
        matches!(
            &error,
            CsvError::NonFiniteNumber { record: 0, metric } if metric == "density"
        ),
        "{error}"
    );
    let infinite = vec![CsvRecord::number(
        CsvSection::Metrics,
        "cell",
        "density",
        f64::INFINITY,
        "",
        "",
    )];
    let error = write_csv(&infinite, &CsvOptions::default()).expect_err("inf must fail");
    assert!(matches!(error, CsvError::NonFiniteNumber { record: 0, .. }));

    let empty_metric = vec![CsvRecord::number(
        CsvSection::Metrics,
        "cell",
        "",
        1.0,
        "",
        "",
    )];
    let error =
        write_csv(&empty_metric, &CsvOptions::default()).expect_err("empty metric must fail");
    assert!(matches!(
        error,
        CsvError::EmptyField {
            record: 0,
            field: "metric"
        }
    ));

    let empty_scope = vec![CsvRecord::number(
        CsvSection::Metrics,
        "",
        "density",
        1.0,
        "",
        "",
    )];
    let error = write_csv(&empty_scope, &CsvOptions::default()).expect_err("empty scope must fail");
    assert!(matches!(
        error,
        CsvError::EmptyField {
            record: 0,
            field: "scope"
        }
    ));

    let empty_text = vec![CsvRecord::text(
        CsvSection::Parameters,
        "project",
        "mode",
        "",
        "",
        "",
    )];
    let error = write_csv(&empty_text, &CsvOptions::default()).expect_err("empty text must fail");
    assert!(matches!(
        error,
        CsvError::EmptyField {
            record: 0,
            field: "value"
        }
    ));

    // A record in an unselected section is skipped before validation.
    let skipped = vec![CsvRecord::number(
        CsvSection::Metrics,
        "cell",
        "density",
        f64::NAN,
        "",
        "",
    )];
    let text = write_csv(
        &skipped,
        &CsvOptions::with_sections([CsvSection::Validation]),
    )
    .expect("unselected sections are not emitted");
    assert_eq!(text, format!("{}\n", tpms_step::CSV_HEADER));
}
