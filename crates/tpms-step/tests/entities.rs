// SPDX-License-Identifier: Apache-2.0

//! P1-20 tests: synthetic curved-face solid export, entity schemas,
//! orientation preservation, determinism and typed failures.

use std::error::Error;

use tpms_brep::{
    Brep, BrepError, Edge, EdgeUse, Face, FaceGeometry, Plane, Shell, Vertex, validate_brep,
};
use tpms_fit::{BSplineCurve, BSplineSurface, ControlGrid};
use tpms_step::{SelfCheckReport, StepError, StepOptions, StepSchema, self_check, write_step};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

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
fn curved_solid() -> TestResult<Brep> {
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

fn count_entities(text: &str, keyword: &str) -> usize {
    let prefix = format!("={keyword}");
    text.lines()
        .filter(|line| line.starts_with('#') && line.contains(&prefix))
        .count()
}

#[test]
fn synthetic_curved_solid_validates_with_expected_topology() -> TestResult {
    let brep = curved_solid()?;
    let report = validate_brep(&brep)?;
    assert_eq!(report.vertices, 8);
    assert_eq!(report.edges, 12);
    assert_eq!(report.faces, 6);
    assert_eq!(report.shells.len(), 1);
    let shell = report.shells.first().ok_or("missing shell report")?;
    assert_eq!(shell.shell, 0);
    assert_eq!(shell.vertices, 8);
    assert_eq!(shell.edges, 12);
    assert_eq!(shell.faces, 6);
    assert_eq!(shell.euler_characteristic, 2);
    assert_eq!(shell.genus, 0);
    assert_eq!(report.euler_characteristic, 2);
    assert_eq!(report.genus, 0);
    Ok(())
}

fn assert_ap242_header(text: &str) {
    let expected_start = concat!(
        "ISO-10303-21;\n",
        "HEADER;\n",
        "FILE_DESCRIPTION(('TPMS Workbench export'),'2;1');\n",
        "FILE_NAME('cell.step','1970-01-01T00:00:00',('TPMS Workbench'),(''),\
         'tpms-step 0.0.0','TPMS Workbench','');\n",
        "FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\n",
        "ENDSEC;\n",
        "DATA;\n",
        "#1=APPLICATION_CONTEXT('Managed model based 3d engineering');\n",
        "#2=APPLICATION_PROTOCOL_DEFINITION('international standard',\
         'ap242_managed_model_based_3d_engineering',2014,#1);\n",
        "#3=PRODUCT_CONTEXT('',#1,'mechanical');\n",
        "#4=PRODUCT('cell.step','TPMS Workbench export','',(#3));\n",
        "#5=PRODUCT_DEFINITION_FORMATION('','',#4);\n",
        "#6=PRODUCT_DEFINITION_CONTEXT('part definition',#1,'design');\n",
        "#7=PRODUCT_DEFINITION('design','',#5,#6);\n",
        "#8=PRODUCT_DEFINITION_SHAPE('','',#7);\n",
        "#9=PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#4));\n",
        "#10=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));\n",
        "#11=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));\n",
        "#12=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());\n",
        "#13=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.001),#10,\
         'distance_accuracy_value','confusion accuracy');\n",
        "#14=(GEOMETRIC_REPRESENTATION_CONTEXT(3) \
         GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#13)) \
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#10,#11,#12)) \
         REPRESENTATION_CONTEXT('','3D Context with UNIT and UNCERTAINTY'));\n",
        "#15=CARTESIAN_POINT('',(0.0,0.0,0.0));\n",
        "#16=VERTEX_POINT('',#15);\n",
        "#17=CARTESIAN_POINT('',(10.0,0.0,0.0));\n",
        "#18=VERTEX_POINT('',#17);\n",
        "#19=CARTESIAN_POINT('',(10.0,10.0,0.0));\n",
        "#20=VERTEX_POINT('',#19);\n",
        "#21=CARTESIAN_POINT('',(0.0,10.0,0.0));\n",
        "#22=VERTEX_POINT('',#21);\n",
        "#23=CARTESIAN_POINT('',(0.0,0.0,10.0));\n",
        "#24=VERTEX_POINT('',#23);\n",
        "#25=CARTESIAN_POINT('',(10.0,0.0,10.0));\n",
        "#26=VERTEX_POINT('',#25);\n",
        "#27=CARTESIAN_POINT('',(10.0,10.0,10.0));\n",
        "#28=VERTEX_POINT('',#27);\n",
        "#29=CARTESIAN_POINT('',(0.0,10.0,10.0));\n",
        "#30=VERTEX_POINT('',#29);\n",
    );
    assert!(text.starts_with(expected_start));
}

fn assert_ap242_geometry(text: &str) {
    assert!(text.contains(
        "#31=B_SPLINE_CURVE_WITH_KNOTS('',1,(#15,#17),.UNSPECIFIED.,.F.,.F.,\
         (2,2),(0.0,1.0),.UNSPECIFIED.);\n#32=EDGE_CURVE('',#16,#18,#31,.T.);\n"
    ));
    assert!(text.contains(
        "#41=B_SPLINE_CURVE_WITH_KNOTS('',3,(#23,#39,#40,#25),.UNSPECIFIED.,\
         .F.,.F.,(4,4),(0.0,1.0),.UNSPECIFIED.);\n#42=EDGE_CURVE('',#24,#26,#41,.T.);\n"
    ));
    assert!(text.contains(
        "#139=B_SPLINE_SURFACE_WITH_KNOTS('',3,3,\
         ((#123,#124,#125,#126),(#127,#128,#129,#130),\
         (#131,#132,#133,#134),(#135,#136,#137,#138)),.UNSPECIFIED.,\
         .F.,.F.,.F.,(4,4),(4,4),(0.0,1.0),(0.0,1.0),.UNSPECIFIED.);\n"
    ));

    assert!(text.contains("#74=ADVANCED_FACE('',(#73),#67,.T.);\n"));
    assert!(text.contains("#86=ADVANCED_FACE('',(#85),#79,.T.);\n"));
    assert!(text.contains("#98=ADVANCED_FACE('',(#97),#91,.F.);\n"));
    assert!(text.contains("#110=ADVANCED_FACE('',(#109),#103,.T.);\n"));
    assert!(text.contains("#122=ADVANCED_FACE('',(#121),#115,.F.);\n"));
    assert!(text.contains("#146=ADVANCED_FACE('',(#145),#139,.T.);\n"));

    assert!(text.contains("#68=ORIENTED_EDGE('',*,*,#38,.F.);\n"));
    assert!(text.contains("#69=ORIENTED_EDGE('',*,*,#36,.F.);\n"));
    assert!(text.contains("#70=ORIENTED_EDGE('',*,*,#34,.F.);\n"));
    assert!(text.contains("#71=ORIENTED_EDGE('',*,*,#32,.F.);\n"));
    assert!(text.contains("#140=ORIENTED_EDGE('',*,*,#42,.T.);\n"));
    assert!(text.contains("#143=ORIENTED_EDGE('',*,*,#54,.T.);\n"));
    assert!(text.contains("#144=EDGE_LOOP('',(#140,#141,#142,#143));\n"));
    assert!(text.contains("#145=FACE_OUTER_BOUND('',#144,.T.);\n"));
    assert!(text.contains(
        "#147=CLOSED_SHELL('',(#74,#86,#98,#110,#122,#146));\n\
         #148=MANIFOLD_SOLID_BREP('',#147);\n\
         #149=CARTESIAN_POINT('',(0.0,0.0,0.0));\n\
         #150=DIRECTION('',(0.0,0.0,1.0));\n\
         #151=DIRECTION('',(1.0,0.0,0.0));\n\
         #152=AXIS2_PLACEMENT_3D('',#149,#150,#151);\n\
         #153=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#152,#148),#14);\n\
         #154=SHAPE_DEFINITION_REPRESENTATION(#8,#153);\n\
         ENDSEC;\n\
         END-ISO-10303-21;\n"
    ));
}

fn assert_ap242_entity_counts(text: &str) {
    assert_eq!(count_entities(text, "CARTESIAN_POINT"), 38);
    assert_eq!(count_entities(text, "DIRECTION"), 12);
    assert_eq!(count_entities(text, "AXIS2_PLACEMENT_3D"), 6);
    assert_eq!(count_entities(text, "PLANE"), 5);
    assert_eq!(count_entities(text, "B_SPLINE_CURVE_WITH_KNOTS"), 12);
    assert_eq!(count_entities(text, "VERTEX_POINT"), 8);
    assert_eq!(count_entities(text, "EDGE_CURVE"), 12);
    assert_eq!(count_entities(text, "B_SPLINE_SURFACE_WITH_KNOTS"), 1);
    assert_eq!(count_entities(text, "ORIENTED_EDGE"), 24);
    assert_eq!(count_entities(text, "EDGE_LOOP"), 6);
    assert_eq!(count_entities(text, "FACE_OUTER_BOUND"), 6);
    assert_eq!(count_entities(text, "FACE_BOUND"), 0);
    assert_eq!(count_entities(text, "ADVANCED_FACE"), 6);
    assert_eq!(count_entities(text, "CLOSED_SHELL"), 1);
    assert_eq!(count_entities(text, "MANIFOLD_SOLID_BREP"), 1);
    assert_eq!(
        count_entities(text, "ADVANCED_BREP_SHAPE_REPRESENTATION"),
        1
    );
    assert_eq!(count_entities(text, "SHAPE_DEFINITION_REPRESENTATION"), 1);
    assert_eq!(
        text.lines()
            .filter(|line| line.starts_with('#') && line.contains("=("))
            .count(),
        4
    );
}

#[test]
fn ap242_export_matches_expected_graph_and_self_check() -> TestResult {
    let brep = curved_solid()?;
    let options = StepOptions::default();
    let first = write_step(&brep, &options)?;
    let second = write_step(&brep, &options)?;
    assert_eq!(first, second, "repeated export must be byte-identical");
    assert!(!first.contains('\r'));
    assert!(first.lines().all(|line| !line.ends_with(' ')));
    assert_eq!(
        self_check(&first)?,
        SelfCheckReport {
            header_entities: 3,
            data_entities: 154,
            references: 207,
            reals: 179,
        }
    );
    assert_ap242_header(&first);
    assert_ap242_geometry(&first);
    assert_ap242_entity_counts(&first);
    Ok(())
}

#[test]
fn ap242_curved_solid_export_matches_insta_snapshot() -> TestResult {
    let text = write_step(&curved_solid()?, &StepOptions::default())?;
    insta::assert_snapshot!("ap242_curved_solid", text);
    Ok(())
}

#[test]
fn ap214_curved_solid_export_matches_insta_snapshot() -> TestResult {
    let options = StepOptions {
        schema: StepSchema::Ap214,
        ..StepOptions::default()
    };
    let text = write_step(&curved_solid()?, &options)?;
    insta::assert_snapshot!("ap214_curved_solid", text);
    Ok(())
}

#[test]
fn repeated_exports_from_independent_fixtures_are_byte_identical() -> TestResult {
    let first = write_step(&curved_solid()?, &StepOptions::default())?;
    let second = write_step(&curved_solid()?, &StepOptions::default())?;
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "two independent runs must produce the same bytes"
    );
    assert_eq!(first.len(), 7_729);
    assert!(!first.as_bytes().contains(&b'\r'));
    assert!(first.ends_with("END-ISO-10303-21;\n"));
    Ok(())
}

