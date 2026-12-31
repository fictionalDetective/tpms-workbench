// SPDX-License-Identifier: Apache-2.0

//! Project session, export dialog and recovery support (D-039, guide 29.7/29.8).
//!
//! The application keeps one [`ProjectSession`]: the current `Project`, its file path,
//! a dirty flag and the read-only marker for `.tpms` files written by a newer build.
//! The export dialog edits the project's export preferences, runs the `tpms-engine`
//! physical-cell pipeline on a worker thread and writes the selected artifact (and the
//! optional `.tpms` archive) atomically. The raymarched preview is never exported.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use directories::ProjectDirs;
use eframe::egui;
use serde::{Deserialize, Serialize};
use tpms_engine::pipeline::ERROR_LIMIT_FORMULA;
use tpms_engine::{
    CsvSectionSetting, DomainShape, ExportReport, ExportSchema, ExportSettings, FitTolerance,
    LastReport, LoadedProject, ModelMode, PROJECT_VERSION, Preset, Project, ProjectBackend,
    Specimen, ThicknessMode, ThicknessSpec, load_project, load_project_file, run_export,
    save_project, save_project_file,
};
use tpms_render::{PreviewParams, PreviewPreset};

use crate::preview::PreviewUi;
use crate::settings::RecentEntry;
use crate::theme;

/// Maximum number of recent projects remembered in the settings file.
pub(crate) const MAX_RECENT: usize = 8;
/// How often a dirty project is autosaved to the recovery file while the app runs.
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);
/// Recovery file name under the application data directory.
const RECOVERY_FILE: &str = "recovery.tpms";
/// Sidecar recording where the recovered project came from.
const RECOVERY_META_FILE: &str = "recovery.meta.json";

/// Human-readable modelling-mode label.
pub(crate) const fn mode_label(mode: ModelMode) -> &'static str {
    match mode {
        ModelMode::Uniform => "Uniform",
        ModelMode::Gradient => "Gradient",
        ModelMode::Heterogeneous => "Heterogeneous",
    }
}

/// Human-readable STEP schema label.
pub(crate) const fn schema_label(schema: ExportSchema) -> &'static str {
    match schema {
        ExportSchema::Ap242 => "AP242",
        ExportSchema::Ap214 => "AP214",
    }
}

/// Human-readable CSV section label.
pub(crate) const fn section_label(section: CsvSectionSetting) -> &'static str {
    match section {
        CsvSectionSetting::Parameters => "Parameters",
        CsvSectionSetting::Metrics => "Metrics",
        CsvSectionSetting::Validation => "Validation",
    }
}

/// Canonical rank of a CSV section (Parameters, Metrics, Validation).
const fn section_rank(section: CsvSectionSetting) -> u8 {
    match section {
        CsvSectionSetting::Parameters => 0,
        CsvSectionSetting::Metrics => 1,
        CsvSectionSetting::Validation => 2,
    }
}

/// Adds or removes `section` while keeping the canonical order and no duplicates.
pub(crate) fn set_csv_section(
    sections: &mut Vec<CsvSectionSetting>,
    section: CsvSectionSetting,
    enabled: bool,
) {
    sections.retain(|current| *current != section);
    if enabled {
        sections.push(section);
    }
    sections.sort_by_key(|current| section_rank(*current));
    sections.dedup();
}

/// Short specimen summary shown in recent-project entries and recovery offers.
pub(crate) fn specimen_summary(specimen: &Specimen) -> String {
    format!(
        "{} {:.1} mm cell, {}x{}x{} cells, {:.2} mm target",
        specimen.family.name(),
        specimen.size_mm[0],
        specimen.cells[0],
        specimen.cells[1],
        specimen.cells[2],
        specimen.thickness.target_mm
    )
}

/// A fresh default project: one uniform Gyroid cell with nominal field-offset thickness.
pub(crate) fn default_project() -> Project {
    Project {
        version: PROJECT_VERSION,
        mode: ModelMode::Uniform,
        specimen: Specimen {
            shape: DomainShape::Box,
            size_mm: [10.0, 10.0, 10.0],
            cells: [1, 1, 1],
            family: Preset::Gyroid,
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
        export: ExportSettings::default(),
        last_report: None,
        backend: ProjectBackend::Auto,
        unknown_fields: BTreeMap::new(),
    }
}

/// Description of a newer-version project opened read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadOnlyProject {
    pub(crate) version: u32,
    pub(crate) summary: String,
}

/// What [`ProjectSession::open`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpenOutcome {
    /// An editable project replaced the session.
    Editable,
    /// A newer-version project opened read-only; the summary is shown to the user.
    ReadOnly(String),
}

/// The current project plus its file, dirty flag and read-only state.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProjectSession {
    pub(crate) project: Project,
    pub(crate) path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) read_only: Option<ReadOnlyProject>,
}

impl ProjectSession {
    /// A new unsaved default project.
    pub(crate) fn new() -> Self {
        Self {
            project: default_project(),
            path: None,
            dirty: false,
            read_only: None,
        }
    }

    /// Whether a newer-version project is open read-only.
    pub(crate) fn is_read_only(&self) -> bool {
        self.read_only.is_some()
    }

    /// File name shown in menus and the status bar.
    pub(crate) fn display_name(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || String::from("Untitled"),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// Status-bar text: project name, modified marker and read-only marker.
    pub(crate) fn status_text(&self) -> String {
        if let Some(read_only) = &self.read_only {
            return format!(
                "{} (read-only, version {})",
                self.display_name(),
                read_only.version
            );
        }
        if self.dirty {
            format!("{} (modified)", self.display_name())
        } else {
            self.display_name()
        }
    }

    /// Replace the session content.
    pub(crate) fn load(&mut self, project: Project, path: Option<PathBuf>, dirty: bool) {
        self.project = project;
        self.path = path;
        self.dirty = dirty;
        self.read_only = None;
    }

    /// Mark the current project modified; ignored while read-only.
    pub(crate) fn note_edit(&mut self) {
        if self.read_only.is_none() {
            self.dirty = true;
        }
    }

    /// Open `path`. On failure the current session is left untouched.
    pub(crate) fn open(&mut self, path: &Path) -> Result<OpenOutcome, String> {
        if path.as_os_str().is_empty() {
            return Err(String::from("Enter a project file path to open."));
        }
        let loaded = load_project_file(path)
            .map_err(|err| format!("Could not open {}: {err}", path.display()))?;
        match loaded {
            LoadedProject::Editable(project) => {
                self.load(project, Some(path.to_path_buf()), false);
                Ok(OpenOutcome::Editable)
            }
            LoadedProject::NewerVersion {
                version, summary, ..
            } => {
                self.path = Some(path.to_path_buf());
                self.dirty = false;
                self.read_only = Some(ReadOnlyProject {
                    version,
                    summary: summary.clone(),
                });
                Ok(OpenOutcome::ReadOnly(summary))
            }
        }
    }

    /// Save to the current path, or report that Save As is needed.
    pub(crate) fn save(&mut self) -> Result<PathBuf, String> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| String::from("This project has no file path yet; use Save As..."))?;
        self.save_as(&path)
    }

    /// Save to `path` (adding `.tpms` when the path has no extension).
    pub(crate) fn save_as(&mut self, path: &Path) -> Result<PathBuf, String> {
        if let Some(read_only) = &self.read_only {
            return Err(format!(
                "This project was written by a newer version ({}) and is read-only; this build cannot save or overwrite it.",
                read_only.version
            ));
        }
        if path.as_os_str().is_empty() {
            return Err(String::from("Enter a project file path before saving."));
        }
        let target = with_extension(path, "tpms");
        save_project_file(&target, &self.project)
            .map_err(|err| format!("Could not save {}: {err}", target.display()))?;
        self.path = Some(target.clone());
        self.dirty = false;
        Ok(target)
    }
}

/// Add `extension` when `path` has no extension.
pub(crate) fn with_extension(path: &Path, extension: &str) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }
    if path.extension().is_some() {
        path.to_path_buf()
    } else {
        path.with_extension(extension)
    }
}

