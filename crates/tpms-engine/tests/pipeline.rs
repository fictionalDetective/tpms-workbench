// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;

use tpms_engine::{
    CsvSectionSetting, Distribution, DistributionMap, DomainShape, ExportBundle, ExportReport,
    ExportSchema, ExportSettings, FitTolerance, GradedParameter, ModelMode, PipelineError, Project,
    ProjectBackend, Specimen, ThicknessMode, ThicknessSpec, run_export,
};
use tpms_field::Preset;
use tpms_step::CsvSection;

fn uniform_project(family: Preset) -> Project {
    Project {
        version: 1,
        mode: ModelMode::Uniform,
        specimen: Specimen {
            shape: DomainShape::Box,
            size_mm: [10.0, 10.0, 10.0],
            cells: [1, 1, 1],
            family,
            level: 0.0,
            thickness: ThicknessSpec {
                target_mm: 1.0,
                tolerance_mm: 0.05,
                mode: ThicknessMode::NominalFieldOffset,
            },
            density: None,
            fit: FitTolerance {
                tolerance_rel: 0.001,
                degree: 3,
            },
        },
        maps: Vec::new(),
        regions: Vec::new(),
        export: ExportSettings {
            step_schema: ExportSchema::Ap242,
            stl_tolerance_mm: 0.02,
            csv_sections: vec![
                CsvSectionSetting::Parameters,
                CsvSectionSetting::Metrics,
                CsvSectionSetting::Validation,
            ],
        },
        last_report: None,
        backend: ProjectBackend::Auto,
        unknown_fields: BTreeMap::new(),
    }
}

fn assert_sha256(value: &str) {
    assert_eq!(value.len(), 64, "{value}");
    assert!(
        value
            .chars()
            .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character)),
        "{value}"
    );
}

fn assert_csv_sections(text: &str, sections: &[CsvSection]) {
    assert!(text.starts_with("version,section,scope,metric,value,unit,note\n"));
    assert!(text.ends_with('\n'));
    assert!(!text.contains('\r'));
    let lines = text.lines().skip(1).collect::<Vec<_>>();
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|line| line.starts_with("1,")));
    let names = sections
        .iter()
        .map(|section| format!(",{section:?},"))
        .collect::<Vec<_>>();
    for (index, name) in names.iter().enumerate() {
        assert!(lines.iter().any(|line| line.contains(name)), "{name}");
        if let Some(next) = names.get(index + 1) {
            let last_current = lines
                .iter()
                .rposition(|line| line.contains(name))
                .expect("current section");
            let first_next = lines
                .iter()
                .position(|line| line.contains(next))
                .expect("next section");
            assert!(last_current < first_next, "{name} must precede {next}");
        }
    }
}

#[test]
fn schwarz_p_exports_all_outputs_and_repeats_byte_identically() {
    let project = uniform_project(Preset::SchwarzP);
    let first = run_export(&project).expect("first export");
    let second = run_export(&project).expect("second export");
    assert_eq!(first.step_text, second.step_text);
    assert_eq!(first.stl_bytes, second.stl_bytes);
    assert_eq!(first.csv_text, second.csv_text);
    let mut first_report = first.report.clone();
    let mut second_report = second.report.clone();
    assert!(first_report.elapsed_ms >= 0.0);
    assert!(first_report.elapsed_ms.is_finite());
    assert!(second_report.elapsed_ms.is_finite());
    first_report.elapsed_ms = 0.0;
    second_report.elapsed_ms = 0.0;
    assert_eq!(first_report, second_report);
    assert_schwarz_p_report(&first.report);
    assert_schwarz_p_exchange(&first);
}