#[test]
fn ap214_export_differs_only_in_schema_and_protocol_metadata() -> TestResult {
    let brep = curved_solid()?;
    let ap242 = write_step(&brep, &StepOptions::default())?;
    let ap214_options = StepOptions {
        schema: StepSchema::Ap214,
        ..StepOptions::default()
    };
    let ap214 = write_step(&brep, &ap214_options)?;
    let ap214_again = write_step(&brep, &ap214_options)?;
    assert_eq!(ap214, ap214_again, "repeated AP214 export must match");
    assert!(ap214.contains("FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n"));
    assert!(ap214.contains(
        "#1=APPLICATION_CONTEXT('core data for automotive mechanical design processes');\n\
         #2=APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',\
         2000,#1);\n"
    ));
    assert_eq!(
        ap214,
        ap242
            .replace(
                "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF",
                "AUTOMOTIVE_DESIGN"
            )
            .replace(
                "APPLICATION_CONTEXT('Managed model based 3d engineering')",
                "APPLICATION_CONTEXT('core data for automotive mechanical design processes')"
            )
            .replace(
                "'ap242_managed_model_based_3d_engineering',2014",
                "'automotive_design',2000"
            )
    );
    assert_eq!(self_check(&ap214)?, self_check(&ap242)?);
    Ok(())
}