/// Preview family for a project family.
pub(crate) const fn preview_preset(family: Preset) -> PreviewPreset {
    match family {
        Preset::Gyroid => PreviewPreset::Gyroid,
        Preset::SchwarzP => PreviewPreset::SchwarzP,
        Preset::SchwarzD => PreviewPreset::SchwarzD,
        Preset::Neovius => PreviewPreset::Neovius,
    }
}

/// Project family for a preview family.
#[cfg(test)]
pub(crate) const fn family_from_preview(preset: PreviewPreset) -> Preset {
    match preset {
        PreviewPreset::Gyroid => Preset::Gyroid,
        PreviewPreset::SchwarzP => Preset::SchwarzP,
        PreviewPreset::SchwarzD => Preset::SchwarzD,
        PreviewPreset::Neovius => Preset::Neovius,
    }
}

/// Convert an `f64` to `f32` without a truncating cast lint.
fn to_f32(value: f64) -> f32 {
    value
        .to_string()
        .parse::<f32>()
        .ok()
        .filter(|converted| converted.is_finite())
        .unwrap_or(0.0)
}

/// Nominal field-offset half-thickness `t = target_mm * pi / L` (D-039).
pub(crate) fn thickness_offset(target_mm: f64, cell_size_mm: f64) -> f64 {
    if cell_size_mm > 0.0 && cell_size_mm.is_finite() && target_mm.is_finite() {
        target_mm * PI / cell_size_mm
    } else {
        0.0
    }
}

/// Push the project specimen into the preview parameters, keeping camera and debug state.
pub(crate) fn sync_preview(specimen: &Specimen, params: &mut PreviewParams) {
    let cell_size = specimen.size_mm[0];
    params.preset = preview_preset(specimen.family);
    params.level = to_f32(specimen.level);
    params.cell_size_mm = to_f32(cell_size).max(0.001);
    params.thickness_offset =
        to_f32(thickness_offset(specimen.thickness.target_mm, cell_size)).max(0.0);
}

/// Export artifact selected in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    /// STEP B-spline solid.
    Step,
    /// Binary STL mesh in millimetres.
    Stl,
    /// Versioned CSV report.
    Csv,
}

impl ExportFormat {
    /// Every format in dialog order.
    pub(crate) const ALL: [Self; 3] = [Self::Step, Self::Stl, Self::Csv];

    /// Combo entry.
    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Step => "STEP (B-spline solid)",
            Self::Stl => "STL (binary, mm)",
            Self::Csv => "CSV (metrics report)",
        }
    }

    /// Default file extension.
    pub(crate) const fn extension(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Stl => "stl",
            Self::Csv => "csv",
        }
    }
}

/// Swap the file extension when the dialog changes format and the path had the old one.
pub(crate) fn swap_extension_on_format_change(
    path: &str,
    old: ExportFormat,
    new: ExportFormat,
) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let candidate = Path::new(trimmed);
    let matches_old = candidate
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(old.extension()));
    if matches_old {
        candidate
            .with_extension(new.extension())
            .display()
            .to_string()
    } else {
        trimmed.to_owned()
    }
}

/// Archive path for a requested project archive: same stem as the output, `.tpms`.
pub(crate) fn archive_path_for(output: &Path) -> PathBuf {
    output.with_extension("tpms")
}

/// Default output path in the project's directory (or the current directory).
pub(crate) fn default_export_path(session: &ProjectSession, format: ExportFormat) -> String {
    let (directory, stem) = match session.path.as_deref() {
        Some(path) => (
            path.parent().map_or_default(Path::to_path_buf),
            path.file_stem().map_or_else(
                || String::from("cell"),
                |stem| stem.to_string_lossy().into_owned(),
            ),
        ),
        None => (
            std::env::current_dir().unwrap_or_default(),
            session
                .project
                .specimen
                .family
                .name()
                .to_lowercase()
                .replace(' ', "-"),
        ),
    };
    let file_name = format!("{stem}.{}", format.extension());
    if directory.as_os_str().is_empty() {
        file_name
    } else {
        directory.join(file_name).display().to_string()
    }
}

/// Default `.tpms` path proposed by the Save As prompt.
pub(crate) fn default_project_path(session: &ProjectSession) -> String {
    if let Some(path) = &session.path {
        return path.display().to_string();
    }
    std::env::current_dir()
        .unwrap_or_default()
        .join("untitled.tpms")
        .display()
        .to_string()
}

/// Reject export requests that cannot run before a worker is spawned.
pub(crate) fn preflight_export(project: &Project, raw_path: &str) -> Result<PathBuf, String> {
    if raw_path.trim().is_empty() {
        return Err(String::from("Choose an output file path before exporting."));
    }
    if project.specimen.thickness.mode == ThicknessMode::TrueUniform {
        return Err(String::from(
            "True uniform thickness is pending P2-00 and cannot be exported; switch the project to nominal field offset.",
        ));
    }
    match project.specimen.family {
        Preset::Gyroid | Preset::SchwarzP => {}
        Preset::SchwarzD => {
            return Err(String::from(
                "Schwarz D export is unsupported until the sheet split geometry blocker is resolved.",
            ));
        }
        Preset::Neovius => {
            return Err(String::from(
                "Neovius export is unsupported in the Phase 1 pipeline.",
            ));
        }
    }
    if project.mode != ModelMode::Uniform {
        return Err(format!(
            "{} mode is not supported by the single-cell export pipeline; only Uniform projects can be exported in Phase 1.",
            mode_label(project.mode)
        ));
    }
    if project.specimen.cells != [1, 1, 1] {
        return Err(format!(
            "Cell counts {:?} are not supported; the pipeline exports one uniform cell.",
            project.specimen.cells
        ));
    }
    let [x, y, z] = project.specimen.size_mm;
    let tolerance = 1e-9 * x.abs().max(1.0);
    if !(x.is_finite() && y.is_finite() && z.is_finite())
        || x <= 0.0
        || y <= 0.0
        || z <= 0.0
        || (x - y).abs() > tolerance
        || (x - z).abs() > tolerance
    {
        return Err(String::from(
            "The single-cell pipeline needs a finite cubic cell size such as (10, 10, 10) mm.",
        ));
    }
    Ok(PathBuf::from(raw_path.trim()))
}

/// Validate a dialog request against the session state, including read-only refusal.
pub(crate) fn validate_export(
    session: &ProjectSession,
    format: ExportFormat,
    raw_path: &str,
) -> Result<PathBuf, String> {
    if let Some(read_only) = &session.read_only {
        return Err(format!(
            "This project was written by a newer version ({}) and is read-only; Export is refused.",
            read_only.version
        ));
    }
    let path = preflight_export(&session.project, raw_path)?;
    Ok(with_extension(&path, format.extension()))
}

/// One file written by an export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WrittenFile {
    pub(crate) path: PathBuf,
    pub(crate) bytes: usize,
}

/// Summary of one successful worker export.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExportSuccess {
    pub(crate) report: ExportReport,
    pub(crate) written: Vec<WrittenFile>,
    pub(crate) archive: Option<WrittenFile>,
    pub(crate) last_report: LastReport,
}

/// Worker outcome sent back over the channel.
pub(crate) type ExportOutcome = Result<ExportSuccess, String>;

/// Everything the export worker needs, owned so it can move to the thread.
struct ExportJob {
    project: Project,
    format: ExportFormat,
    output: PathBuf,
    save_archive: bool,
}

