// SPDX-License-Identifier: Apache-2.0

//! Versioned `.tpms` RON project schema, migrations and atomic file I/O (D-039).
//!
//! The v1 layout follows guide section 41.4 and uses the product-scope names
//! from guide section 20. The project document is the design definition, not
//! derived geometry: sampled maps, meshes and reports are never stored here.
//! Files with a newer `version` load as [`LoadedProject::NewerVersion`] with
//! their original text intact so callers can keep them read-only.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use tpms_field::Preset;
use tpms_step::{CsvSection, StepSchema};

/// Version written to every `.tpms` project and the newest this build edits.
pub const PROJECT_VERSION: u32 = 1;

/// Project modelling mode (guide section 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelMode {
    /// One family and uniform parameters across a single cell.
    Uniform,
    /// One family with graded parameters.
    Gradient,
    /// Multiple region families and parameters.
    Heterogeneous,
}

/// Meaning of the thickness target (guide section 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThicknessMode {
    /// True normal wall thickness; production pending P2-04 (P2-00 spike passed 2026-01-02).
    TrueUniform,
    /// Nominal field-offset thickness; the only mode currently exportable.
    NominalFieldOffset,
}

/// Scale factor field applied to a graded parameter (guide section 20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Distribution {
    /// Linear ramp from `start` to `end`.
    Linear {
        /// Value at the start of the domain.
        start: f64,
        /// Value at the end of the domain.
        end: f64,
    },
    /// Radial ramp around `centre` with radius `radius` between `inner` and `outer`.
    Radial {
        /// Centre position along the parameter axis.
        centre: f64,
        /// Radius of the transition band.
        radius: f64,
        /// Value inside the inner radius.
        inner: f64,
        /// Value outside the outer radius.
        outer: f64,
    },
    /// Smoothstep ramp from `start` to `end` between `inner` and `outer`.
    Smoothstep {
        /// Value at the start of the domain.
        start: f64,
        /// Value at the end of the domain.
        end: f64,
        /// Inner transition bound.
        inner: f64,
        /// Outer transition bound.
        outer: f64,
    },
    /// Formula source string; stored as text, never as a session arena id.
    Formula {
        /// Phase-coordinate formula source.
        expr: String,
    },
}

/// Target physical wall thickness and tolerance (guide section 20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThicknessSpec {
    /// Target wall thickness in millimetres.
    pub target_mm: f64,
    /// Allowed thickness deviation in millimetres.
    pub tolerance_mm: f64,
    /// Interpretation of `target_mm`.
    pub mode: ThicknessMode,
}

/// Target relative density and tolerance (guide section 20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DensityTarget {
    /// Target relative density.
    pub relative: f64,
    /// Allowed relative-density deviation.
    pub tolerance: f64,
}

/// Parameter modified by a [`DistributionMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GradedParameter {
    /// Wall thickness.
    Thickness,
    /// Sheet centre level.
    Level,
    /// Relative density target.
    TargetDensity,
}

/// One distribution bound to a graded parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionMap {
    /// Parameter being varied.
    pub parameter: GradedParameter,
    /// Variation across the domain.
    pub distribution: Distribution,
    /// Whether the map applies per region rather than per cell.
    pub per_region: bool,
}

/// Inclusive-exclusive cell index bounds of a heterogeneous region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionGrid {
    /// First cell index on each axis.
    pub min: [u32; 3],
    /// One-past-last cell index on each axis.
    pub max: [u32; 3],
}

/// Formula parameter values stored on a region.
pub type Params = BTreeMap<String, f64>;

/// One heterogeneous region (guide section 20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    /// Surface family in this region.
    #[serde(with = "PresetDef")]
    pub family: Preset,
    /// Cell index bounds of this region.
    pub bounds: RegionGrid,
    /// Bound formula parameter values.
    pub parameters: Params,
    /// Optional target relative density.
    pub target_density: Option<DensityTarget>,
    /// Target wall thickness.
    pub thickness: ThicknessSpec,
}

/// Domain shape of a specimen (guide sections 29 and 41.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DomainShape {
    /// Rectangular box domain.
    Box,
}

/// Surface-fit settings stored in a specimen (guide section 41.4).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FitTolerance {
    /// Fit tolerance relative to the cell size.
    pub tolerance_rel: f64,
    /// B-spline degree.
    pub degree: u32,
}

