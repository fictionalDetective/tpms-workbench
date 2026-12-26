// SPDX-License-Identifier: Apache-2.0

//! P1-19 writer-core tests: header, schemas, escaping, atomic errors and a
//! synthetic box graph that round-trips through the self-check parser.

use std::error::Error;

use tpms_step::{
    EntityId, MAX_LIST_DEPTH, SelfCheckReport, StepError, StepOptions, StepSchema, StepValue,
    StepWriter, self_check,
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const BOX_NORMALS: [[f64; 3]; 6] = [
    [0.0, 0.0, -1.0],
    [0.0, 0.0, 1.0],
    [0.0, -1.0, 0.0],
    [0.0, 1.0, 0.0],
    [-1.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
];

const BOX_ORIGIN_CORNERS: [usize; 6] = [0, 4, 0, 2, 0, 1];

const BOX_EDGE_PAIRS: [(usize, usize); 12] = [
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

const BOX_FACE_LOOPS: [[(usize, bool); 4]; 6] = [
    [(2, true), (1, true), (3, false), (0, false)],
    [(4, true), (7, true), (5, false), (6, false)],
    [(0, true), (9, true), (4, false), (8, false)],
    [(10, true), (5, true), (11, false), (1, false)],
    [(8, true), (6, true), (10, false), (2, false)],
    [(3, true), (11, true), (7, false), (9, false)],
];

fn text(value: &str) -> StepValue {
    StepValue::Text(value.to_owned())
}

fn reals(values: &[f64]) -> StepValue {
    StepValue::List(values.iter().copied().map(StepValue::Real).collect())
}

fn refs(ids: &[EntityId]) -> StepValue {
    StepValue::List(ids.iter().copied().map(StepValue::Reference).collect())
}

fn flag(value: bool) -> StepValue {
    StepValue::Enumeration(String::from(if value { "T" } else { "F" }))
}

fn nested_list(levels: usize) -> StepValue {
    let mut value = StepValue::Integer(1);
    for _ in 0..levels {
        value = StepValue::List(vec![value]);
    }
    value
}

/// Emits the box points, face directions, axis placements and planes.
fn emit_box_surfaces(writer: &mut StepWriter) -> TestResult<(Vec<EntityId>, Vec<EntityId>)> {
    let corners: [[f64; 3]; 8] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
    ];
    let mut points = Vec::new();
    for corner in corners {
        points.push(writer.add_entity("CARTESIAN_POINT", &[text(""), reals(&corner)])?);
    }

    let mut directions = Vec::new();
    for normal in BOX_NORMALS {
        directions.push(writer.add_entity("DIRECTION", &[text(""), reals(&normal)])?);
    }

    let mut planes = Vec::new();
    for (face, &origin) in BOX_ORIGIN_CORNERS.iter().enumerate() {
        let axis = writer.add_entity(
            "AXIS2_PLACEMENT_3D",
            &[
                text(""),
                StepValue::Reference(points[origin]),
                StepValue::Reference(directions[face]),
                StepValue::Omitted,
            ],
        )?;
        planes.push(writer.add_entity("PLANE", &[text(""), StepValue::Reference(axis)])?);
    }
    Ok((points, planes))
}

/// Emits curves, vertices, edges, face loops/bounds, shell and solid brep.
///
/// With `emit_box_surfaces` this produces 102 entities, 159 references and 66
/// reals: 8 points, 6 directions, 6 axis placements, 6 planes, 12 curves, 8
/// vertex points, 12 edge curves, 24 oriented edges, 6 edge loops, 6 outer
/// bounds, 6 advanced faces, 1 closed shell and 1 manifold solid brep.
fn emit_box_topology(
    writer: &mut StepWriter,
    points: &[EntityId],
    planes: &[EntityId],
) -> TestResult {
    let mut curves = Vec::new();
    for &(start, end) in &BOX_EDGE_PAIRS {
        let controls = StepValue::List(vec![
            StepValue::Reference(points[start]),
            StepValue::Reference(points[end]),
        ]);
        let curve = writer.add_entity(
            "B_SPLINE_CURVE_WITH_KNOTS",
            &[
                text(""),
                StepValue::Integer(1),
                controls,
                StepValue::Enumeration(String::from("UNSPECIFIED")),
                flag(false),
                flag(false),
                StepValue::List(vec![StepValue::Integer(2), StepValue::Integer(2)]),
                reals(&[0.0, 1.0]),
                StepValue::Enumeration(String::from("UNSPECIFIED")),
            ],
        )?;
        curves.push(curve);
    }

    let mut vertices = Vec::new();
    for point in points {
        vertices
            .push(writer.add_entity("VERTEX_POINT", &[text(""), StepValue::Reference(*point)])?);
    }

    let mut cube_edges = Vec::new();
    for (index, &(start, end)) in BOX_EDGE_PAIRS.iter().enumerate() {
        let edge = writer.add_entity(
            "EDGE_CURVE",
            &[
                text(""),
                StepValue::Reference(vertices[start]),
                StepValue::Reference(vertices[end]),
                StepValue::Reference(curves[index]),
                flag(true),
            ],
        )?;
        cube_edges.push(edge);
    }

    let mut faces = Vec::new();
    for (face, uses) in BOX_FACE_LOOPS.iter().enumerate() {
        let mut oriented = Vec::new();
        for &(edge, forward) in uses {
            oriented.push(writer.add_entity(
                "ORIENTED_EDGE",
                &[
                    text(""),
                    StepValue::Derived,
                    StepValue::Derived,
                    StepValue::Reference(cube_edges[edge]),
                    flag(forward),
                ],
            )?);
        }
        let loop_id = writer.add_entity("EDGE_LOOP", &[text(""), refs(&oriented)])?;
        let bound = writer.add_entity(
            "FACE_OUTER_BOUND",
            &[text(""), StepValue::Reference(loop_id), flag(true)],
        )?;
        let advanced = writer.add_entity(
            "ADVANCED_FACE",
            &[
                text(""),
                StepValue::List(vec![StepValue::Reference(bound)]),
                StepValue::Reference(planes[face]),
                flag(true),
            ],
        )?;
        faces.push(advanced);
    }

    let shell = writer.add_entity("CLOSED_SHELL", &[text(""), refs(&faces)])?;
    writer.add_entity(
        "MANIFOLD_SOLID_BREP",
        &[text("Box"), StepValue::Reference(shell)],
    )?;
    Ok(())
}

/// Emits the closed unit-cube entity graph through the generic writer core.
fn build_synthetic_box(writer: &mut StepWriter) -> TestResult {
    let (points, planes) = emit_box_surfaces(writer)?;
    emit_box_topology(writer, &points, &planes)
}

#[test]
fn default_header_matches_the_guide_layout() -> TestResult {
    let text = StepWriter::new(&StepOptions::default())?.finish()?;
    let expected = concat!(
        "ISO-10303-21;\n",
        "HEADER;\n",
        "FILE_DESCRIPTION(('TPMS Workbench export'),'2;1');\n",
        "FILE_NAME('cell.step','1970-01-01T00:00:00',('TPMS Workbench'),(''),\
         'tpms-step 0.0.0','TPMS Workbench','');\n",
        "FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\n",
        "ENDSEC;\n",
        "DATA;\n",
        "ENDSEC;\n",
        "END-ISO-10303-21;\n",
    );
    assert_eq!(text, expected);
    assert!(!text.contains('\r'));
    assert_eq!(
        self_check(&text)?,
        SelfCheckReport {
            header_entities: 3,
            data_entities: 0,
            references: 0,
            reals: 0,
        }
    );
    Ok(())
}

#[test]
fn ap214_schema_is_a_parameter_and_self_checks() -> TestResult {
    let options = StepOptions {
        schema: StepSchema::Ap214,
        ..StepOptions::default()
    };
    let text = StepWriter::new(&options)?.finish()?;
    assert!(text.contains("FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n"));
    assert!(!text.contains("AP242"));
    let report = self_check(&text)?;
    assert_eq!(report.header_entities, 3);
    assert_eq!(report.data_entities, 0);
    Ok(())
}

#[test]
fn text_options_escape_apostrophes_backslash_and_unicode() -> TestResult {
    let options = StepOptions {
        file_name: String::from("O'Brien \\ Ü 😀.step"),
        description: String::from("line\nbreak"),
        author: String::from("A'B"),
        organization: String::from("Lab"),
        ..StepOptions::default()
    };
    let text = StepWriter::new(&options)?.finish()?;
    assert!(text.contains(
        "FILE_NAME('O''Brien \\X2\\005C\\X0\\ \\X2\\00DC\\X0\\ \\X4\\0001F600\\X0\\.step',"
    ));
    assert!(text.contains("FILE_DESCRIPTION(('line\\X2\\000A\\X0\\break'),'2;1');\n"));
    assert!(text.contains("('A''B'),('Lab'),"));
    assert_eq!(self_check(&text)?.header_entities, 3);
    Ok(())
}

#[test]
fn invalid_inputs_are_typed_and_leave_writer_state_untouched() -> TestResult {
    let mut writer = StepWriter::new(&StepOptions::default())?;
    assert!(matches!(
        writer.add_entity("cartesian_point", &[]),
        Err(StepError::InvalidEntityName { .. })
    ));
    assert!(matches!(
        writer.add_entity("", &[]),
        Err(StepError::InvalidEntityName { .. })
    ));
    assert!(matches!(
        writer.add_entity("POINT", &[StepValue::Real(f64::NAN)]),
        Err(StepError::NonFiniteReal { .. })
    ));
    assert!(matches!(
        writer.add_entity("POINT", &[StepValue::Enumeration(String::from("bad"))]),
        Err(StepError::InvalidEnumeration { .. })
    ));
    assert!(matches!(
        writer.add_entity("POINT", &[nested_list(MAX_LIST_DEPTH + 1)]),
        Err(StepError::NestingTooDeep { max, .. }) if max == MAX_LIST_DEPTH
    ));

    let point = writer.add_entity(
        "CARTESIAN_POINT",
        &[
            text(""),
            StepValue::List(vec![
                StepValue::Real(1.0),
                StepValue::Real(2.0),
                StepValue::Real(3.0),
            ]),
        ],
    )?;
    assert_eq!(point.get(), 1);
    let text = writer.finish()?;
    assert!(text.contains("DATA;\n#1=CARTESIAN_POINT('',(1.0,2.0,3.0));\nENDSEC;\n"));
    assert_eq!(self_check(&text)?.data_entities, 1);
    Ok(())
}

#[test]
fn invalid_uncertainty_is_rejected_and_zero_is_allowed() -> TestResult {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.1] {
        let options = StepOptions {
            uncertainty: value,
            ..StepOptions::default()
        };
        assert!(matches!(
            StepWriter::new(&options),
            Err(StepError::InvalidUncertainty { .. })
        ));
    }
    let options = StepOptions {
        uncertainty: 0.0,
        ..StepOptions::default()
    };
    StepWriter::new(&options)?.finish()?;
    Ok(())
}

#[test]
fn list_depth_limit_is_enforced_by_writer_and_parser() -> TestResult {
    let mut boundary_writer = StepWriter::new(&StepOptions::default())?;
    let boundary = boundary_writer.add_entity("DEPTH_OK", &[nested_list(MAX_LIST_DEPTH)])?;
    assert_eq!(boundary.get(), 1);
    let boundary_text = boundary_writer.finish()?;
    assert_eq!(self_check(&boundary_text)?.data_entities, 1);

    let mut deep_writer = StepWriter::new(&StepOptions::default())?;
    assert!(matches!(
        deep_writer.add_entity("DEPTH_BAD", &[nested_list(MAX_LIST_DEPTH + 1)]),
        Err(StepError::NestingTooDeep { .. })
    ));
    let after = deep_writer.add_entity("AFTER", &[])?;
    assert_eq!(after.get(), 1);
    let deep_text = deep_writer.finish()?;
    assert!(deep_text.contains("DATA;\n#1=AFTER();\nENDSEC;\n"));

    let lists = format!(
        "{}1{}",
        "(".repeat(MAX_LIST_DEPTH + 1),
        ")".repeat(MAX_LIST_DEPTH + 1)
    );
    let hand_written = format!(
        "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=X({lists});\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    assert!(matches!(
        self_check(&hand_written),
        Err(StepError::NestingTooDeep { max, .. }) if max == MAX_LIST_DEPTH
    ));
    Ok(())
}

