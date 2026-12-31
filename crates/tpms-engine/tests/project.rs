// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tpms_engine::{
    CsvSectionSetting, DensityTarget, Distribution, DistributionMap, DomainShape, ExportSchema,
    ExportSettings, FitTolerance, GradedParameter, LastReport, LoadedProject, MigrationRegistry,
    ModelMode, PROJECT_VERSION, Project, ProjectBackend, ProjectError, Region, RegionGrid,
    Specimen, ThicknessMode, ThicknessSpec, load_project, load_project_file,
    load_project_with_registry, save_project, save_project_file,
};
use tpms_field::Preset;

fn golden_text() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/project_v1.tpms");
    fs::read_to_string(&path).expect("read golden project")
}

fn golden_project() -> Project {
    Project {
        version: PROJECT_VERSION,
        mode: ModelMode::Gradient,
        specimen: Specimen {
            shape: DomainShape::Box,
            size_mm: [50.0, 50.0, 50.0],
            cells: [5, 5, 5],
            family: Preset::Gyroid,
            level: 0.0,
            thickness: ThicknessSpec {
                target_mm: 0.3,
                tolerance_mm: 0.02,
                mode: ThicknessMode::TrueUniform,
            },
            density: Some(DensityTarget {
                relative: 0.30,
                tolerance: 0.01,
            }),
            fit: FitTolerance {
                tolerance_rel: 0.001,
                degree: 3,
            },
        },
        maps: vec![DistributionMap {
            parameter: GradedParameter::TargetDensity,
            distribution: Distribution::Linear {
                start: 0.25,
                end: 0.35,
            },
            per_region: false,
        }],
        regions: Vec::new(),
        export: ExportSettings {
            step_schema: ExportSchema::Ap242,
            stl_tolerance_mm: 0.01,
            csv_sections: vec![
                CsvSectionSetting::Parameters,
                CsvSectionSetting::Metrics,
                CsvSectionSetting::Validation,
            ],
        },
        last_report: Some(LastReport {
            fit_max_error_rel: 0.0004,
            thickness_ok: true,
            density_ok: true,
            compound_valid: true,
        }),
        backend: ProjectBackend::Auto,
        unknown_fields: BTreeMap::new(),
    }
}

fn uniform_project() -> Project {
    let mut project = golden_project();
    project.mode = ModelMode::Uniform;
    project.specimen.size_mm = [10.0, 10.0, 10.0];
    project.specimen.cells = [1, 1, 1];
    project.specimen.family = Preset::SchwarzP;
    project.specimen.thickness = ThicknessSpec {
        target_mm: 1.0,
        tolerance_mm: 0.05,
        mode: ThicknessMode::NominalFieldOffset,
    };
    project.specimen.density = None;
    project.maps.clear();
    project.export.stl_tolerance_mm = 0.02;
    project.last_report = None;
    project
}

#[test]
fn golden_v1_loads_to_expected_project_and_is_exact_save_output() {
    let text = golden_text();
    assert!(text.ends_with(")\n"), "golden must be LF-terminated");
    assert!(!text.contains('\r'));
    let loaded = load_project(&text).expect("load golden");
    let LoadedProject::Editable(project) = loaded else {
        panic!("golden v1 must be editable");
    };
    assert_eq!(project, golden_project());
    assert_eq!(save_project(&project).expect("save golden"), text);
}