/// Specimen definition of a project (guide sections 20 and 41.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Specimen {
    /// Domain shape.
    pub shape: DomainShape,
    /// Domain size along x, y and z in millimetres.
    pub size_mm: [f64; 3],
    /// Cell counts along x, y and z.
    pub cells: [u32; 3],
    /// Built-in surface family.
    #[serde(with = "PresetDef")]
    pub family: Preset,
    /// Sheet centre level `c`.
    pub level: f64,
    /// Target wall thickness and tolerance.
    pub thickness: ThicknessSpec,
    /// Optional target relative density.
    pub density: Option<DensityTarget>,
    /// Surface-fit settings.
    pub fit: FitTolerance,
}

/// Serialization helper for [`tpms_field::Preset`], which has no serde dependency.
#[derive(Debug, Serialize, Deserialize)]
#[serde(remote = "Preset")]
enum PresetDef {
    Gyroid,
    SchwarzP,
    SchwarzD,
    Neovius,
}

/// STEP schema setting in a project export section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportSchema {
    /// AP242 managed model based 3D engineering.
    #[serde(rename = "AP242")]
    Ap242,
    /// AP214 automotive design.
    #[serde(rename = "AP214")]
    Ap214,
}

impl ExportSchema {
    /// Converts to the STEP writer schema.
    pub const fn to_step_schema(self) -> StepSchema {
        match self {
            Self::Ap242 => StepSchema::Ap242,
            Self::Ap214 => StepSchema::Ap214,
        }
    }
}

/// CSV section selection stored in a project export section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CsvSectionSetting {
    /// Input parameters.
    Parameters,
    /// Measured metrics.
    Metrics,
    /// Pass/fail validation checks.
    Validation,
}

impl CsvSectionSetting {
    /// Converts to the CSV writer section.
    pub const fn to_csv_section(self) -> CsvSection {
        match self {
            Self::Parameters => CsvSection::Parameters,
            Self::Metrics => CsvSection::Metrics,
            Self::Validation => CsvSection::Validation,
        }
    }
}

/// Export settings stored in a project (guide section 41.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSettings {
    /// STEP schema.
    pub step_schema: ExportSchema,
    /// STL chordal tolerance in millimetres.
    pub stl_tolerance_mm: f64,
    /// CSV sections to emit.
    pub csv_sections: Vec<CsvSectionSetting>,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            step_schema: ExportSchema::Ap242,
            stl_tolerance_mm: tpms_step::DEFAULT_STL_TOLERANCE_MM,
            csv_sections: vec![
                CsvSectionSetting::Parameters,
                CsvSectionSetting::Metrics,
                CsvSectionSetting::Validation,
            ],
        }
    }
}

/// Informational summary of the last validation, never trusted as proof.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastReport {
    /// Maximum fitted-surface error divided by the cell size.
    pub fit_max_error_rel: f64,
    /// Whether the measured thickness met its target.
    pub thickness_ok: bool,
    /// Whether the achieved relative density met its target.
    pub density_ok: bool,
    /// Whether the B-rep topology and geometry validated.
    pub compound_valid: bool,
}

/// Execution backend preference recorded in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectBackend {
    /// Choose the available backend automatically.
    Auto,
    /// Use the CPU backend.
    Cpu,
    /// Prefer the local GPU backend.
    Gpu,
}

/// Complete `.tpms` v1 project document.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    /// Format version; always [`PROJECT_VERSION`] when saved by this build.
    pub version: u32,
    /// Modelling mode.
    pub mode: ModelMode,
    /// Specimen definition.
    pub specimen: Specimen,
    /// Parameter distributions.
    pub maps: Vec<DistributionMap>,
    /// Heterogeneous regions, empty in Uniform and Gradient modes.
    pub regions: Vec<Region>,
    /// Export preferences.
    pub export: ExportSettings,
    /// Optional informational summary of the last validation.
    pub last_report: Option<LastReport>,
    /// Backend preference.
    pub backend: ProjectBackend,
    /// Unknown top-level fields preserved across load and save.
    pub unknown_fields: BTreeMap<String, ron::Value>,
}