#[test]
fn complex_entity_and_typed_value_emit_and_self_check() -> TestResult {
    let mut writer = StepWriter::new(&StepOptions::default())?;
    let point = writer.add_entity(
        "CARTESIAN_POINT",
        &[
            text(""),
            StepValue::List(vec![
                StepValue::Real(1.0),
                StepValue::Real(2.0),
                StepValue::Real(3.0),
            ]),
        ],
    )?;
    assert_eq!(point.get(), 1);
    let measure = writer.add_entity(
        "MEASURE",
        &[StepValue::Typed {
            name: String::from("LENGTH_MEASURE"),
            value: Box::new(StepValue::Real(0.001)),
        }],
    )?;
    assert_eq!(measure.get(), 2);
    let unit = writer.add_complex_entity(&[
        ("LENGTH_UNIT", &[]),
        ("NAMED_UNIT", &[StepValue::Derived]),
        (
            "SI_UNIT",
            &[
                StepValue::Enumeration(String::from("MILLI")),
                StepValue::Enumeration(String::from("METRE")),
            ],
        ),
    ])?;
    assert_eq!(unit.get(), 3);
    let context = writer.add_complex_entity(&[
        ("CONTEXT", &[]),
        (
            "REFERENCE",
            &[StepValue::List(vec![StepValue::Reference(unit)])],
        ),
    ])?;
    assert_eq!(context.get(), 4);

    let text = writer.finish()?;
    assert!(text.contains(concat!(
        "#1=CARTESIAN_POINT('',(1.0,2.0,3.0));\n",
        "#2=MEASURE(LENGTH_MEASURE(0.001));\n",
        "#3=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));\n",
        "#4=(CONTEXT() REFERENCE((#3)));\n",
    )));
    assert_eq!(
        self_check(&text)?,
        SelfCheckReport {
            header_entities: 3,
            data_entities: 4,
            references: 1,
            reals: 4,
        }
    );
    Ok(())
}