#[test]
fn editable_project_round_trips_and_resaves_byte_identically() {
    let mut project = golden_project();
    project.mode = ModelMode::Heterogeneous;
    project.unknown_fields.clear();
    project.specimen.family = Preset::SchwarzD;
    project.maps = vec![
        DistributionMap {
            parameter: GradedParameter::Thickness,
            distribution: Distribution::Radial {
                centre: 0.5,
                radius: 0.25,
                inner: 0.3,
                outer: 0.9,
            },
            per_region: true,
        },
        DistributionMap {
            parameter: GradedParameter::Level,
            distribution: Distribution::Smoothstep {
                start: 0.0,
                end: 1.0,
                inner: 0.2,
                outer: 0.8,
            },
            per_region: false,
        },
        DistributionMap {
            parameter: GradedParameter::TargetDensity,
            distribution: Distribution::Formula {
                expr: String::from("0.3 + 0.05 * sin(x)"),
            },
            per_region: false,
        },
    ];
    project.regions = vec![Region {
        family: Preset::Neovius,
        bounds: RegionGrid {
            min: [0, 0, 0],
            max: [2, 1, 1],
        },
        parameters: BTreeMap::from([(String::from("amplitude"), 0.4)]),
        target_density: None,
        thickness: ThicknessSpec {
            target_mm: 0.2,
            tolerance_mm: 0.01,
            mode: ThicknessMode::NominalFieldOffset,
        },
    }];
    project.export.step_schema = ExportSchema::Ap214;
    project.export.csv_sections =
        vec![CsvSectionSetting::Validation, CsvSectionSetting::Parameters];
    project.backend = ProjectBackend::Gpu;

    let first = save_project(&project).expect("save");
    assert!(first.contains("mode: Heterogeneous"));
    assert!(first.contains("family: SchwarzD"));
    assert!(first.contains("family: Neovius"));
    assert!(first.contains("distribution: Radial("));
    assert!(first.contains("distribution: Smoothstep("));
    assert!(first.contains("distribution: Formula("));
    assert!(first.contains("step_schema: AP214"));
    assert!(first.contains("backend: Gpu"));
    let LoadedProject::Editable(loaded) = load_project(&first).expect("load") else {
        panic!("v1 must load editable");
    };
    assert_eq!(loaded, project);
    let second = save_project(&loaded).expect("resave");
    assert_eq!(second, first);
}

#[test]
fn unknown_optional_fields_survive_load_and_save() {
    let golden = golden_text();
    let extra = "    future_flag: true,\n    plugin_state: Some((version: 2, tag: \"phase3\")),\n";
    let with_extra = golden.replacen(")\n", &format!("{extra})\n"), 1);
    assert_ne!(with_extra, golden);
    let LoadedProject::Editable(project) = load_project(&with_extra).expect("load with extras")
    else {
        panic!("v1 must load editable");
    };
    assert_eq!(project.unknown_fields.len(), 2);
    assert_eq!(
        project.unknown_fields.get("future_flag"),
        Some(&ron::Value::Bool(true))
    );
    assert!(project.unknown_fields.contains_key("plugin_state"));
    let saved = save_project(&project).expect("save with extras");
    assert!(saved.contains("    future_flag: true,\n"), "{saved}");
    assert!(saved.contains("    plugin_state: Some("), "{saved}");
    assert!(saved.ends_with(")\n"));
    let LoadedProject::Editable(reloaded) = load_project(&saved).expect("reload") else {
        panic!("v1 must load editable");
    };
    assert_eq!(reloaded, project);
    assert_eq!(save_project(&reloaded).expect("resave"), saved);
    assert!(saved.starts_with('('));
}

#[test]
fn unknown_field_with_invalid_identifier_is_rejected_on_save() {
    let mut project = uniform_project();
    project
        .unknown_fields
        .insert(String::from("bad-key"), ron::Value::Bool(true));
    let error = save_project(&project).expect_err("invalid identifier");
    assert!(matches!(error, ProjectError::InvalidExtraFieldKey(key) if key == "bad-key"));
}

#[test]
fn newer_version_is_returned_read_only_and_never_parsed() {
    let golden = golden_text();
    let newer = golden.replacen("version: 1", "version: 2", 1);
    let LoadedProject::NewerVersion {
        version,
        document,
        summary,
    } = load_project(&newer).expect("newer version")
    else {
        panic!("version 2 must load as NewerVersion");
    };
    assert_eq!(version, 2);
    assert_eq!(document, newer);
    assert!(summary.contains("version 2"), "{summary}");
    assert!(
        summary.contains("newer than supported version 1"),
        "{summary}"
    );
    assert!(summary.contains("read-only"), "{summary}");

    let minimal = "(version: 7, completely: Different, schema: 42)";
    let LoadedProject::NewerVersion {
        version,
        document,
        summary,
    } = load_project(minimal).expect("minimal newer version")
    else {
        panic!("version 7 must load as NewerVersion");
    };
    assert_eq!(version, 7);
    assert_eq!(document, minimal);
    assert!(summary.contains("version 7"), "{summary}");
}