/// Result of reading a `.tpms` document.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadedProject {
    /// A version this build can edit, after any registered migrations.
    Editable(Project),
    /// A newer version kept read-only with its original text and a clear message.
    NewerVersion {
        /// Version declared by the file.
        version: u32,
        /// Original document text, preserved byte for byte.
        document: String,
        /// Human-readable explanation for the user.
        summary: String,
    },
}

/// Function transforming one project document from version `N` to `N+1`.
pub type MigrationFn = fn(&str) -> Result<String, ProjectError>;

/// Ordered registry of `migrate_vN_to_vN+1` steps.
#[derive(Debug, Default)]
pub struct MigrationRegistry {
    steps: BTreeMap<u32, MigrationFn>,
}

impl MigrationRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the step from `from_version` to `from_version + 1`.
    pub fn register(&mut self, from_version: u32, step: MigrationFn) -> Result<(), ProjectError> {
        if self.steps.contains_key(&from_version) {
            return Err(ProjectError::DuplicateMigration { from_version });
        }
        self.steps.insert(from_version, step);
        Ok(())
    }

    /// Runs one registered step per version gap, in ascending order.
    pub fn migrate_document(&self, text: &str, from: u32, to: u32) -> Result<String, ProjectError> {
        if from > to {
            return Err(ProjectError::InvalidMigrationRange { from, to });
        }
        let mut current = text.to_owned();
        for version in from..to {
            let Some(step) = self.steps.get(&version).copied() else {
                return Err(ProjectError::MissingMigration {
                    from: version,
                    to: version.saturating_add(1),
                });
            };
            current = step(&current)?;
        }
        Ok(current)
    }
}

/// Typed project loading, saving and migration failures.
#[derive(Debug)]
pub enum ProjectError {
    /// The RON text is malformed or does not match the supported schema.
    Malformed(ron::error::SpannedError),
    /// The document could not be serialized to RON.
    Serialize(ron::Error),
    /// A file read or write failed.
    Io {
        /// Short description of the attempted operation.
        action: &'static str,
        /// File involved.
        path: PathBuf,
        /// Underlying OS error.
        source: io::Error,
    },
    /// No migration is registered for a required version step.
    MissingMigration {
        /// Source version of the missing step.
        from: u32,
        /// Destination version of the missing step.
        to: u32,
    },
    /// A migration step was registered twice for the same source version.
    DuplicateMigration {
        /// Source version of the duplicate step.
        from_version: u32,
    },
    /// Migration range end precedes its start.
    InvalidMigrationRange {
        /// Requested start version.
        from: u32,
        /// Requested end version.
        to: u32,
    },
    /// A migration produced a document whose version is not [`PROJECT_VERSION`].
    VersionMismatch {
        /// Version required after migration.
        expected: u32,
        /// Version found in the migrated text.
        actual: u32,
    },
    /// An unknown field name is not a valid RON struct identifier.
    InvalidExtraFieldKey(String),
    /// The serializer did not produce the expected struct-shaped document.
    UnexpectedFormat,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(source) => write!(formatter, "malformed .tpms document: {source}"),
            Self::Serialize(source) => write!(formatter, "serialize .tpms document: {source}"),
            Self::Io {
                action,
                path,
                source,
            } => write!(formatter, "{action} {}: {source}", path.display()),
            Self::MissingMigration { from, to } => write!(
                formatter,
                "no migration registered from project version {from} to {to}"
            ),
            Self::DuplicateMigration { from_version } => write!(
                formatter,
                "project migration from version {from_version} is already registered"
            ),
            Self::InvalidMigrationRange { from, to } => {
                write!(formatter, "invalid project migration range {from}..{to}")
            }
            Self::VersionMismatch { expected, actual } => write!(
                formatter,
                "migrated project has version {actual}, expected {expected}"
            ),
            Self::InvalidExtraFieldKey(key) => {
                write!(
                    formatter,
                    "unknown project field `{key}` is not a RON identifier"
                )
            }
            Self::UnexpectedFormat => {
                formatter.write_str("project serializer produced unexpected RON layout")
            }
        }
    }
}

impl std::error::Error for ProjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Malformed(source) => Some(source),
            Self::Serialize(source) => Some(source),
            Self::Io { source, .. } => Some(source),
            Self::MissingMigration { .. }
            | Self::DuplicateMigration { .. }
            | Self::InvalidMigrationRange { .. }
            | Self::VersionMismatch { .. }
            | Self::InvalidExtraFieldKey(_)
            | Self::UnexpectedFormat => None,
        }
    }
}