#[test]
fn complex_and_typed_errors_are_typed_and_writer_is_atomic() -> TestResult {
    let mut writer = StepWriter::new(&StepOptions::default())?;
    assert!(matches!(
        writer.add_complex_entity(&[]),
        Err(StepError::EmptyComplexEntity)
    ));
    assert!(matches!(
        writer.add_complex_entity(&[("lower", &[])]),
        Err(StepError::InvalidEntityName { .. })
    ));
    assert!(matches!(
        writer.add_complex_entity(&[("FIRST", &[]), ("bad", &[])]),
        Err(StepError::InvalidEntityName { .. })
    ));
    assert!(matches!(
        writer.add_complex_entity(&[("FIRST", &[]), ("SECOND", &[StepValue::Real(f64::NAN)]),]),
        Err(StepError::NonFiniteReal { .. })
    ));
    assert!(matches!(
        writer.add_complex_entity(&[
            ("FIRST", &[]),
            ("SECOND", &[nested_list(MAX_LIST_DEPTH + 1)]),
        ]),
        Err(StepError::NestingTooDeep { .. })
    ));
    assert!(matches!(
        writer.add_entity(
            "MEASURE",
            &[StepValue::Typed {
                name: String::from("lower_measure"),
                value: Box::new(StepValue::Integer(1)),
            }],
        ),
        Err(StepError::InvalidEntityName { .. })
    ));
    assert!(matches!(
        writer.add_entity(
            "MEASURE",
            &[StepValue::Typed {
                name: String::from("LENGTH_MEASURE"),
                value: Box::new(StepValue::Real(f64::INFINITY)),
            }],
        ),
        Err(StepError::NonFiniteReal { .. })
    ));

    let after = writer.add_entity("AFTER", &[])?;
    assert_eq!(after.get(), 1);
    let text = writer.finish()?;
    assert!(text.contains("DATA;\n#1=AFTER();\nENDSEC;\n"));
    assert_eq!(self_check(&text)?.data_entities, 1);
    Ok(())
}