#[test]
fn malformed_or_incomplete_ron_is_a_typed_error() {
    assert!(matches!(
        load_project("not ron"),
        Err(ProjectError::Malformed(_))
    ));
    assert!(matches!(
        load_project("(mode: Uniform, backend: Auto)"),
        Err(ProjectError::Malformed(_))
    ));
    let missing_export = golden_text().replace(
        "    export: (\n        step_schema: AP242,\n        stl_tolerance_mm: 0.01,\n        csv_sections: [\n            Parameters,\n            Metrics,\n            Validation,\n        ],\n    ),\n",
        "",
    );
    assert!(matches!(
        load_project(&missing_export),
        Err(ProjectError::Malformed(_))
    ));
    let unknown_family = golden_text().replace("family: Gyroid", "family: Iwp");
    assert!(matches!(
        load_project(&unknown_family),
        Err(ProjectError::Malformed(_))
    ));
    let duplicate = golden_text().replacen(
        "    backend: Auto,\n",
        "    backend: Auto,\n    backend: Auto,\n",
        1,
    );
    assert!(matches!(
        load_project(&duplicate),
        Err(ProjectError::Malformed(_))
    ));
}

fn migration_0_to_1(text: &str) -> Result<String, ProjectError> {
    if !text.contains("legacy_v0: true,") {
        return Err(ProjectError::UnexpectedFormat);
    }
    Ok(text
        .replacen("version: 0,", "version: 1,", 1)
        .replacen("    legacy_v0: true,\n", "", 1))
}

fn migration_1_to_2(text: &str) -> Result<String, ProjectError> {
    if !text.contains("version: 1,") {
        return Err(ProjectError::UnexpectedFormat);
    }
    Ok(text.replacen("version: 1,", "version: 2, // step_b", 1))
}

fn migration_wrong_version(text: &str) -> Result<String, ProjectError> {
    if !text.contains("version: 0,") {
        return Err(ProjectError::UnexpectedFormat);
    }
    Ok(text.replacen("version: 0,", "version: 2,", 1))
}

fn legacy_v0_text() -> String {
    golden_text()
        .replacen("version: 1,", "version: 0,", 1)
        .replacen(
            "    backend: Auto,\n",
            "    backend: Auto,\n    legacy_v0: true,\n",
            1,
        )
}

#[test]
fn migration_registry_runs_one_step_per_gap_in_order() {
    let legacy = legacy_v0_text();
    let mut registry = MigrationRegistry::new();
    registry
        .register(0, migration_0_to_1)
        .expect("register 0->1");
    registry
        .register(1, migration_1_to_2)
        .expect("register 1->2");
    let migrated = registry.migrate_document(&legacy, 0, 2).expect("migrate");
    assert!(migrated.contains("version: 2, // step_b"), "{migrated}");
    assert!(!migrated.contains("legacy_v0"));
    assert_eq!(
        registry
            .migrate_document("no-op", 2, 2)
            .expect("same version"),
        "no-op"
    );
}

#[test]
fn migration_registry_refuses_gaps_duplicates_and_bad_ranges() {
    let legacy = legacy_v0_text();
    let mut registry = MigrationRegistry::new();
    registry
        .register(1, migration_1_to_2)
        .expect("register 1->2");
    let error = registry.migrate_document(&legacy, 0, 3).expect_err("gap");
    assert!(matches!(
        error,
        ProjectError::MissingMigration { from: 0, to: 1 }
    ));
    registry
        .register(0, migration_0_to_1)
        .expect("register 0->1");
    let duplicate = registry
        .register(0, migration_0_to_1)
        .expect_err("duplicate");
    assert!(matches!(
        duplicate,
        ProjectError::DuplicateMigration { from_version: 0 }
    ));
    let reversed = registry.migrate_document(&legacy, 2, 1).expect_err("range");
    assert!(matches!(
        reversed,
        ProjectError::InvalidMigrationRange { from: 2, to: 1 }
    ));
    let gap = registry
        .migrate_document(&legacy, 0, 3)
        .expect_err("gap at 2");
    assert!(matches!(
        gap,
        ProjectError::MissingMigration { from: 2, to: 3 }
    ));
}