fn temp_sibling(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().map_or_else(
        || String::from("export"),
        |name| name.to_string_lossy().into_owned(),
    );
    path.with_file_name(format!(".{name}.{}.{serial}.tmp", std::process::id()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temporary = temp_sibling(path);
    if let Err(err) = fs::write(&temporary, bytes) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    Ok(())
}

/// Write every file through sibling temps first, then rename; on failure no target is left.
pub(crate) fn write_files_atomically(
    files: &[(PathBuf, Vec<u8>)],
) -> Result<Vec<WrittenFile>, String> {
    if files.is_empty() {
        return Err(String::from("no export files were selected"));
    }
    let mut staged: Vec<(PathBuf, PathBuf, usize)> = Vec::with_capacity(files.len());
    for (target, bytes) in files {
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
            && let Err(err) = fs::create_dir_all(parent)
        {
            cleanup_temps(&staged);
            return Err(format!("create directory for {}: {err}", target.display()));
        }
        let temporary = temp_sibling(target);
        if let Err(err) = fs::write(&temporary, bytes) {
            let _ = fs::remove_file(&temporary);
            cleanup_temps(&staged);
            return Err(format!(
                "write temporary file for {}: {err}",
                target.display()
            ));
        }
        staged.push((temporary, target.clone(), bytes.len()));
    }
    let mut written: Vec<WrittenFile> = Vec::with_capacity(staged.len());
    for index in 0..staged.len() {
        let Some((temporary, target, len)) = staged.get(index) else {
            continue;
        };
        if let Err(err) = fs::rename(temporary, target) {
            for (remaining, _, _) in staged.iter().skip(index) {
                let _ = fs::remove_file(remaining);
            }
            for already in &written {
                let _ = fs::remove_file(&already.path);
            }
            return Err(format!("replace {}: {err}", target.display()));
        }
        written.push(WrittenFile {
            path: target.clone(),
            bytes: *len,
        });
    }
    Ok(written)
}

fn cleanup_temps(staged: &[(PathBuf, PathBuf, usize)]) {
    for (temporary, _, _) in staged {
        let _ = fs::remove_file(temporary);
    }
}

/// Informational summary of the export written into the project archive.
pub(crate) fn last_report_from(project: &Project, report: &ExportReport) -> LastReport {
    let thickness = &project.specimen.thickness;
    let thickness_ok = report.thickness.min_mm >= thickness.target_mm - thickness.tolerance_mm
        && report.thickness.max_mm <= thickness.target_mm + thickness.tolerance_mm;
    let density_ok = match &project.specimen.density {
        None => true,
        Some(target) => {
            (report.tessellation.relative_density - target.relative).abs() <= target.tolerance
        }
    };
    let compound_valid =
        report.topology.shells > 0 && report.tessellation.shell_count == report.topology.shells;
    LastReport {
        fit_max_error_rel: report.fit.max_error_rel,
        thickness_ok,
        density_ok,
        compound_valid,
    }
}

fn run_export_job(job: &ExportJob) -> ExportOutcome {
    let bundle = run_export(&job.project).map_err(|err| format!("Export failed: {err}"))?;
    let report = bundle.report;
    let last_report = last_report_from(&job.project, &report);
    let bytes = match job.format {
        ExportFormat::Step => bundle.step_text.into_bytes(),
        ExportFormat::Stl => bundle.stl_bytes,
        ExportFormat::Csv => bundle.csv_text.into_bytes(),
    };
    let mut files = vec![(job.output.clone(), bytes)];
    let archive_path = if job.save_archive {
        let mut archived = job.project.clone();
        archived.last_report = Some(last_report.clone());
        let text = save_project(&archived)
            .map_err(|err| format!("Could not serialize the project archive: {err}"))?;
        let path = archive_path_for(&job.output);
        files.push((path.clone(), text.into_bytes()));
        Some(path)
    } else {
        None
    };
    let mut written =
        write_files_atomically(&files).map_err(|err| format!("Write failed: {err}"))?;
    let primary = written
        .first()
        .cloned()
        .ok_or_else(|| String::from("Write failed: the worker produced no output file record."))?;
    let archive = if archive_path.is_some() {
        written.pop()
    } else {
        None
    };
    if archive_path.is_some() && archive.is_none() {
        return Err(String::from(
            "Write failed: the project archive was not recorded.",
        ));
    }
    let _ = written;
    Ok(ExportSuccess {
        report,
        written: vec![primary],
        archive,
        last_report,
    })
}

/// Post-export summary text lines (pure, used by the dialog and unit tests).
pub(crate) fn summary_lines(success: &ExportSuccess) -> Vec<String> {
    let report = &success.report;
    let mut lines = Vec::new();
    for file in &success.written {
        lines.push(format!(
            "Wrote {} ({} bytes)",
            file.path.display(),
            file.bytes
        ));
    }
    if let Some(archive) = &success.archive {
        lines.push(format!(
            "Saved project archive {} ({} bytes)",
            archive.path.display(),
            archive.bytes
        ));
    }
    let topology = &report.topology;
    lines.push(format!(
        "Validity: Rust topology check passed; V{} E{} F{}, {} shell(s), genus {}, single solid: {}; watertight tessellation shells: {}",
        topology.vertices,
        topology.edges,
        topology.faces,
        topology.shells,
        topology.genus,
        if topology.single_solid { "yes" } else { "no" },
        report.tessellation.shell_count
    ));
    lines.push(format!(
        "Fit error: max {:.9} mm vs limit {} = {:.9} mm ({})",
        report.fit.max_error_mm,
        ERROR_LIMIT_FORMULA,
        report.fit.error_limit_mm,
        if report.fit.error_limit_met {
            "met"
        } else {
            "not met"
        }
    ));
    lines.push(format!(
        "Thickness: min {:.6} mm, mean {:.6} mm, max {:.6} mm (target {:.3} mm, {} valid samples)",
        report.thickness.min_mm,
        report.thickness.mean_mm,
        report.thickness.max_mm,
        report.thickness_target_mm,
        report.thickness.valid_samples
    ));
    lines.push(format!(
        "Tessellation: {} triangles, volume {:.6} mm^3, relative density {:.9}, sampled deviation {:.6} mm",
        report.tessellation.triangle_count,
        report.tessellation.signed_volume_mm3,
        report.tessellation.relative_density,
        report.tessellation.max_sampled_deviation_mm
    ));
    lines.push(format!("Elapsed: {:.1} ms", report.elapsed_ms));
    lines
}

/// Direction of the pending path prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PathPromptKind {
    /// Open an existing `.tpms` file.
    Open,
    /// Save the current project under a new path.
    SaveAs,
}

/// Path-entry window state (no native file dialog crate is used).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PathPrompt {
    pub(crate) kind: PathPromptKind,
    pub(crate) path: String,
    pub(crate) error: Option<String>,
}

impl PathPrompt {
    /// Prompt for opening a project.
    pub(crate) fn open() -> Self {
        Self {
            kind: PathPromptKind::Open,
            path: String::new(),
            error: None,
        }
    }

    /// Prompt for Save As, pre-filled with the current project path.
    pub(crate) fn save_as(session: &ProjectSession) -> Self {
        Self {
            kind: PathPromptKind::SaveAs,
            path: default_project_path(session),
            error: None,
        }
    }
}

/// Export dialog state, including the worker channel and last result.
#[derive(Debug)]
pub(crate) struct ExportUi {
    open: bool,
    format: ExportFormat,
    path: String,
    save_archive: bool,
    error: Option<String>,
    running: bool,
    receiver: Option<Receiver<ExportOutcome>>,
    summary: Option<ExportSuccess>,
}

impl ExportUi {
    /// Closed dialog with STEP selected.
    pub(crate) fn new() -> Self {
        Self {
            open: false,
            format: ExportFormat::Step,
            path: String::new(),
            save_archive: false,
            error: None,
            running: false,
            receiver: None,
            summary: None,
        }
    }

    /// Whether the dialog is open.
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Whether a worker export is still running.
    pub(crate) fn is_running(&self) -> bool {
        self.running
    }

    /// Open the dialog with a sensible default output path.
    pub(crate) fn open(&mut self, session: &ProjectSession) {
        self.open = true;
        self.error = None;
        self.summary = None;
        if self.path.trim().is_empty() {
            self.path = default_export_path(session, self.format);
        }
    }

    /// Close the dialog.
    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Poll the worker channel; returns the outcome exactly once when it arrives.
    pub(crate) fn poll(&mut self) -> Option<ExportOutcome> {
        let receiver = self.receiver.as_ref()?;
        match receiver.try_recv() {
            Ok(outcome) => {
                self.receiver = None;
                self.running = false;
                match &outcome {
                    Ok(success) => {
                        self.summary = Some(success.clone());
                        self.error = None;
                    }
                    Err(message) => self.error = Some(message.clone()),
                }
                Some(outcome)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.receiver = None;
                self.running = false;
                self.error = Some(String::from("The export worker stopped unexpectedly."));
                None
            }
        }
    }