fn nested_typed(levels: usize) -> StepValue {
    let mut value = StepValue::Integer(1);
    for _ in 0..levels {
        value = StepValue::Typed {
            name: String::from("T"),
            value: Box::new(value),
        };
    }
    value
}

#[test]
fn typed_value_nesting_limit_matches_lists_in_writer_and_parser() -> TestResult {
    let mut boundary_writer = StepWriter::new(&StepOptions::default())?;
    let boundary = boundary_writer.add_entity("TYPED_OK", &[nested_typed(MAX_LIST_DEPTH)])?;
    assert_eq!(boundary.get(), 1);
    let boundary_text = boundary_writer.finish()?;
    assert_eq!(self_check(&boundary_text)?.data_entities, 1);

    let mut deep_writer = StepWriter::new(&StepOptions::default())?;
    assert!(matches!(
        deep_writer.add_entity("TYPED_BAD", &[nested_typed(MAX_LIST_DEPTH + 1)]),
        Err(StepError::NestingTooDeep { max, .. }) if max == MAX_LIST_DEPTH
    ));
    let after = deep_writer.add_entity("AFTER", &[])?;
    assert_eq!(after.get(), 1);

    let ok_nested = format!(
        "{}1{}",
        "T(".repeat(MAX_LIST_DEPTH),
        ")".repeat(MAX_LIST_DEPTH)
    );
    let ok_text = format!(
        "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=X({ok_nested});\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    assert_eq!(self_check(&ok_text)?.data_entities, 1);

    let deep_nested = format!(
        "{}1{}",
        "T(".repeat(MAX_LIST_DEPTH + 1),
        ")".repeat(MAX_LIST_DEPTH + 1)
    );
    let deep_text = format!(
        "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=X({deep_nested});\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    assert!(matches!(
        self_check(&deep_text),
        Err(StepError::NestingTooDeep { depth, max })
            if depth == MAX_LIST_DEPTH + 1 && max == MAX_LIST_DEPTH
    ));
    Ok(())
}