fn assert_schwarz_p_report(report: &ExportReport) {
    assert_eq!(report.family, Preset::SchwarzP);
    assert_eq!(report.mode, ModelMode::Uniform);
    assert!((report.cell_size_mm - 10.0).abs() <= 1e-12);
    assert!(report.level.abs() <= 1e-12);
    assert_eq!(report.thickness_mode, ThicknessMode::NominalFieldOffset);
    assert!((report.thickness_target_mm - 1.0).abs() <= 1e-12);
    assert!((report.thickness_tolerance_mm - 0.05).abs() <= 1e-12);
    let expected_offset = std::f64::consts::PI / 10.0;
    assert!(
        (report.thickness_offset - expected_offset).abs() <= 1e-12,
        "{}",
        report.thickness_offset
    );

    assert_eq!(report.fit.degree, 3);
    assert!((report.fit.tolerance_rel - 0.001).abs() <= 1e-12);
    assert!((report.fit.tolerance_mm - 0.01).abs() <= 1e-12);
    assert!((report.fit.error_limit_mm - 0.01).abs() <= 1e-12);
    assert!(report.fit.minus_max_error_mm > 0.0);
    assert!(report.fit.plus_max_error_mm > 0.0);
    assert_eq!(
        report.fit.max_error_mm,
        report
            .fit
            .minus_max_error_mm
            .max(report.fit.plus_max_error_mm)
    );
    assert!((report.fit.max_error_rel - report.fit.max_error_mm / 10.0).abs() <= 1e-12);
    assert!(report.fit.error_limit_met);
    assert!(report.fit.max_error_mm <= report.fit.error_limit_mm);
    assert!(report.fit.minus_control_points > 0);
    assert!(report.fit.plus_control_points > 0);

    assert_eq!(report.topology.vertices, 136);
    assert_eq!(report.topology.edges, 240);
    assert_eq!(report.topology.faces, 102);
    assert_eq!(report.topology.shells, 1);
    assert_eq!(report.topology.euler_characteristic, -2);
    assert_eq!(report.topology.genus, 2);
    assert_eq!(report.topology.cap_faces, 6);
    assert_eq!(report.topology.box_edge_segments, 0);
    assert_eq!(report.topology.solid_bodies, 1);
    assert!(report.topology.single_solid);
    assert_eq!(report.topology.per_shell.len(), 1);
    let shell = report.topology.per_shell.first().expect("one shell");
    assert_eq!(shell.shell, 0);
    assert_eq!(shell.vertices, 136);
    assert_eq!(shell.edges, 240);
    assert_eq!(shell.faces, 102);
    assert_eq!(shell.euler_characteristic, -2);
    assert_eq!(shell.genus, 2);

    assert_eq!(report.thickness.grid_side, 9);
    assert_eq!(report.thickness.face_count, 96);
    assert_eq!(report.thickness.valid_samples, 7776);
    assert_eq!(report.thickness.skipped_samples, 0);
    assert!(report.thickness.min_mm > 0.0);
    assert!(report.thickness.min_mm <= report.thickness.mean_mm);
    assert!(report.thickness.mean_mm <= report.thickness.max_mm);
    assert!(report.thickness.max_mm.is_finite());

    assert_eq!(report.tessellation.triangle_count, 13056);
    assert_eq!(report.tessellation.shell_count, 1);
    assert_eq!(report.tessellation.segments_per_edge, 8);
    assert!((report.tessellation.chordal_tolerance_mm - 0.02).abs() <= 1e-12);
    assert!(report.tessellation.max_sampled_deviation_mm > 0.0);
    assert!(report.tessellation.max_sampled_deviation_mm <= 0.02);
    assert!(report.tessellation.signed_volume_mm3 > 0.0);
    assert!(
        (report.tessellation.relative_density - report.tessellation.signed_volume_mm3 / 1000.0)
            .abs()
            <= 1e-12
    );
    assert_eq!(report.step_schema, ExportSchema::Ap242);
}