#[test]
fn load_applies_registered_migrations_to_v1_and_checks_result() {
    let legacy = legacy_v0_text();
    let no_migrations = load_project_with_registry(&legacy, &MigrationRegistry::new())
        .expect_err("missing migration");
    assert!(matches!(
        no_migrations,
        ProjectError::MissingMigration { from: 0, to: 1 }
    ));
    let mut registry = MigrationRegistry::new();
    registry
        .register(0, migration_0_to_1)
        .expect("register 0->1");
    let LoadedProject::Editable(project) =
        load_project_with_registry(&legacy, &registry).expect("migrated project")
    else {
        panic!("migrated document must be editable");
    };
    assert_eq!(project, golden_project());
    assert_eq!(project.version, PROJECT_VERSION);

    let mut wrong = MigrationRegistry::new();
    wrong
        .register(0, migration_wrong_version)
        .expect("register wrong version");
    let mismatch = load_project_with_registry(&legacy, &wrong).expect_err("version mismatch");
    assert!(matches!(
        mismatch,
        ProjectError::VersionMismatch {
            expected: 1,
            actual: 2
        }
    ));
}

static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let serial = TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "tpms-engine-{label}-{}-{serial}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn project_files_save_atomically_and_load_back() {
    let dir = TempDir::new("project-files");
    let path = dir.path.join("nested").join("specimen.tpms");
    let project = uniform_project();
    save_project_file(&path, &project).expect("save file");
    assert!(path.is_file());
    let LoadedProject::Editable(loaded) = load_project_file(&path).expect("load file") else {
        panic!("v1 file must be editable");
    };
    assert_eq!(loaded, project);
    let mut entries = fs::read_dir(path.parent().expect("parent"))
        .expect("list files")
        .map(|entry| entry.expect("entry").file_name())
        .collect::<Vec<_>>();
    entries.sort();
    assert_eq!(entries, vec![std::ffi::OsString::from("specimen.tpms")]);

    let mut overwritten = project.clone();
    overwritten.specimen.level = 0.25;
    save_project_file(&path, &overwritten).expect("overwrite file");
    let LoadedProject::Editable(loaded) = load_project_file(&path).expect("reload") else {
        panic!("v1 file must be editable");
    };
    assert_eq!(loaded, overwritten);
    let mut entries = fs::read_dir(path.parent().expect("parent"))
        .expect("list files")
        .map(|entry| entry.expect("entry").file_name())
        .collect::<Vec<_>>();
    entries.sort();
    assert_eq!(entries, vec![std::ffi::OsString::from("specimen.tpms")]);
    assert_eq!(
        fs::read_to_string(&path).expect("read saved text"),
        save_project(&overwritten).expect("save text")
    );
}

#[test]
fn loading_missing_or_golden_files_is_typed_and_exact() {
    let dir = TempDir::new("missing");
    let missing = dir.path.join("absent.tpms");
    let error = load_project_file(&missing).expect_err("missing file");
    assert!(matches!(
        error,
        ProjectError::Io {
            action: "read project",
            ..
        }
    ));
    let golden_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/project_v1.tpms");
    let LoadedProject::Editable(project) =
        load_project_file(&golden_path).expect("load golden file")
    else {
        panic!("golden must be editable");
    };
    assert_eq!(project, golden_project());
}

#[test]
fn project_error_display_includes_action_and_path() {
    let error = ProjectError::Io {
        action: "read project",
        path: PathBuf::from("missing.tpms"),
        source: std::io::Error::new(std::io::ErrorKind::NotFound, "not found"),
    };
    let rendered = error.to_string();
    assert!(rendered.contains("read project"), "{rendered}");
    assert!(rendered.contains("missing.tpms"), "{rendered}");
    assert!(std::error::Error::source(&error).is_some());
    let missing = ProjectError::MissingMigration { from: 0, to: 1 };
    assert!(missing.to_string().contains("from project version 0 to 1"));
    assert!(std::error::Error::source(&missing).is_none());
}