#[derive(Deserialize)]
struct VersionProbe {
    version: u32,
}

#[derive(Serialize)]
struct ProjectKnown<'a> {
    version: u32,
    mode: &'a ModelMode,
    specimen: &'a Specimen,
    maps: &'a [DistributionMap],
    regions: &'a [Region],
    export: &'a ExportSettings,
    last_report: Option<&'a LastReport>,
    backend: &'a ProjectBackend,
}

#[derive(Default)]
struct PartialProject {
    version: Option<u32>,
    mode: Option<ModelMode>,
    specimen: Option<Specimen>,
    maps: Option<Vec<DistributionMap>>,
    regions: Option<Vec<Region>>,
    export: Option<ExportSettings>,
    last_report: Option<LastReport>,
    last_report_seen: bool,
    backend: Option<ProjectBackend>,
    unknown_fields: BTreeMap<String, ron::Value>,
}

fn set_field<'de, A, T>(slot: &mut Option<T>, key: &str, map: &mut A) -> Result<(), A::Error>
where
    A: MapAccess<'de>,
    T: Deserialize<'de>,
{
    if slot.is_some() {
        return Err(de::Error::custom(format!("duplicate field `{key}`")));
    }
    *slot = Some(map.next_value()?);
    Ok(())
}

impl PartialProject {
    fn read_field<'de, A>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error>
    where
        A: MapAccess<'de>,
    {
        match key {
            "version" => set_field(&mut self.version, key, map),
            "mode" => set_field(&mut self.mode, key, map),
            "specimen" => set_field(&mut self.specimen, key, map),
            "maps" => set_field(&mut self.maps, key, map),
            "regions" => set_field(&mut self.regions, key, map),
            "export" => set_field(&mut self.export, key, map),
            "last_report" => {
                if self.last_report_seen {
                    return Err(de::Error::custom("duplicate field `last_report`"));
                }
                self.last_report = map.next_value()?;
                self.last_report_seen = true;
                Ok(())
            }
            "backend" => set_field(&mut self.backend, key, map),
            _ => {
                let value = map.next_value::<ron::Value>()?;
                if self.unknown_fields.insert(key.to_owned(), value).is_some() {
                    return Err(de::Error::custom(format!("duplicate field `{key}`")));
                }
                Ok(())
            }
        }
    }

    fn finish<E: de::Error>(self) -> Result<Project, E> {
        Ok(Project {
            version: self.version.ok_or_else(|| E::missing_field("version"))?,
            mode: self.mode.ok_or_else(|| E::missing_field("mode"))?,
            specimen: self.specimen.ok_or_else(|| E::missing_field("specimen"))?,
            maps: self.maps.ok_or_else(|| E::missing_field("maps"))?,
            regions: self.regions.ok_or_else(|| E::missing_field("regions"))?,
            export: self.export.ok_or_else(|| E::missing_field("export"))?,
            last_report: if self.last_report_seen {
                self.last_report
            } else {
                return Err(E::missing_field("last_report"));
            },
            backend: self.backend.ok_or_else(|| E::missing_field("backend"))?,
            unknown_fields: self.unknown_fields,
        })
    }
}

const PROJECT_FIELDS: &[&str] = &[
    "version",
    "mode",
    "specimen",
    "maps",
    "regions",
    "export",
    "last_report",
    "backend",
];

impl<'de> Deserialize<'de> for Project {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ProjectVisitor;

        impl<'de> Visitor<'de> for ProjectVisitor {
            type Value = Project;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a .tpms project struct")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Project, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut partial = PartialProject::default();
                while let Some(key) = map.next_key::<String>()? {
                    partial.read_field(&key, &mut map)?;
                }
                partial.finish()
            }
        }

        deserializer.deserialize_struct("Project", PROJECT_FIELDS, ProjectVisitor)
    }
}

fn pretty_config() -> ron::ser::PrettyConfig {
    ron::ser::PrettyConfig::new()
        .new_line("\n")
        .struct_names(false)
}

fn valid_identifier(key: &str) -> bool {
    let mut characters = key.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn indent_following_lines(text: &str, spaces: usize) -> String {
    let mut output = String::with_capacity(text.len());
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            output.push('\n');
            for _ in 0..spaces {
                output.push(' ');
            }
        }
        output.push_str(line);
    }
    output
}