    fn start_export(&mut self, session: &ProjectSession) {
        let output = match validate_export(session, self.format, &self.path) {
            Ok(output) => output,
            Err(message) => {
                self.error = Some(message);
                return;
            }
        };
        self.error = None;
        self.summary = None;
        let job = ExportJob {
            project: session.project.clone(),
            format: self.format,
            output,
            save_archive: self.save_archive,
        };
        let (sender, receiver) = mpsc::channel();
        let spawn = std::thread::Builder::new()
            .name(String::from("tpms-export"))
            .spawn(move || {
                let outcome = run_export_job(&job);
                let _ = sender.send(outcome);
            });
        match spawn {
            Ok(_handle) => {
                self.running = true;
                self.receiver = Some(receiver);
            }
            Err(err) => {
                self.error = Some(format!("Could not start the export worker: {err}"));
            }
        }
    }

    fn format_and_path_ui(&mut self, ui: &mut egui::Ui, editable: bool) {
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal(|ui| {
                ui.label("Format:");
                let previous = self.format;
                egui::ComboBox::from_id_salt("export_format")
                    .selected_text(self.format.description())
                    .show_ui(ui, |ui| {
                        for format in ExportFormat::ALL {
                            ui.selectable_value(&mut self.format, format, format.description());
                        }
                    });
                if self.format != previous {
                    self.path = swap_extension_on_format_change(&self.path, previous, self.format);
                }
            });
            ui.horizontal(|ui| {
                ui.label("File:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.path)
                        .desired_width(380.0)
                        .hint_text("C:\\Projects\\lattice.step"),
                );
            });
            ui.small("Units: mm (fixed). The format extension is added when the path has none.");
        });
    }

    fn options_ui(&mut self, ui: &mut egui::Ui, session: &mut ProjectSession, editable: bool) {
        let palette = theme::active_palette(ui.ctx());
        let before_export = session.project.export.clone();
        let before_mode = session.project.specimen.thickness.mode;
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal(|ui| {
                ui.label("Schema:");
                egui::ComboBox::from_id_salt("export_schema")
                    .selected_text(schema_label(session.project.export.step_schema))
                    .show_ui(ui, |ui| {
                        for schema in [ExportSchema::Ap242, ExportSchema::Ap214] {
                            ui.selectable_value(
                                &mut session.project.export.step_schema,
                                schema,
                                schema_label(schema),
                            );
                        }
                    });
                ui.label("Units: mm");
            });
            ui.horizontal(|ui| {
                ui.label("Scope:");
                let _ = ui.radio(true, "One cell");
                ui.add_enabled(
                    false,
                    egui::RadioButton::new(false, "Full domain (pending multi-cell builder)"),
                );
            });
            let mut instanced = true;
            ui.add_enabled(
                false,
                egui::Checkbox::new(&mut instanced, "Share one cell definition (instancing)"),
            );
            ui.horizontal(|ui| {
                ui.label("STL chordal tolerance:");
                ui.add(
                    egui::DragValue::new(&mut session.project.export.stl_tolerance_mm)
                        .speed(0.001)
                        .range(0.001..=0.5)
                        .fixed_decimals(4)
                        .suffix(" mm"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("CSV sections:");
                for section in [
                    CsvSectionSetting::Parameters,
                    CsvSectionSetting::Metrics,
                    CsvSectionSetting::Validation,
                ] {
                    let mut checked = session.project.export.csv_sections.contains(&section);
                    if ui
                        .checkbox(&mut checked, section_label(section))
                        .changed()
                    {
                        set_csv_section(&mut session.project.export.csv_sections, section, checked);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Thickness:");
                let nominal =
                    session.project.specimen.thickness.mode == ThicknessMode::NominalFieldOffset;
                let true_uniform =
                    session.project.specimen.thickness.mode == ThicknessMode::TrueUniform;
                let _ = ui.radio(nominal, "Nominal field offset");
                ui.add_enabled(
                    false,
                    egui::RadioButton::new(true_uniform, "True uniform (pending P2-00)"),
                );
            });
            if session.project.specimen.thickness.mode == ThicknessMode::TrueUniform {
                ui.colored_label(
                    palette.danger,
                    "True uniform thickness is pending P2-00; export is refused until this project uses nominal field offset.",
                );
                if ui.button("Use nominal field offset").clicked() {
                    session.project.specimen.thickness.mode = ThicknessMode::NominalFieldOffset;
                }
            }
            let mut topology_check = true;
            ui.add_enabled(
                false,
                egui::Checkbox::new(&mut topology_check, "Validate after export: Rust topology check (always on)"),
            );
            let mut freecad_check = false;
            ui.add_enabled(
                false,
                egui::Checkbox::new(&mut freecad_check, "Open FreeCAD check (unavailable in-app)"),
            );
            ui.checkbox(&mut self.save_archive, "Save project archive (.tpms)");
        });
        if session.project.export != before_export
            || session.project.specimen.thickness.mode != before_mode
        {
            session.note_edit();
        }
    }

    fn actions_ui(&mut self, ui: &mut egui::Ui, session: &ProjectSession, editable: bool) {
        let palette = theme::active_palette(ui.ctx());
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                self.open = false;
            }
            if ui
                .add_enabled(editable, egui::Button::new("Export"))
                .clicked()
            {
                self.start_export(session);
            }
            if self.running {
                ui.spinner();
                ui.label("Exporting on a worker thread...");
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(palette.danger, error);
        }
        if let Some(summary) = &self.summary {
            ui.add_space(theme::space::S);
            ui.label(egui::RichText::new("Export summary").strong());
            for line in summary_lines(summary) {
                ui.label(line);
            }
        }
    }

    fn body(&mut self, ui: &mut egui::Ui, session: &mut ProjectSession) {
        let palette = theme::active_palette(ui.ctx());
        ui.label(
            egui::RichText::new("Preview mesh - not for export")
                .strong()
                .color(palette.warning),
        );
        ui.label(
            "The raymarched viewport is preview only. Exports use the validated B-rep pipeline.",
        );
        ui.add_space(theme::space::S);
        if let Some(read_only) = &session.read_only {
            ui.colored_label(palette.danger, read_only.summary.clone());
        }
        let editable = !session.is_read_only() && !self.running;
        self.format_and_path_ui(ui, editable);
        ui.separator();
        self.options_ui(ui, session, editable);
        ui.separator();
        self.actions_ui(ui, session, editable);
    }

    /// Draw the export window if it is open.
    pub(crate) fn window(&mut self, ctx: &egui::Context, session: &mut ProjectSession) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        egui::Window::new("Export")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .show(ctx, |ui| {
                self.body(ui, session);
            });
        self.open = open;
    }
}