#[test]
fn custom_options_flow_into_product_and_uncertainty() -> TestResult {
    let brep = curved_solid()?;
    let options = StepOptions {
        file_name: String::from("part O'Brien.step"),
        description: String::from("Curved cell"),
        uncertainty: 0.0025,
        ..StepOptions::default()
    };
    let text = write_step(&brep, &options)?;
    assert!(text.contains("#4=PRODUCT('part O''Brien.step','Curved cell','',(#3));\n"));
    assert!(text.contains(
        "#13=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.0025),#10,\
         'distance_accuracy_value','confusion accuracy');\n"
    ));
    assert_eq!(
        self_check(&text)?,
        SelfCheckReport {
            header_entities: 3,
            data_entities: 154,
            references: 207,
            reals: 179,
        }
    );
    Ok(())
}

#[test]
fn invalid_brep_is_typed_with_source_and_options_are_checked_first() -> TestResult {
    let invalid = Brep {
        vertices: Vec::new(),
        edges: Vec::new(),
        faces: Vec::new(),
        shells: Vec::new(),
    };
    let error = match write_step(&invalid, &StepOptions::default()) {
        Ok(text) => return Err(format!("expected failure, got {} bytes", text.len()).into()),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        StepError::InvalidBrep {
            source: BrepError::EmptyBrep
        }
    ));
    assert_eq!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<BrepError>()),
        Some(&BrepError::EmptyBrep)
    );
    assert!(error.to_string().contains("invalid B-rep for STEP export"));

    let bad_uncertainty = StepOptions {
        uncertainty: f64::NAN,
        ..StepOptions::default()
    };
    assert!(matches!(
        write_step(&invalid, &bad_uncertainty),
        Err(StepError::InvalidUncertainty { .. })
    ));
    Ok(())
}