#[test]
fn synthetic_box_round_trips_through_self_check_deterministically() -> TestResult {
    let mut first_writer = StepWriter::new(&StepOptions::default())?;
    build_synthetic_box(&mut first_writer)?;
    let first = first_writer.finish()?;

    let mut second_writer = StepWriter::new(&StepOptions::default())?;
    build_synthetic_box(&mut second_writer)?;
    let second = second_writer.finish()?;
    assert_eq!(first, second, "repeated export must be byte-identical");

    let report = self_check(&first)?;
    assert_eq!(
        report,
        SelfCheckReport {
            header_entities: 3,
            data_entities: 102,
            references: 159,
            reals: 66,
        }
    );
    assert!(first.contains("#1=CARTESIAN_POINT('',(0.0,0.0,0.0));\n"));
    assert!(first.ends_with("#102=MANIFOLD_SOLID_BREP('Box',#101);\nENDSEC;\nEND-ISO-10303-21;\n"));
    assert!(!first.contains('\r'));
    assert!(first.lines().all(|line| !line.ends_with(' ')));

    let ap214_options = StepOptions {
        schema: StepSchema::Ap214,
        ..StepOptions::default()
    };
    let mut ap214_writer = StepWriter::new(&ap214_options)?;
    build_synthetic_box(&mut ap214_writer)?;
    let ap214 = ap214_writer.finish()?;
    assert_eq!(
        ap214,
        first.replace(
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF",
            "AUTOMOTIVE_DESIGN"
        )
    );
    assert_eq!(self_check(&ap214)?, report);
    Ok(())
}