/// Thickness target, tolerance, mode badge and fit controls of the Parameters panel.
fn specimen_thickness_ui(specimen: &mut Specimen, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label("Thickness target");
        ui.add(
            egui::DragValue::new(&mut specimen.thickness.target_mm)
                .speed(0.01)
                .range(0.05..=10.0)
                .fixed_decimals(3)
                .suffix(" mm"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Tolerance");
        ui.add(
            egui::DragValue::new(&mut specimen.thickness.tolerance_mm)
                .speed(0.005)
                .range(0.0..=2.0)
                .fixed_decimals(3)
                .suffix(" mm"),
        );
    });
    ui.label(match specimen.thickness.mode {
        ThicknessMode::NominalFieldOffset => {
            "Thickness badge: Nominal field offset (True uniform pending P2-00)"
        }
        ThicknessMode::TrueUniform => {
            "Thickness badge: True uniform (pending P2-00; export refused)"
        }
    });
    if specimen.thickness.mode == ThicknessMode::TrueUniform
        && ui.button("Use nominal field offset").clicked()
    {
        specimen.thickness.mode = ThicknessMode::NominalFieldOffset;
    }
    ui.horizontal(|ui| {
        ui.label("Fit tolerance (rel. to L)");
        ui.add(
            egui::DragValue::new(&mut specimen.fit.tolerance_rel)
                .speed(0.0001)
                .range(0.0001..=0.05)
                .fixed_decimals(5),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Fit degree");
        ui.add(egui::DragValue::new(&mut specimen.fit.degree).range(1..=5));
    });
}

/// Parameters panel: edits the current project specimen and syncs the live preview.
pub(crate) fn parameters_ui(
    session: &mut ProjectSession,
    preview: &mut PreviewUi,
    ui: &mut egui::Ui,
) {
    let palette = theme::active_palette(ui.ctx());
    if let Some(read_only) = &session.read_only {
        ui.label(egui::RichText::new("Read-only project").strong());
        ui.colored_label(palette.warning, read_only.summary.clone());
        ui.label("Parameters cannot be edited while a newer-version project is open; Save and Export are refused.");
        return;
    }
    let before = session.project.specimen.clone();
    {
        let specimen = &mut session.project.specimen;
        ui.label(egui::RichText::new("Surface family").strong());
        ui.horizontal_wrapped(|ui| {
            for family in Preset::ALL {
                let selected = specimen.family == family;
                if ui.selectable_label(selected, family.name()).clicked() && !selected {
                    specimen.family = family;
                }
            }
        });
        ui.add_space(theme::space::S);
        ui.label(egui::RichText::new("Sheet").strong());
        ui.spacing_mut().slider_width = (ui.available_width() - 76.0).max(80.0);
        ui.label("Level c");
        ui.add(egui::Slider::new(&mut specimen.level, -1.5..=1.8).fixed_decimals(3));
        ui.add_space(theme::space::XS);
        ui.horizontal(|ui| {
            ui.label("Cell size L");
            let mut cell = specimen.size_mm[0];
            if ui
                .add(
                    egui::DragValue::new(&mut cell)
                        .speed(0.1)
                        .range(1.0..=200.0)
                        .suffix(" mm"),
                )
                .changed()
            {
                specimen.size_mm = [cell; 3];
            }
        });
        ui.add_space(theme::space::XS);
    }
    specimen_thickness_ui(&mut session.project.specimen, ui);
    if session.project.specimen != before {
        session.note_edit();
    }
    sync_preview(&session.project.specimen, &mut preview.params);
    // Only render after the specimen borrow ends.
    ui.checkbox(&mut preview.params.debug_steps, "Colour by step count");
    if ui.button("Reset camera").clicked() {
        preview.reset_camera();
    }
    ui.add_space(theme::space::M);
    ui.separator();
    ui.add_space(theme::space::S);
    ui.label(
        egui::RichText::new(
            "Preview only - the raymarched view is never exported; exports use the validated B-rep pipeline. Drag the viewport to orbit, scroll to zoom, double-click to reset.",
        )
        .size(theme::text::CAPTION)
        .color(palette.text_secondary),
    );
}

/// Timestamp seconds since the Unix epoch for a file's modification time.
pub(crate) fn modified_unix(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_secs())
}

/// Format Unix seconds as `YYYY-MM-DD HH:MM:SS UTC` without a date crate.
pub(crate) fn format_unix_utc(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(i64::MAX);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    let rem = seconds % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Build a recent-project entry for `path` from the current session.
pub(crate) fn recent_entry(session: &ProjectSession, path: &Path, saved_unix: u64) -> RecentEntry {
    RecentEntry {
        path: path.display().to_string(),
        mode: mode_label(session.project.mode).to_owned(),
        specimen: specimen_summary(&session.project.specimen),
        saved_unix,
    }
}

/// Insert or refresh `entry` at the top of the recent list, capped at [`MAX_RECENT`].
pub(crate) fn remember_recent(recents: &mut Vec<RecentEntry>, entry: RecentEntry) {
    recents.retain(|current| current.path != entry.path);
    recents.insert(0, entry);
    recents.truncate(MAX_RECENT);
}

/// Label of one recent-project menu entry: name, mode, specimen summary and time.
pub(crate) fn recent_label(entry: &RecentEntry) -> String {
    let name = Path::new(&entry.path).file_name().map_or_else(
        || entry.path.clone(),
        |name| name.to_string_lossy().into_owned(),
    );
    format!(
        "{name} - {} - {} - {}",
        entry.mode,
        entry.specimen,
        format_unix_utc(entry.saved_unix)
    )
}

/// Recovery metadata stored beside the recovery project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct RecoveryMeta {
    #[serde(default)]
    source_path: Option<String>,
}

/// A recovery file found at startup.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecoveryOffer {
    pub(crate) dir: PathBuf,
    pub(crate) project: Project,
    pub(crate) source_path: Option<PathBuf>,
    pub(crate) label: String,
}

/// Label of a recovery offer: project name, mode and specimen summary.
pub(crate) fn recovery_label(project: &Project, source_path: Option<&Path>) -> String {
    let name = source_path.and_then(Path::file_stem).map_or_else(
        || String::from("Untitled"),
        |stem| stem.to_string_lossy().into_owned(),
    );
    format!(
        "{name} - {} - {}",
        mode_label(project.mode),
        specimen_summary(&project.specimen)
    )
}

/// Application data directory holding the recovery file.
pub(crate) fn recovery_dir() -> Option<PathBuf> {
    ProjectDirs::from("", "", crate::logging::DATA_DIR_NAME)
        .map(|dirs| dirs.data_local_dir().to_path_buf())
}

/// Write the recovery project and its sidecar into `dir`.
pub(crate) fn write_recovery_to(
    dir: &Path,
    project: &Project,
    source_path: Option<&Path>,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("create recovery directory {}: {err}", dir.display()))?;
    let text = save_project(project).map_err(|err| format!("serialize recovery project: {err}"))?;
    let recovery = dir.join(RECOVERY_FILE);
    write_atomic(&recovery, text.as_bytes())
        .map_err(|err| format!("write recovery file: {err}"))?;
    let meta = RecoveryMeta {
        source_path: source_path.map(|path| path.to_string_lossy().into_owned()),
    };
    let meta_text = serde_json::to_string_pretty(&meta)
        .map_err(|err| format!("serialize recovery metadata: {err}"))?;
    write_atomic(&dir.join(RECOVERY_META_FILE), meta_text.as_bytes())
        .map_err(|err| format!("write recovery metadata: {err}"))?;
    Ok(recovery)
}