/// Loads a project document, returning [`LoadedProject::NewerVersion`] for
/// files written by a newer build instead of failing or downgrading them.
pub fn load_project(text: &str) -> Result<LoadedProject, ProjectError> {
    load_project_with_registry(text, &MigrationRegistry::new())
}

/// [`load_project`] with an explicit migration registry.
pub fn load_project_with_registry(
    text: &str,
    registry: &MigrationRegistry,
) -> Result<LoadedProject, ProjectError> {
    let probe: VersionProbe = ron::from_str(text).map_err(ProjectError::Malformed)?;
    if probe.version > PROJECT_VERSION {
        return Ok(LoadedProject::NewerVersion {
            version: probe.version,
            document: text.to_owned(),
            summary: format!(
                "project version {} is newer than supported version {PROJECT_VERSION}; opened read-only",
                probe.version
            ),
        });
    }
    let migrated = if probe.version < PROJECT_VERSION {
        registry.migrate_document(text, probe.version, PROJECT_VERSION)?
    } else {
        text.to_owned()
    };
    let project: Project = ron::from_str(&migrated).map_err(ProjectError::Malformed)?;
    if project.version != PROJECT_VERSION {
        return Err(ProjectError::VersionMismatch {
            expected: PROJECT_VERSION,
            actual: project.version,
        });
    }
    Ok(LoadedProject::Editable(project))
}

/// Serializes a v1 project to deterministic LF-terminated RON text.
pub fn save_project(project: &Project) -> Result<String, ProjectError> {
    let known = ProjectKnown {
        version: project.version,
        mode: &project.mode,
        specimen: &project.specimen,
        maps: &project.maps,
        regions: &project.regions,
        export: &project.export,
        last_report: project.last_report.as_ref(),
        backend: &project.backend,
    };
    let rendered =
        ron::ser::to_string_pretty(&known, pretty_config()).map_err(ProjectError::Serialize)?;
    let trimmed = rendered.trim_end();
    if project.unknown_fields.is_empty() {
        return Ok(format!("{trimmed}\n"));
    }
    let Some(base) = trimmed.strip_suffix(')') else {
        return Err(ProjectError::UnexpectedFormat);
    };
    let mut output = String::with_capacity(trimmed.len().saturating_add(128));
    output.push_str(base);
    if !base.ends_with('\n') {
        output.push('\n');
    }
    for (key, value) in &project.unknown_fields {
        if !valid_identifier(key) {
            return Err(ProjectError::InvalidExtraFieldKey(key.clone()));
        }
        let value_text =
            ron::ser::to_string_pretty(value, pretty_config()).map_err(ProjectError::Serialize)?;
        let value_text = indent_following_lines(value_text.trim_end(), 4);
        output.push_str("    ");
        output.push_str(key);
        output.push_str(": ");
        output.push_str(&value_text);
        output.push_str(",\n");
    }
    output.push_str(")\n");
    Ok(output)
}

fn temp_sibling(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().map_or_else(
        || String::from("project.tpms"),
        |n| n.to_string_lossy().into_owned(),
    );
    path.with_file_name(format!(".{name}.{}.{serial}.tmp", std::process::id()))
}

/// Saves a project atomically through a sibling temporary file and rename.
pub fn save_project_file(path: &Path, project: &Project) -> Result<(), ProjectError> {
    let text = save_project(project)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| ProjectError::Io {
            action: "create project directory for",
            path: path.to_path_buf(),
            source,
        })?;
    }
    let temporary = temp_sibling(path);
    if let Err(source) = fs::write(&temporary, text) {
        let _ = fs::remove_file(&temporary);
        return Err(ProjectError::Io {
            action: "write temporary project for",
            path: path.to_path_buf(),
            source,
        });
    }
    if let Err(source) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(ProjectError::Io {
            action: "write project",
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

/// Reads and parses a `.tpms` file.
pub fn load_project_file(path: &Path) -> Result<LoadedProject, ProjectError> {
    let text = fs::read_to_string(path).map_err(|source| ProjectError::Io {
        action: "read project",
        path: path.to_path_buf(),
        source,
    })?;
    load_project(&text)
}