fn assert_schwarz_p_exchange(bundle: &ExportBundle) {
    let first = bundle;
    let report = &first.report;
    assert!(first.step_text.starts_with("ISO-10303-21;\n"));
    assert!(
        first
            .step_text
            .contains("FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));")
    );
    assert!(first.step_text.ends_with("END-ISO-10303-21;\n"));
    assert_eq!(report.step.bytes, first.step_text.len());
    assert_sha256(&report.step.sha256);
    assert_eq!(report.stl.bytes, first.stl_bytes.len());
    assert_sha256(&report.stl.sha256);
    assert_eq!(report.csv.bytes, first.csv_text.len());
    assert_sha256(&report.csv.sha256);
    assert_ne!(report.step.sha256, report.stl.sha256);
    assert_ne!(report.step.sha256, report.csv.sha256);
    assert_ne!(report.stl.sha256, report.csv.sha256);

    assert_eq!(
        first.stl_bytes.len(),
        84 + 50 * report.tessellation.triangle_count
    );
    assert!(
        first
            .stl_bytes
            .starts_with(b"TPMS Workbench binary STL (mm)")
    );
    let recorded_count: [u8; 4] = first
        .stl_bytes
        .get(80..84)
        .expect("STL triangle count field")
        .try_into()
        .expect("four bytes");
    assert_eq!(
        usize::try_from(u32::from_le_bytes(recorded_count)).expect("count fits usize"),
        report.tessellation.triangle_count
    );

    assert_eq!(
        report.csv_sections,
        vec![
            CsvSectionSetting::Parameters,
            CsvSectionSetting::Metrics,
            CsvSectionSetting::Validation,
        ]
    );
    assert_csv_sections(
        &first.csv_text,
        &[
            CsvSection::Parameters,
            CsvSection::Metrics,
            CsvSection::Validation,
        ],
    );
    assert!(
        first
            .csv_text
            .contains("1,Parameters,project,mode,Uniform,,single uniform cell\n")
    );
    assert!(
        first
            .csv_text
            .contains("1,Parameters,specimen,preset,schwarz-p,,")
    );
    assert!(first.csv_text.contains("1,Parameters,specimen,formula,"));
    assert!(
        first
            .csv_text
            .contains("1,Parameters,specimen,thickness_target_mm,1.000000000,mm,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Parameters,specimen,thickness_mode,NominalFieldOffset,,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Parameters,export,stl_tolerance_mm,0.020000000,mm,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Parameters,export,step_schema,ap242,,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Metrics,\"cell[0,0,0]\",vertices,136.000000000,,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Metrics,\"cell[0,0,0]\",stl_triangles,13056.000000000,,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Validation,\"cell[0,0,0]\",compound_valid,true,,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Validation,\"cell[0,0,0]\",watertight,true,,")
    );
    assert!(
        first
            .csv_text
            .contains("1,Validation,\"cell[0,0,0]\",chordal_tolerance_met,true,,")
    );
}

#[test]
fn gyroid_uniform_nominal_export_reports_shells_and_digests() {
    let bundle = run_export(&uniform_project(Preset::Gyroid)).expect("gyroid export");
    let report = &bundle.report;
    assert_eq!(report.family, Preset::Gyroid);
    assert_eq!(report.topology.vertices, 292);
    assert_eq!(report.topology.edges, 516);
    assert_eq!(report.topology.faces, 222);
    assert_eq!(report.topology.shells, 3);
    assert_eq!(report.topology.euler_characteristic, -2);
    assert_eq!(report.topology.genus, 4);
    assert_eq!(report.topology.cap_faces, 30);
    assert_eq!(report.topology.box_edge_segments, 36);
    assert_eq!(report.topology.solid_bodies, 3);
    assert!(!report.topology.single_solid);
    let shell_genera = report
        .topology
        .per_shell
        .iter()
        .map(|shell| (shell.shell, shell.genus, shell.faces))
        .collect::<Vec<_>>();
    assert_eq!(shell_genera, vec![(0, 4, 210), (1, 0, 6), (2, 0, 6)]);

    assert!(report.fit.error_limit_met);
    assert!(report.fit.max_error_mm <= report.fit.error_limit_mm);
    assert!(report.fit.minus_control_points > 0);
    assert!(report.fit.plus_control_points > 0);

    assert_eq!(report.thickness.face_count, 192);
    assert_eq!(report.thickness.valid_samples, 15552);
    assert_eq!(report.thickness.skipped_samples, 0);
    assert!(report.thickness.min_mm > 0.0);
    assert!(report.thickness.min_mm <= report.thickness.mean_mm);
    assert!(report.thickness.mean_mm <= report.thickness.max_mm);

    assert_eq!(report.tessellation.shell_count, 3);
    assert!(report.tessellation.triangle_count > 0);
    assert!(report.tessellation.max_sampled_deviation_mm <= 0.02);
    assert!(report.tessellation.signed_volume_mm3 > 0.0);
    assert!(
        (report.tessellation.relative_density - report.tessellation.signed_volume_mm3 / 1000.0)
            .abs()
            <= 1e-12
    );
    assert_eq!(
        bundle.stl_bytes.len(),
        84 + 50 * report.tessellation.triangle_count
    );
    assert_eq!(report.step.bytes, bundle.step_text.len());
    assert_eq!(report.stl.bytes, bundle.stl_bytes.len());
    assert_eq!(report.csv.bytes, bundle.csv_text.len());
    assert_sha256(&report.step.sha256);
    assert_sha256(&report.stl.sha256);
    assert_sha256(&report.csv.sha256);
    assert!(
        bundle
            .step_text
            .contains("FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));")
    );
    assert!(
        bundle
            .csv_text
            .contains("1,Parameters,specimen,preset,gyroid,,")
    );
    assert!(
        bundle
            .csv_text
            .contains("1,Metrics,\"cell[0,0,0]\",shells,3.000000000,,")
    );
    assert!(
        bundle
            .csv_text
            .contains("1,Metrics,\"cell[0,0,0]\",solid_bodies,3.000000000,,")
    );
}