/// Read a recovery offer from `dir`, or `None` when there is no usable recovery file.
pub(crate) fn read_recovery_from(dir: &Path) -> Option<RecoveryOffer> {
    let text = fs::read_to_string(dir.join(RECOVERY_FILE)).ok()?;
    let project = match load_project(&text).ok()? {
        LoadedProject::Editable(project) => project,
        LoadedProject::NewerVersion { .. } => return None,
    };
    let meta: RecoveryMeta = fs::read_to_string(dir.join(RECOVERY_META_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let source_path = meta.source_path.map(PathBuf::from);
    let label = recovery_label(&project, source_path.as_deref());
    Some(RecoveryOffer {
        dir: dir.to_path_buf(),
        project,
        source_path,
        label,
    })
}

/// Remove the recovery project and its sidecar from `dir`.
pub(crate) fn remove_recovery_from(dir: &Path) {
    let _ = fs::remove_file(dir.join(RECOVERY_FILE));
    let _ = fs::remove_file(dir.join(RECOVERY_META_FILE));
}

/// Write the recovery file under the application data directory.
pub(crate) fn write_recovery(
    project: &Project,
    source_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let dir = recovery_dir()
        .ok_or_else(|| String::from("no application data directory is available for recovery"))?;
    write_recovery_to(&dir, project, source_path)
}

/// Offer the recovery file at startup, if one exists.
pub(crate) fn read_recovery() -> Option<RecoveryOffer> {
    read_recovery_from(&recovery_dir()?)
}

/// Remove the recovery file after a successful save or an explicit discard.
pub(crate) fn remove_recovery() {
    if let Some(dir) = recovery_dir() {
        remove_recovery_from(&dir);
    }
}

/// Autosave timer for dirty projects.
#[derive(Debug)]
pub(crate) struct Autosave {
    last: Option<Instant>,
    interval: Duration,
}

impl Autosave {
    /// Timer with the default 30-second interval.
    pub(crate) fn new() -> Self {
        Self {
            last: None,
            interval: AUTOSAVE_INTERVAL,
        }
    }

    /// Timer with an explicit interval (unit tests).
    #[cfg(test)]
    pub(crate) fn with_interval(interval: Duration) -> Self {
        Self {
            last: None,
            interval,
        }
    }

    /// Restart the countdown (new/open/save/export completed).
    pub(crate) fn reset(&mut self) {
        self.last = None;
    }

    /// Whether a dirty project is due for a recovery write now.
    pub(crate) fn due(&mut self, now: Instant, dirty: bool, read_only: bool) -> bool {
        if !dirty || read_only {
            return false;
        }
        match self.last {
            None => {
                self.last = Some(now);
                false
            }
            Some(last) if now.saturating_duration_since(last) >= self.interval => {
                self.last = Some(now);
                true
            }
            Some(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tpms_engine::pipeline::{
        FileSummary, FitSummary, ShellSummary, TessellationSummary, ThicknessSummary,
        TopologySummary,
    };

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tpms-workbench-export-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn sample_report() -> ExportReport {
        ExportReport {
            family: Preset::SchwarzP,
            mode: ModelMode::Uniform,
            cell_size_mm: 10.0,
            level: 0.0,
            thickness_mode: ThicknessMode::NominalFieldOffset,
            thickness_target_mm: 1.0,
            thickness_tolerance_mm: 0.05,
            thickness_offset: 0.314_159_265_358_979_3,
            fit: FitSummary {
                degree: 3,
                tolerance_rel: 0.001,
                tolerance_mm: 0.01,
                error_limit_mm: 0.01,
                minus_max_error_mm: 0.004,
                plus_max_error_mm: 0.004_1,
                max_error_mm: 0.004_1,
                max_error_rel: 0.000_41,
                minus_control_points: 4,
                plus_control_points: 4,
                error_limit_met: true,
            },
            topology: TopologySummary {
                vertices: 136,
                edges: 240,
                faces: 102,
                shells: 1,
                euler_characteristic: -2,
                genus: 2,
                per_shell: vec![ShellSummary {
                    shell: 0,
                    vertices: 136,
                    edges: 240,
                    faces: 102,
                    euler_characteristic: -2,
                    genus: 2,
                }],
                cap_faces: 6,
                box_edge_segments: 0,
                solid_bodies: 1,
                single_solid: true,
            },
            thickness: ThicknessSummary {
                grid_side: 9,
                face_count: 96,
                valid_samples: 7776,
                skipped_samples: 0,
                min_mm: 0.58,
                mean_mm: 0.79,
                max_mm: 1.02,
            },
            tessellation: TessellationSummary {
                triangle_count: 13_056,
                shell_count: 1,
                segments_per_edge: 8,
                chordal_tolerance_mm: 0.02,
                max_sampled_deviation_mm: 0.008,
                signed_volume_mm3: 178.899,
                relative_density: 0.178_899,
            },
            step_schema: ExportSchema::Ap242,
            step: FileSummary {
                bytes: 1234,
                sha256: String::from("abc"),
            },
            stl: FileSummary {
                bytes: 2345,
                sha256: String::from("def"),
            },
            csv: FileSummary {
                bytes: 345,
                sha256: String::from("ghi"),
            },
            csv_sections: vec![
                CsvSectionSetting::Parameters,
                CsvSectionSetting::Metrics,
                CsvSectionSetting::Validation,
            ],
            elapsed_ms: 1234.5,
        }
    }

    #[test]
    fn default_project_is_a_round_trippable_uniform_gyroid() {
        let project = default_project();
        assert_eq!(project.version, PROJECT_VERSION);
        assert_eq!(project.mode, ModelMode::Uniform);
        assert_eq!(project.specimen.family, Preset::Gyroid);
        assert_eq!(project.specimen.cells, [1, 1, 1]);
        assert_eq!(
            project.specimen.thickness.mode,
            ThicknessMode::NominalFieldOffset
        );
        let text = save_project(&project).expect("serialize default project");
        assert_eq!(
            load_project(&text).expect("reload default project"),
            LoadedProject::Editable(project)
        );
    }

    #[test]
    fn preview_family_mapping_is_a_bijection() {
        for family in Preset::ALL {
            let preset = preview_preset(family);
            assert_eq!(family_from_preview(preset), family);
            assert_eq!(preset.name(), family.name());
        }
    }

    #[test]
    fn specimen_maps_to_preview_with_nominal_offset_formula() {
        let mut specimen = default_project().specimen;
        specimen.family = Preset::SchwarzP;
        specimen.level = 0.25;
        specimen.size_mm = [20.0, 20.0, 20.0];
        specimen.thickness.target_mm = 1.5;
        let mut params = PreviewParams {
            debug_steps: true,
            camera: tpms_render::PreviewCamera {
                yaw: 1.25,
                ..tpms_render::PreviewCamera::default()
            },
            ..PreviewParams::default()
        };
        sync_preview(&specimen, &mut params);
        assert_eq!(params.preset, PreviewPreset::SchwarzP);
        assert!((f64::from(params.level) - 0.25).abs() < 1e-6);
        assert!((f64::from(params.cell_size_mm) - 20.0).abs() < 1e-4);
        let expected = 1.5 * PI / 20.0;
        assert!((f64::from(params.thickness_offset) - expected).abs() < 1e-5);
        assert!(params.debug_steps, "debug flag stays under UI control");
        assert!(
            (params.camera.yaw - 1.25).abs() < 1e-6,
            "camera is preserved"
        );
        assert!((thickness_offset(1.0, 10.0) - PI / 10.0).abs() < 1e-12);
        assert_eq!(thickness_offset(1.0, 0.0), 0.0);
    }

    #[test]
    fn session_tracks_dirty_and_display_name() {
        let mut session = ProjectSession::new();
        assert_eq!(session.display_name(), "Untitled");
        assert_eq!(session.status_text(), "Untitled");
        session.note_edit();
        assert!(session.dirty);
        assert_eq!(session.status_text(), "Untitled (modified)");
        session.load(
            default_project(),
            Some(PathBuf::from("C:\\a\\lattice.tpms")),
            false,
        );
        assert!(!session.dirty);
        assert_eq!(session.display_name(), "lattice.tpms");
        assert_eq!(session.status_text(), "lattice.tpms");
    }

    #[test]
    fn preflight_and_validation_refuse_empty_read_only_and_true_uniform() {
        let session = ProjectSession::new();
        assert!(validate_export(&session, ExportFormat::Step, "  ").is_err());
        let path = validate_export(&session, ExportFormat::Step, " C:\\out\\cell ").expect("valid");
        assert_eq!(path, PathBuf::from("C:\\out\\cell.step"));
        let path = validate_export(&session, ExportFormat::Stl, "C:\\out\\cell").expect("valid");
        assert_eq!(path, PathBuf::from("C:\\out\\cell.stl"));

        let mut true_uniform = session.clone();
        true_uniform.project.specimen.thickness.mode = ThicknessMode::TrueUniform;
        let error = validate_export(&true_uniform, ExportFormat::Step, "C:\\out\\cell.step")
            .expect_err("true uniform refused");
        assert!(error.contains("pending P2-00"), "{error}");

        let mut read_only = session.clone();
        read_only.read_only = Some(ReadOnlyProject {
            version: 7,
            summary: String::from("project version 7 is newer"),
        });
        let error = validate_export(&read_only, ExportFormat::Step, "C:\\out\\cell.step")
            .expect_err("read-only refused");
        assert!(error.contains("read-only"), "{error}");
        assert!(error.contains('7'), "{error}");
        assert!(read_only.save_as(Path::new("C:\\out\\cell.tpms")).is_err());
        assert_eq!(read_only.status_text(), "Untitled (read-only, version 7)");
    }

    #[test]
    fn preflight_refuses_unsupported_families_modes_and_cells() {
        let mut session = ProjectSession::new();
        session.project.specimen.family = Preset::SchwarzD;
        assert!(
            preflight_export(&session.project, "a.step")
                .expect_err("schwarz d")
                .contains("Schwarz D")
        );
        session.project.specimen.family = Preset::Neovius;
        assert!(
            preflight_export(&session.project, "a.step")
                .expect_err("neovius")
                .contains("Neovius")
        );
        session.project.specimen.family = Preset::Gyroid;
        session.project.mode = ModelMode::Gradient;
        assert!(
            preflight_export(&session.project, "a.step")
                .expect_err("gradient")
                .contains("Gradient")
        );
        session.project.mode = ModelMode::Uniform;
        session.project.specimen.cells = [2, 1, 1];
        assert!(
            preflight_export(&session.project, "a.step")
                .expect_err("cells")
                .contains("Cell counts")
        );
        session.project.specimen.cells = [1, 1, 1];
        session.project.specimen.size_mm = [10.0, 11.0, 10.0];
        assert!(
            preflight_export(&session.project, "a.step")
                .expect_err("not cubic")
                .contains("cubic")
        );
    }

    #[test]
    fn format_change_swaps_only_matching_extensions() {
        assert_eq!(
            swap_extension_on_format_change(
                "C:\\out\\cell.step",
                ExportFormat::Step,
                ExportFormat::Stl
            ),
            "C:\\out\\cell.stl"
        );
        assert_eq!(
            swap_extension_on_format_change("cell.STEP", ExportFormat::Step, ExportFormat::Csv),
            "cell.csv"
        );
        assert_eq!(
            swap_extension_on_format_change(
                "C:\\out\\cell.txt",
                ExportFormat::Step,
                ExportFormat::Stl
            ),
            "C:\\out\\cell.txt"
        );
        assert_eq!(
            swap_extension_on_format_change("   ", ExportFormat::Step, ExportFormat::Stl),
            ""
        );
        assert_eq!(
            archive_path_for(Path::new("C:\\out\\cell.step")),
            PathBuf::from("C:\\out\\cell.tpms")
        );
    }

    #[test]
    fn csv_sections_keep_canonical_order_without_duplicates() {
        let mut sections = vec![
            CsvSectionSetting::Validation,
            CsvSectionSetting::Parameters,
            CsvSectionSetting::Validation,
        ];
        set_csv_section(&mut sections, CsvSectionSetting::Metrics, true);
        assert_eq!(
            sections,
            vec![
                CsvSectionSetting::Parameters,
                CsvSectionSetting::Metrics,
                CsvSectionSetting::Validation
            ]
        );
        set_csv_section(&mut sections, CsvSectionSetting::Metrics, false);
        set_csv_section(&mut sections, CsvSectionSetting::Metrics, false);
        assert_eq!(
            sections,
            vec![CsvSectionSetting::Parameters, CsvSectionSetting::Validation]
        );
    }

    #[test]
    fn recent_entries_are_deduplicated_newest_first_and_capped() {
        let mut recents: Vec<RecentEntry> = Vec::new();
        for index in 0..(MAX_RECENT + 3) {
            remember_recent(
                &mut recents,
                RecentEntry {
                    path: format!("C:\\p{index}.tpms"),
                    mode: String::from("Uniform"),
                    specimen: String::from("Gyroid"),
                    saved_unix: 0,
                },
            );
        }
        assert_eq!(recents.len(), MAX_RECENT);
        assert_eq!(recents[0].path, "C:\\p10.tpms");
        assert_eq!(
            recents.last().map(|entry| entry.path.as_str()),
            Some("C:\\p3.tpms")
        );
        remember_recent(
            &mut recents,
            RecentEntry {
                path: String::from("C:\\p5.tpms"),
                mode: String::from("Gradient"),
                specimen: String::from("Schwarz P"),
                saved_unix: 1_700_000_000,
            },
        );
        assert_eq!(recents[0].path, "C:\\p5.tpms");
        assert_eq!(recents[0].mode, "Gradient");
        assert_eq!(
            recents
                .iter()
                .filter(|entry| entry.path == "C:\\p5.tpms")
                .count(),
            1
        );
        let label = recent_label(&recents[0]);
        assert!(label.contains("p5.tpms"), "{label}");
        assert!(label.contains("Gradient"), "{label}");
        assert!(label.contains("Schwarz P"), "{label}");
        assert!(label.contains("2023-11-14 22:13:20 UTC"), "{label}");
    }

    #[test]
    fn unix_timestamps_format_as_utc_without_a_date_crate() {
        assert_eq!(format_unix_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_unix_utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(format_unix_utc(1_700_000_000), "2023-11-14 22:13:20 UTC");
    }

    #[test]
    fn recovery_round_trips_with_project_mode_label_and_is_removable() {
        let dir = temp_root("recovery");
        let mut project = default_project();
        project.specimen.family = Preset::SchwarzP;
        project.mode = ModelMode::Gradient;
        let path = write_recovery_to(
            &dir,
            &project,
            Some(Path::new("C:\\Projects\\lattice.tpms")),
        )
        .expect("write recovery");
        assert!(path.exists());
        let offer = read_recovery_from(&dir).expect("recovery offer");
        assert_eq!(offer.project, project);
        assert_eq!(
            offer.source_path,
            Some(PathBuf::from("C:\\Projects\\lattice.tpms"))
        );
        assert!(offer.label.contains("lattice"), "{}", offer.label);
        assert!(offer.label.contains("Gradient"), "{}", offer.label);
        assert!(offer.label.contains("Schwarz P"), "{}", offer.label);
        remove_recovery_from(&dir);
        assert!(read_recovery_from(&dir).is_none());
        assert!(!dir.join(RECOVERY_FILE).exists());
        assert!(!dir.join(RECOVERY_META_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_or_newer_recovery_files_are_not_offered() {
        let dir = temp_root("bad-recovery");
        fs::write(dir.join(RECOVERY_FILE), "not ron").expect("write bad recovery");
        assert!(read_recovery_from(&dir).is_none());
        fs::write(dir.join(RECOVERY_FILE), "(version: 9, mode: Uniform)").expect("write newer");
        assert!(read_recovery_from(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosave_fires_only_for_dirty_writes_after_the_interval() {
        let mut autosave = Autosave::with_interval(Duration::from_secs(30));
        let start = Instant::now();
        assert!(!autosave.due(start, true, false), "first call starts timer");
        assert!(!autosave.due(start + Duration::from_secs(29), true, false));
        assert!(autosave.due(start + Duration::from_secs(30), true, false));
        assert!(!autosave.due(start + Duration::from_secs(59), true, false));
        assert!(!autosave.due(start + Duration::from_secs(90), false, false));
        assert!(!autosave.due(start + Duration::from_secs(90), true, true));
        assert!(autosave.due(start + Duration::from_secs(90), true, false));
        autosave.reset();
        assert!(!autosave.due(start + Duration::from_secs(200), true, false));
    }

    #[test]
    fn atomic_multi_file_write_writes_all_and_leaves_no_temps() {
        let dir = temp_root("atomic-ok");
        let first = dir.join("out").join("cell.step");
        let second = dir.join("out").join("cell.tpms");
        let files = vec![
            (first.clone(), b"step".to_vec()),
            (second.clone(), b"project".to_vec()),
        ];
        let written = write_files_atomically(&files).expect("write");
        assert_eq!(written.len(), 2);
        assert_eq!(fs::read(&first).expect("read step"), b"step");
        assert_eq!(fs::read(&second).expect("read tpms"), b"project");
        assert_eq!(written[0].bytes, 4);
        let leftovers: Vec<_> = fs::read_dir(dir.join("out"))
            .expect("list")
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "tmp"))
            .collect();
        assert!(leftovers.is_empty(), "no temp files left: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_failure_leaves_no_partial_output() {
        let dir = temp_root("atomic-fail");
        let first = dir.join("cell.step");
        let blocking = dir.join("cell.tpms");
        fs::create_dir_all(blocking.join("occupied")).expect("blocking dir");
        let files = vec![
            (first.clone(), b"step".to_vec()),
            (blocking.clone(), b"project".to_vec()),
        ];
        assert!(write_files_atomically(&files).is_err());
        assert!(!first.exists(), "first target must be rolled back");
        assert!(read_dir_names(&dir).iter().all(|name| {
            !Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"))
        }));
        let _ = fs::remove_dir_all(&dir);
    }

    fn read_dir_names(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn session_save_and_open_keep_the_project_on_failure() {
        let dir = temp_root("session");
        let mut session = ProjectSession::new();
        session.project.specimen.level = 0.2;
        session.note_edit();
        let saved = session
            .save_as(&dir.join("lattice"))
            .expect("save as adds tpms");
        assert_eq!(saved, dir.join("lattice.tpms"));
        assert!(!session.dirty);
        assert!(saved.exists());

        let mut opened = ProjectSession::new();
        assert_eq!(
            opened.open(&saved).expect("open saved"),
            OpenOutcome::Editable
        );
        assert_eq!(opened.project, session.project);
        assert_eq!(opened.path.as_deref(), Some(saved.as_path()));

        let before = opened.clone();
        let error = opened
            .open(&dir.join("missing.tpms"))
            .expect_err("missing file");
        assert!(error.contains("missing.tpms"), "{error}");
        assert_eq!(opened.project, before.project, "current project kept");
        assert_eq!(opened.path, before.path);
        fs::write(dir.join("broken.tpms"), "not ron").expect("write broken");
        assert!(opened.open(&dir.join("broken.tpms")).is_err());
        assert_eq!(opened.project, before.project, "invalid file keeps project");

        fs::write(
            dir.join("future.tpms"),
            "(version: 9, mode: Uniform, specimen: (), maps: [], regions: [], export: (), last_report: None, backend: Auto)",
        )
        .expect("write future");
        let outcome = opened.open(&dir.join("future.tpms")).expect("newer opens");
        assert!(matches!(outcome, OpenOutcome::ReadOnly(_)));
        assert!(opened.is_read_only());
        assert!(opened.save().is_err());
        assert!(opened.save_as(&dir.join("copy.tpms")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_report_reflects_validation_metrics() {
        let project = default_project();
        let report = sample_report();
        let last = last_report_from(&project, &report);
        assert!(last.compound_valid);
        assert!(last.density_ok, "no density target is always satisfied");
        assert!(
            !last.thickness_ok,
            "min 0.58 lies below target 1.00 minus tolerance 0.05"
        );
        let mut loose = project.clone();
        loose.specimen.thickness.tolerance_mm = 0.45;
        assert!(last_report_from(&loose, &report).thickness_ok);
        let mut densified = project.clone();
        densified.specimen.density = Some(tpms_engine::DensityTarget {
            relative: 0.30,
            tolerance: 0.01,
        });
        assert!(!last_report_from(&densified, &report).density_ok);
        let mut wrong_shells = report.clone();
        wrong_shells.tessellation.shell_count = 2;
        assert!(!last_report_from(&project, &wrong_shells).compound_valid);
    }

    #[test]
    fn summary_lines_show_files_validity_fit_thickness_density_and_time() {
        let success = ExportSuccess {
            report: sample_report(),
            written: vec![WrittenFile {
                path: PathBuf::from("C:\\out\\cell.step"),
                bytes: 1234,
            }],
            archive: Some(WrittenFile {
                path: PathBuf::from("C:\\out\\cell.tpms"),
                bytes: 567,
            }),
            last_report: LastReport {
                fit_max_error_rel: 0.000_41,
                thickness_ok: true,
                density_ok: true,
                compound_valid: true,
            },
        };
        let text = summary_lines(&success).join("\n");
        assert!(
            text.contains("Wrote C:\\out\\cell.step (1234 bytes)"),
            "{text}"
        );
        assert!(text.contains("cell.tpms (567 bytes)"), "{text}");
        assert!(
            text.contains("Validity: Rust topology check passed"),
            "{text}"
        );
        assert!(text.contains("1e-3 * L = 0.010000000 mm (met)"), "{text}");
        assert!(
            text.contains("min 0.580000 mm, mean 0.790000 mm, max 1.020000 mm"),
            "{text}"
        );
        assert!(text.contains("volume 178.899000 mm^3"), "{text}");
        assert!(text.contains("relative density 0.178899000"), "{text}");
        assert!(text.contains("Elapsed: 1234.5 ms"), "{text}");
    }

    #[test]
    fn export_dialog_refuses_before_spawning_a_worker() {
        let mut dialog = ExportUi::new();
        let mut session = ProjectSession::new();
        dialog.open(&session);
        assert!(dialog.is_open());
        dialog.path = String::from("   ");
        dialog.start_export(&session);
        assert!(!dialog.is_running());
        assert!(
            dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("output file path"))
        );

        session.read_only = Some(ReadOnlyProject {
            version: 3,
            summary: String::from("newer"),
        });
        dialog.path = String::from("C:\\out\\cell.step");
        dialog.start_export(&session);
        assert!(!dialog.is_running());
        assert!(
            dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("read-only"))
        );
    }

    #[test]
    fn worker_thread_exports_schwarz_p_step_and_archive() {
        let dir = temp_root("worker");
        let mut dialog = ExportUi::new();
        let mut session = ProjectSession::new();
        session.project.specimen.family = Preset::SchwarzP;
        session.project.export.stl_tolerance_mm = 0.02;
        session.path = Some(dir.join("cell.tpms"));
        dialog.open(&session);
        dialog.format = ExportFormat::Step;
        dialog.path = dir.join("cell.step").display().to_string();
        dialog.save_archive = true;
        dialog.start_export(&session);
        assert!(dialog.is_running());
        let deadline = Instant::now() + Duration::from_secs(180);
        let outcome = loop {
            if let Some(outcome) = dialog.poll() {
                break outcome;
            }
            assert!(Instant::now() < deadline, "export worker timed out");
            std::thread::sleep(Duration::from_millis(20));
        };
        let success = outcome.expect("export succeeds");
        assert!(!dialog.is_running());
        assert_eq!(success.written.len(), 1);
        assert_eq!(success.written[0].path, dir.join("cell.step"));
        let archive = success.archive.as_ref().expect("archive written");
        assert_eq!(archive.path, dir.join("cell.tpms"));
        let step = fs::read(dir.join("cell.step")).expect("step file");
        assert_eq!(step.len(), success.report.step.bytes);
        assert!(step.starts_with(b"ISO-10303-21;"));
        let archive_text = fs::read_to_string(dir.join("cell.tpms")).expect("archive text");
        match load_project(&archive_text).expect("archive parses") {
            LoadedProject::Editable(project) => assert!(project.last_report.is_some()),
            LoadedProject::NewerVersion { .. } => panic!("archive must be current version"),
        }
        let text = summary_lines(&success).join("\n");
        assert!(text.contains("Wrote "), "{text}");
        assert!(text.contains("Saved project archive "), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_worker_reports_the_typed_error_and_writes_nothing() {
        let dir = temp_root("worker-fail");
        let mut dialog = ExportUi::new();
        let mut session = ProjectSession::new();
        session.project.backend = ProjectBackend::Gpu;
        dialog.open(&session);
        dialog.format = ExportFormat::Stl;
        dialog.path = dir.join("cell.stl").display().to_string();
        dialog.start_export(&session);
        let deadline = Instant::now() + Duration::from_secs(30);
        let outcome = loop {
            if let Some(outcome) = dialog.poll() {
                break outcome;
            }
            assert!(Instant::now() < deadline, "worker timed out");
            std::thread::sleep(Duration::from_millis(10));
        };
        let message = outcome.expect_err("GPU backend is refused");
        assert!(message.contains("backend Gpu"), "{message}");
        assert!(
            dialog
                .error
                .as_deref()
                .is_some_and(|error| error.contains("backend Gpu"))
        );
        assert!(!dir.join("cell.stl").exists());
        assert!(dialog.summary.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_export_path_uses_project_directory_and_family_name() {
        let mut session = ProjectSession::new();
        session.project.specimen.family = Preset::SchwarzP;
        let path = default_export_path(&session, ExportFormat::Stl);
        assert!(path.ends_with("schwarz-p.stl"), "{path}");
        session.path = Some(PathBuf::from("C:\\Projects\\lattice.tpms"));
        let path = default_export_path(&session, ExportFormat::Csv);
        assert_eq!(path, "C:\\Projects\\lattice.csv");
        assert_eq!(default_project_path(&session), "C:\\Projects\\lattice.tpms");
        let prompt = PathPrompt::open();
        assert_eq!(prompt.kind, PathPromptKind::Open);
        let save = PathPrompt::save_as(&session);
        assert_eq!(save.kind, PathPromptKind::SaveAs);
        assert_eq!(save.path, "C:\\Projects\\lattice.tpms");
    }
}