#[test]
fn ap214_is_selectable_and_csv_sections_follow_canonical_order() {
    let mut ap214 = uniform_project(Preset::SchwarzP);
    ap214.export.step_schema = ExportSchema::Ap214;
    ap214.export.csv_sections = vec![CsvSectionSetting::Validation, CsvSectionSetting::Parameters];
    let ap214_bundle = run_export(&ap214).expect("ap214 export");
    assert_eq!(ap214_bundle.report.step_schema, ExportSchema::Ap214);
    assert!(
        ap214_bundle
            .step_text
            .contains("FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));")
    );
    assert!(
        !ap214_bundle
            .step_text
            .contains("AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF")
    );
    assert!(
        ap214_bundle
            .csv_text
            .contains("1,Parameters,export,step_schema,ap214,,")
    );
    assert_eq!(
        ap214_bundle.report.csv_sections,
        vec![CsvSectionSetting::Parameters, CsvSectionSetting::Validation,]
    );
    assert_csv_sections(
        &ap214_bundle.csv_text,
        &[CsvSection::Parameters, CsvSection::Validation],
    );
    assert!(!ap214_bundle.csv_text.contains(",Metrics,"));
    assert!(
        ap214_bundle
            .csv_text
            .contains("1,Parameters,export,csv_sections,\"parameters,validation\",,")
    );

    let ap242_bundle = run_export(&uniform_project(Preset::SchwarzP)).expect("ap242 export");
    assert_eq!(ap242_bundle.report.step_schema, ExportSchema::Ap242);
    assert!(
        ap242_bundle
            .step_text
            .contains("FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));")
    );
    assert_ne!(ap214_bundle.step_text, ap242_bundle.step_text);
    assert_ne!(ap214_bundle.csv_text, ap242_bundle.csv_text);
    assert_eq!(ap214_bundle.stl_bytes, ap242_bundle.stl_bytes);
}

fn refusal(project: &Project) -> PipelineError {
    run_export(project).expect_err("request must be refused before geometry")
}

#[test]
fn unsupported_families_and_true_uniform_are_typed_refusals() {
    for family in [Preset::SchwarzD, Preset::Neovius] {
        let error = refusal(&uniform_project(family));
        assert!(
            matches!(
                error,
                PipelineError::UnsupportedFamily { family: rejected } if rejected == family
            ),
            "{error}"
        );
        let rendered = error.to_string();
        if family == Preset::SchwarzD {
            assert!(rendered.contains("Schwarz D"), "{rendered}");
            assert!(rendered.contains("split"), "{rendered}");
        } else {
            assert!(rendered.contains("Neovius"), "{rendered}");
        }
        assert!(std::error::Error::source(&error).is_none());
    }

    let mut project = uniform_project(Preset::Gyroid);
    project.specimen.thickness.mode = ThicknessMode::TrueUniform;
    let error = refusal(&project);
    assert!(matches!(error, PipelineError::TrueUniformPending));
    let rendered = error.to_string();
    assert!(rendered.contains("P2-00"), "{rendered}");
    assert!(rendered.contains("NominalFieldOffset"), "{rendered}");
    assert!(std::error::Error::source(&error).is_none());
}

#[test]
fn modes_maps_regions_density_cells_backend_and_parameters_are_refused_typed() {
    let base = uniform_project(Preset::Gyroid);
    for mode in [ModelMode::Gradient, ModelMode::Heterogeneous] {
        let mut project = base.clone();
        project.mode = mode;
        let error = refusal(&project);
        assert!(matches!(error, PipelineError::UnsupportedMode(rejected) if rejected == mode));
        assert!(error.to_string().contains("not supported"));
    }

    let mut project = base.clone();
    project.maps = vec![DistributionMap {
        parameter: GradedParameter::TargetDensity,
        distribution: Distribution::Linear {
            start: 0.25,
            end: 0.35,
        },
        per_region: false,
    }];
    let error = refusal(&project);
    assert!(matches!(
        error,
        PipelineError::UnsupportedFeature("distribution maps")
    ));

    let mut project = base.clone();
    project.regions = vec![tpms_engine::Region {
        family: Preset::Gyroid,
        bounds: tpms_engine::RegionGrid {
            min: [0, 0, 0],
            max: [1, 1, 1],
        },
        parameters: BTreeMap::new(),
        target_density: None,
        thickness: ThicknessSpec {
            target_mm: 1.0,
            tolerance_mm: 0.05,
            mode: ThicknessMode::NominalFieldOffset,
        },
    }];
    let error = refusal(&project);
    assert!(matches!(
        error,
        PipelineError::UnsupportedFeature("heterogeneous regions")
    ));

    let mut project = base.clone();
    project.specimen.density = Some(tpms_engine::DensityTarget {
        relative: 0.3,
        tolerance: 0.01,
    });
    let error = refusal(&project);
    assert!(matches!(
        error,
        PipelineError::UnsupportedFeature("density target calibration")
    ));

    let mut project = base.clone();
    project.specimen.cells = [2, 1, 1];
    assert!(matches!(
        refusal(&project),
        PipelineError::UnsupportedCells { cells: [2, 1, 1] }
    ));

    let mut project = base.clone();
    project.backend = ProjectBackend::Gpu;
    let error = refusal(&project);
    assert!(matches!(
        error,
        PipelineError::UnsupportedBackend {
            backend: ProjectBackend::Gpu
        }
    ));
    assert!(error.to_string().contains("runs on CPU"));

    let mut project = base.clone();
    project.backend = ProjectBackend::Cpu;
    project.version = 2;
    assert!(matches!(
        refusal(&project),
        PipelineError::UnsupportedProjectVersion { version: 2 }
    ));
}

type Mutator = fn(&mut Project);

#[test]
fn invalid_numeric_parameters_name_the_field() {
    let base = uniform_project(Preset::Gyroid);
    let cases: Vec<(&str, Mutator)> = vec![
        ("size_mm", |project| project.specimen.size_mm[1] = 12.0),
        ("size_mm", |project| {
            project.specimen.size_mm = [0.0, 0.0, 0.0]
        }),
        ("size_mm", |project| {
            project.specimen.size_mm = [f64::NAN, f64::NAN, f64::NAN];
        }),
        ("thickness.target_mm", |project| {
            project.specimen.thickness.target_mm = 0.0;
        }),
        ("thickness.target_mm", |project| {
            project.specimen.thickness.target_mm = f64::INFINITY;
        }),
        ("thickness.tolerance_mm", |project| {
            project.specimen.thickness.tolerance_mm = -0.01;
        }),
        ("level", |project| project.specimen.level = f64::NAN),
        ("fit.tolerance_rel", |project| {
            project.specimen.fit.tolerance_rel = 0.0;
        }),
        ("fit.degree", |project| project.specimen.fit.degree = 0),
        ("fit.degree", |project| project.specimen.fit.degree = 6),
        ("export.stl_tolerance_mm", |project| {
            project.export.stl_tolerance_mm = -0.02;
        }),
        ("export.csv_sections", |project| {
            project.export.csv_sections.push(CsvSectionSetting::Metrics);
        }),
    ];
    for (expected_name, mutate) in cases {
        let mut project = base.clone();
        mutate(&mut project);
        let error = refusal(&project);
        match &error {
            PipelineError::InvalidParameter { name, .. } => assert_eq!(*name, expected_name),
            other => panic!("expected InvalidParameter({expected_name}), got {other:?}"),
        }
        assert!(error.to_string().contains(expected_name), "{error}");
        assert!(std::error::Error::source(&error).is_none());
    }
}

#[test]
fn invalid_cells_are_refused_before_size_or_geometry() {
    let mut project = uniform_project(Preset::Gyroid);
    project.specimen.cells = [0, 1, 1];
    assert!(matches!(
        refusal(&project),
        PipelineError::UnsupportedCells { cells: [0, 1, 1] }
    ));
}
