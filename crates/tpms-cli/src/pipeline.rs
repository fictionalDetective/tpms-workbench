// SPDX-License-Identifier: Apache-2.0

//! Physical-cell trace -> split -> fit -> B-rep -> STEP pipeline and statistics.

use std::f64::consts::TAU;
use std::fmt;
use std::time::Instant;

use tpms_brep::{Brep, BrepError, FaceGeometry, SheetAssembly, assemble_sheet, validate_brep};
use tpms_field::{EvalError, Field, ScalarEvaluator};
use tpms_fit::{FitOpts, SplineError, eval_surface};
use tpms_step::{
    CsvOptions, CsvRecord, CsvSection, StepOptions, StepSchema, StlOptions, StlOutput, write_csv,
    write_step, write_stl,
};
use tpms_trace::{
    Cell, LayoutError, LayoutOpts, ProjectOpts, SplitError, SplitLayout, SplitOpts, SurfaceSpec,
    build_layout, split_layout,
};

use crate::CliError;
use crate::args::{ERROR_FACTOR, Options, SchemaChoice};
use crate::prepare::{PreparedField, prepare_field};
use crate::sha256::sha256_hex;

/// Fixed per-face midpoint sampling side used for the approximate thickness.
pub const THICKNESS_GRID_SIDE: u8 = 9;
/// Human-readable phase mapping recorded in the report.
pub const PHASE_MAP: &str = "X = 2*pi*x/L";
/// Human-readable geometric error limit formula.
pub const ERROR_LIMIT_FORMULA: &str = "1e-3 * L";
/// Human-readable thickness definition recorded in the report.
pub const THICKNESS_DEFINITION: &str =
    "2 * t / ||grad_phys(f)|| at 9x9 midpoints on fitted B-spline skin faces";
/// Newton convergence tolerance factor from guide section 18.2.
const NEWTON_TOLERANCE_FACTOR: f64 = 1e-10;

/// Source and canonical formula fields for the report.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceInfo {
    /// `"preset"` or `"formula"`.
    pub kind: &'static str,
    /// Lowercase preset identifier, if any.
    pub preset: Option<&'static str>,
    /// Canonical phase-coordinate formula.
    pub formula: String,
    /// Physical-millimetre expression after substitution.
    pub physical_expression: String,
    /// Bound parameters in first-occurrence order.
    pub parameters: Vec<(String, f64)>,
}

/// Fit error and control-point statistics in millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct FitStats {
    /// Common B-spline degree.
    pub degree: usize,
    /// Requested physical tolerance.
    pub tolerance_mm: f64,
    /// Exit-criterion limit `1e-3 * L`.
    pub error_limit_mm: f64,
    /// Minus skin maximum estimated error.
    pub minus_max_error_mm: f64,
    /// Plus skin maximum estimated error.
    pub plus_max_error_mm: f64,
    /// Maximum of both skins' estimates.
    pub max_error_mm: f64,
    /// Accepted control-point count on the minus skin.
    pub minus_control_points: usize,
    /// Accepted control-point count on the plus skin.
    pub plus_control_points: usize,
    /// Whether `max_error_mm <= error_limit_mm`.
    pub error_limit_met: bool,
}

/// Per-shell report values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellStats {
    /// Shell index in the B-rep.
    pub shell: usize,
    /// Distinct vertices in the shell.
    pub vertices: usize,
    /// Distinct edges in the shell.
    pub edges: usize,
    /// Faces in the shell.
    pub faces: usize,
    /// Euler characteristic `V - E + F`.
    pub euler_characteristic: i64,
    /// Orientable genus.
    pub genus: usize,
}

/// Closed B-rep topology and shell summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyStats {
    /// Total vertices.
    pub vertices: usize,
    /// Total edges.
    pub edges: usize,
    /// Total faces.
    pub faces: usize,
    /// Total shells.
    pub shells: usize,
    /// Sum of shell Euler characteristics.
    pub euler_characteristic: i64,
    /// Sum of shell genera.
    pub genus: usize,
    /// Per-shell values in shell order.
    pub per_shell: Vec<ShellStats>,
    /// Planar cap face count.
    pub cap_faces: usize,
    /// Straight box-edge segment count.
    pub box_edge_segments: usize,
    /// Exported `MANIFOLD_SOLID_BREP` count, one per closed shell.
    pub solid_bodies: usize,
    /// Whether the export has exactly one solid body.
    pub single_solid: bool,
}

/// Approximate field-offset wall-thickness statistics.
#[derive(Debug, Clone, PartialEq)]
pub struct ThicknessStats {
    /// Grid side per face.
    pub grid_side: usize,
    /// Number of B-spline skin faces sampled.
    pub face_count: usize,
    /// Valid sample count.
    pub valid_samples: usize,
    /// Skipped (non-finite or zero-gradient) sample count.
    pub skipped_samples: usize,
    /// Minimum measured thickness in millimetres.
    pub min_mm: f64,
    /// Arithmetic mean thickness in millimetres.
    pub mean_mm: f64,
    /// Maximum measured thickness in millimetres.
    pub max_mm: f64,
}

/// Stage timings in milliseconds; the only non-deterministic report fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Timings {
    /// Field parsing, substitution and gradient building, in milliseconds.
    pub field: f64,
    /// Layout tracing of both skins, in milliseconds.
    pub trace: f64,
    /// N-gon splitting of both skins, in milliseconds.
    pub split: f64,
    /// Sheet assembly and skin fitting, in milliseconds.
    pub fit: f64,
    /// Thickness sampling, in milliseconds.
    pub thickness: f64,
    /// Explicit B-rep topology/geometry validation, in milliseconds.
    pub validate: f64,
    /// STEP writing and self-check, in milliseconds.
    pub step: f64,
    /// Whole pipeline up to report rendering, in milliseconds.
    pub total: f64,
}

/// Tessellation statistics shared by the STL writer, CSV records and report.
#[derive(Debug, Clone, PartialEq)]
pub struct StlStats {
    /// Number of triangles written.
    pub triangle_count: usize,
    /// Number of watertight shell meshes.
    pub shell_count: usize,
    /// Common edge subdivision count.
    pub segments_per_edge: usize,
    /// Sampled chordal deviation accepted by the tessellator, in millimetres.
    pub max_sampled_deviation_mm: f64,
    /// Requested chordal tolerance, in millimetres.
    pub chordal_tolerance_mm: f64,
    /// Signed volume enclosed by the outward shell meshes, in mm^3.
    pub signed_volume_mm3: f64,
}

impl StlStats {
    fn from_output(output: &StlOutput) -> Self {
        Self {
            triangle_count: output.triangle_count,
            shell_count: output.shell_count,
            segments_per_edge: output.segments_per_edge,
            max_sampled_deviation_mm: output.max_sampled_deviation_mm,
            chordal_tolerance_mm: output.chordal_tolerance_mm,
            signed_volume_mm3: output.signed_volume_mm3,
        }
    }
}

/// Binary STL bytes and statistics for a requested STL export.
#[derive(Debug)]
pub struct StlArtifact {
    /// Complete binary STL file bytes.
    pub bytes: Vec<u8>,
    /// Lowercase SHA-256 of `bytes`.
    pub sha256: String,
    /// Tessellation statistics behind `bytes`.
    pub stats: StlStats,
}

/// Deterministic CSV text for a requested CSV export.
#[derive(Debug)]
pub struct CsvArtifact {
    /// Complete CSV text.
    pub text: String,
    /// Lowercase SHA-256 of `text`.
    pub sha256: String,
    /// Emitted sections in canonical order.
    pub sections: Vec<CsvSection>,
}

/// Complete successful export statistics and STEP text.
#[derive(Debug)]
pub struct ExportOutcome {
    /// Input source information.
    pub source: SourceInfo,
    /// Physical cell size `L`.
    pub cell_size: f64,
    /// Physical millimetres per phase radian `L / (2*pi)`.
    pub phase_scale: f64,
    /// Sheet centre level `c`.
    pub level: f64,
    /// Field-offset half-thickness `t`.
    pub thickness: f64,
    /// Fit statistics.
    pub fit: FitStats,
    /// Topology statistics.
    pub topology: TopologyStats,
    /// Thickness statistics.
    pub thickness_stats: ThicknessStats,
    /// STEP schema used.
    pub schema: StepSchema,
    /// STEP uncertainty value in millimetres.
    pub uncertainty_mm: f64,
    /// Complete validated STEP text.
    pub step_text: String,
    /// Lowercase SHA-256 of `step_text`.
    pub step_sha256: String,
    /// Binary STL output when `--stl` was requested.
    pub stl: Option<StlArtifact>,
    /// CSV output when `--csv` was requested.
    pub csv: Option<CsvArtifact>,
    /// Stage timings.
    pub timings: Timings,
}

/// Typed pipeline failures.
#[derive(Debug)]
pub enum ExportError {
    /// Layout tracing failed for one skin.
    Layout {
        /// `"minus"` or `"plus"`.
        side: &'static str,
        /// Underlying trace failure.
        source: LayoutError,
    },
    /// N-gon splitting failed for one skin.
    Split {
        /// `"minus"` or `"plus"`.
        side: &'static str,
        /// Underlying split failure.
        source: SplitError,
    },
    /// Sheet assembly or fitting failed.
    Sheet(BrepError),
    /// Explicit B-rep validation failed.
    Validation(BrepError),
    /// STEP writing or self-check failed.
    Step(tpms_step::StepError),
    /// STL tessellation or writing failed.
    Stl(tpms_step::StlError),
    /// CSV record formatting failed.
    Csv(tpms_step::CsvError),
    /// Thickness sampling failed.
    Thickness(ThicknessError),
}

impl fmt::Display for ExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Layout { side, source } => {
                write!(formatter, "trace layout for {side} skin: {source}")
            }
            Self::Split { side, source } => {
                write!(formatter, "split layout for {side} skin: {source}")
            }
            Self::Sheet(source) => write!(formatter, "assemble sheet cell: {source}"),
            Self::Validation(source) => write!(formatter, "validate B-rep: {source}"),
            Self::Step(source) => write!(formatter, "write STEP: {source}"),
            Self::Stl(source) => write!(formatter, "write STL: {source}"),
            Self::Csv(source) => write!(formatter, "write CSV: {source}"),
            Self::Thickness(source) => write!(formatter, "measure thickness: {source}"),
        }
    }
}

impl std::error::Error for ExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Layout { source, .. } => Some(source),
            Self::Split { source, .. } => Some(source),
            Self::Sheet(source) | Self::Validation(source) => Some(source),
            Self::Step(source) => Some(source),
            Self::Stl(source) => Some(source),
            Self::Csv(source) => Some(source),
            Self::Thickness(source) => Some(source),
        }
    }
}

/// Typed thickness-sampling failures.
#[derive(Debug)]
pub enum ThicknessError {
    /// A fitted B-spline face could not be evaluated.
    Spline {
        /// Face index in the B-rep.
        face: usize,
        /// Underlying B-spline error.
        source: SplineError,
    },
    /// Field gradient evaluation failed.
    Field {
        /// Face index in the B-rep.
        face: usize,
        /// Underlying field evaluation error.
        source: EvalError,
    },
    /// No valid samples were produced.
    NoValidSamples {
        /// Number of B-spline faces visited.
        face_count: usize,
        /// Number of skipped samples.
        skipped: usize,
    },
    /// The accumulated sample values were not finite.
    NonFinite,
}

impl fmt::Display for ThicknessError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spline { face, source } => {
                write!(formatter, "evaluate B-spline face {face}: {source}")
            }
            Self::Field { face, source } => {
                write!(
                    formatter,
                    "evaluate field gradient on face {face}: {source}"
                )
            }
            Self::NoValidSamples {
                face_count,
                skipped,
            } => write!(
                formatter,
                "no valid thickness samples (faces {face_count}, skipped {skipped})"
            ),
            Self::NonFinite => formatter.write_str("thickness statistics are not finite"),
        }
    }
}

impl std::error::Error for ThicknessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spline { source, .. } => Some(source),
            Self::Field { source, .. } => Some(source),
            Self::NoValidSamples { .. } | Self::NonFinite => None,
        }
    }
}

/// Scales phase-coordinate layout options into physical millimetres.
pub fn scale_layout_opts(scale_mm_per_radian: f64) -> LayoutOpts {
    let base = LayoutOpts::default();
    LayoutOpts {
        vertex_tolerance: base.vertex_tolerance * scale_mm_per_radian,
        initial_step: base.initial_step * scale_mm_per_radian,
        min_step: base.min_step * scale_mm_per_radian,
        max_step: base.max_step * scale_mm_per_radian,
        min_gradient: base.min_gradient / scale_mm_per_radian,
        ..base
    }
}

/// Scales phase-coordinate split and projection options into millimetres.
pub fn scale_split_opts(scale_mm_per_radian: f64) -> SplitOpts {
    let base = SplitOpts::default();
    let projection = ProjectOpts {
        min_gradient: base.projection.min_gradient / scale_mm_per_radian,
        max_step: base.projection.max_step * scale_mm_per_radian,
        ..base.projection
    };
    SplitOpts {
        join_tolerance: base.join_tolerance * scale_mm_per_radian,
        projection,
        ..base
    }
}

/// Measures approximate field-offset wall thickness on fitted skin faces.
pub fn measure_thickness(
    field: &Field,
    brep: &tpms_brep::Brep,
    thickness: f64,
) -> Result<ThicknessStats, ThicknessError> {
    let mut evaluator = ScalarEvaluator::new();
    let mut face_count = 0_usize;
    let mut valid = 0_usize;
    let mut valid_f64 = 0.0_f64;
    let mut skipped = 0_usize;
    let mut sum = 0.0_f64;
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    for (face_index, face) in brep.faces.iter().enumerate() {
        let FaceGeometry::BSpline(surface) = &face.geometry else {
            continue;
        };
        face_count += 1;
        let (u0, u1) = surface.domain_u();
        let (v0, v1) = surface.domain_v();
        for iu in 0..THICKNESS_GRID_SIDE {
            let fu = (f64::from(iu) + 0.5) / f64::from(THICKNESS_GRID_SIDE);
            for iv in 0..THICKNESS_GRID_SIDE {
                let fv = (f64::from(iv) + 0.5) / f64::from(THICKNESS_GRID_SIDE);
                let point = eval_surface(surface, u0 + fu * (u1 - u0), v0 + fv * (v1 - v0))
                    .map_err(|source| ThicknessError::Spline {
                        face: face_index,
                        source,
                    })?;
                if !point.iter().all(|coordinate| coordinate.is_finite()) {
                    skipped += 1;
                    continue;
                }
                let gradient = field.grad_with(&mut evaluator, point).map_err(|source| {
                    ThicknessError::Field {
                        face: face_index,
                        source,
                    }
                })?;
                if !gradient.iter().all(|value| value.is_finite()) {
                    skipped += 1;
                    continue;
                }
                let norm = gradient[0].hypot(gradient[1]).hypot(gradient[2]);
                if !norm.is_finite() || norm <= 0.0 {
                    skipped += 1;
                    continue;
                }
                let value = 2.0 * thickness / norm;
                if !value.is_finite() || value <= 0.0 {
                    skipped += 1;
                    continue;
                }
                valid += 1;
                valid_f64 += 1.0;
                sum += value;
                minimum = minimum.min(value);
                maximum = maximum.max(value);
            }
        }
    }
    if valid == 0 {
        return Err(ThicknessError::NoValidSamples {
            face_count,
            skipped,
        });
    }
    let mean = sum / valid_f64;
    if !mean.is_finite() || !minimum.is_finite() || !maximum.is_finite() {
        return Err(ThicknessError::NonFinite);
    }
    Ok(ThicknessStats {
        grid_side: usize::from(THICKNESS_GRID_SIDE),
        face_count,
        valid_samples: valid,
        skipped_samples: skipped,
        min_mm: minimum,
        mean_mm: mean,
        max_mm: maximum,
    })
}

fn elapsed_ms(start: Instant) -> f64 {
    let milliseconds = start.elapsed().as_secs_f64() * 1000.0;
    (milliseconds * 1000.0).round() / 1000.0
}

fn step_schema(choice: SchemaChoice) -> StepSchema {
    match choice {
        SchemaChoice::Ap242 => StepSchema::Ap242,
        SchemaChoice::Ap214 => StepSchema::Ap214,
    }
}

fn source_from_prepared(prepared: &PreparedField) -> SourceInfo {
    SourceInfo {
        kind: prepared.source_kind,
        preset: prepared.preset,
        formula: prepared.formula.clone(),
        physical_expression: prepared.physical_expression.clone(),
        parameters: prepared.parameters.clone(),
    }
}

fn topology_from_report(
    report: &tpms_brep::BrepReport,
    cap_faces: usize,
    box_edge_segments: usize,
) -> TopologyStats {
    let per_shell = report
        .shells
        .iter()
        .map(|shell| ShellStats {
            shell: shell.shell,
            vertices: shell.vertices,
            edges: shell.edges,
            faces: shell.faces,
            euler_characteristic: shell.euler_characteristic,
            genus: shell.genus,
        })
        .collect::<Vec<_>>();
    let solid_bodies = report.shells.len();
    TopologyStats {
        vertices: report.vertices,
        edges: report.edges,
        faces: report.faces,
        shells: report.shells.len(),
        euler_characteristic: report.euler_characteristic,
        genus: report.genus,
        per_shell,
        cap_faces,
        box_edge_segments,
        solid_bodies,
        single_solid: solid_bodies == 1,
    }
}

fn trace_and_split(
    minus_spec: &SurfaceSpec<'_>,
    plus_spec: &SurfaceSpec<'_>,
    cell: Cell,
    layout_opts: &LayoutOpts,
    split_opts: &SplitOpts,
) -> Result<(SplitLayout, SplitLayout, f64, f64), CliError> {
    let trace_start = Instant::now();
    let minus_layout = build_layout(minus_spec, cell, layout_opts).map_err(|source| {
        CliError::Failure(
            ExportError::Layout {
                side: "minus",
                source,
            }
            .to_string(),
        )
    })?;
    let plus_layout = build_layout(plus_spec, cell, layout_opts).map_err(|source| {
        CliError::Failure(
            ExportError::Layout {
                side: "plus",
                source,
            }
            .to_string(),
        )
    })?;
    let trace_ms = elapsed_ms(trace_start);

    let split_start = Instant::now();
    let minus_split = split_layout(minus_spec, &minus_layout, split_opts).map_err(|source| {
        CliError::Failure(
            ExportError::Split {
                side: "minus",
                source,
            }
            .to_string(),
        )
    })?;
    let plus_split = split_layout(plus_spec, &plus_layout, split_opts).map_err(|source| {
        CliError::Failure(
            ExportError::Split {
                side: "plus",
                source,
            }
            .to_string(),
        )
    })?;
    let split_ms = elapsed_ms(split_start);
    Ok((minus_split, plus_split, trace_ms, split_ms))
}

#[derive(Debug)]
struct StepOutcome {
    schema: StepSchema,
    uncertainty_mm: f64,
    text: String,
    sha256: String,
    elapsed_ms: f64,
}

fn export_step(brep: &tpms_brep::Brep, options: &Options) -> Result<StepOutcome, CliError> {
    let schema = step_schema(options.schema);
    let uncertainty_mm = options.fit_tolerance / 10.0;
    let step_options = StepOptions {
        schema,
        uncertainty: uncertainty_mm,
        ..StepOptions::default()
    };
    let step_start = Instant::now();
    let text = write_step(brep, &step_options)
        .map_err(|source| CliError::Failure(ExportError::Step(source).to_string()))?;
    let sha256 = sha256_hex(text.as_bytes());
    let elapsed_ms = elapsed_ms(step_start);
    Ok(StepOutcome {
        schema,
        uncertainty_mm,
        text,
        sha256,
        elapsed_ms,
    })
}

fn fit_stats(sheet: &SheetAssembly, options: &Options) -> FitStats {
    let error_limit_mm = ERROR_FACTOR * options.cell_size;
    let max_error_mm = sheet.minus_max_error.max(sheet.plus_max_error);
    FitStats {
        degree: sheet.degree,
        tolerance_mm: options.fit_tolerance,
        error_limit_mm,
        minus_max_error_mm: sheet.minus_max_error,
        plus_max_error_mm: sheet.plus_max_error,
        max_error_mm,
        minus_control_points: sheet.minus_control_points,
        plus_control_points: sheet.plus_control_points,
        error_limit_met: max_error_mm <= error_limit_mm,
    }
}

fn schema_label(schema: StepSchema) -> &'static str {
    match schema {
        StepSchema::Ap242 => "ap242",
        StepSchema::Ap214 => "ap214",
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "CSV/report counts are far below the 2^53 exact integer limit of f64"
)]
fn count(value: usize) -> f64 {
    value as f64
}

fn csv_parameter_records(outcome: &ExportOutcome, stl_stats: Option<&StlStats>) -> Vec<CsvRecord> {
    let specimen_scope = "specimen";
    let export_scope = "export";
    let mut records = Vec::new();
    records.push(CsvRecord::text(
        CsvSection::Parameters,
        "project",
        "mode",
        "Uniform",
        "",
        "single uniform cell",
    ));
    records.push(CsvRecord::text(
        CsvSection::Parameters,
        specimen_scope,
        "source",
        outcome.source.kind,
        "",
        "",
    ));
    if let Some(preset) = outcome.source.preset {
        records.push(CsvRecord::text(
            CsvSection::Parameters,
            specimen_scope,
            "preset",
            preset,
            "",
            "",
        ));
    }
    records.push(CsvRecord::text(
        CsvSection::Parameters,
        specimen_scope,
        "formula",
        &outcome.source.formula,
        "",
        "phase coordinates",
    ));
    records.push(CsvRecord::number(
        CsvSection::Parameters,
        specimen_scope,
        "cell_size_mm",
        outcome.cell_size,
        "mm",
        "",
    ));
    records.push(CsvRecord::number(
        CsvSection::Parameters,
        specimen_scope,
        "level",
        outcome.level,
        "",
        "sheet centre level f = c",
    ));
    let target_mm = outcome.thickness * outcome.phase_scale;
    records.push(CsvRecord::number(
        CsvSection::Parameters,
        specimen_scope,
        "thickness_target_mm",
        target_mm,
        "mm",
        "nominal field-offset half-thickness mapped to millimetres",
    ));
    records.push(CsvRecord::text(
        CsvSection::Parameters,
        specimen_scope,
        "thickness_mode",
        "NominalFieldOffset",
        "",
        "not true uniform thickness",
    ));
    records.push(CsvRecord::number(
        CsvSection::Parameters,
        specimen_scope,
        "fit_tolerance_mm",
        outcome.fit.tolerance_mm,
        "mm",
        "",
    ));
    records.push(CsvRecord::text(
        CsvSection::Parameters,
        export_scope,
        "step_schema",
        schema_label(outcome.schema),
        "",
        "",
    ));
    if let Some(stats) = stl_stats {
        records.push(CsvRecord::number(
            CsvSection::Parameters,
            export_scope,
            "stl_tolerance_mm",
            stats.chordal_tolerance_mm,
            "mm",
            "chordal tolerance",
        ));
    }
    records.extend(csv_formula_parameter_records(outcome));
    records
}

fn csv_formula_parameter_records(outcome: &ExportOutcome) -> Vec<CsvRecord> {
    outcome
        .source
        .parameters
        .iter()
        .map(|(name, value)| {
            CsvRecord::number(
                CsvSection::Parameters,
                "parameters",
                name,
                *value,
                "",
                "formula parameter",
            )
        })
        .collect()
}

fn csv_metric_records(outcome: &ExportOutcome, stl_stats: Option<&StlStats>) -> Vec<CsvRecord> {
    let cell_scope = "cell[0,0,0]";
    let mut records = Vec::new();
    for (metric, value, note) in [
        ("vertices", outcome.topology.vertices, "B-rep vertices"),
        ("edges", outcome.topology.edges, "B-rep edges"),
        ("faces", outcome.topology.faces, "B-rep faces"),
        ("shells", outcome.topology.shells, "closed B-rep shells"),
        ("solid_bodies", outcome.topology.solid_bodies, ""),
    ] {
        records.push(CsvRecord::number(
            CsvSection::Metrics,
            cell_scope,
            metric,
            count(value),
            "",
            note,
        ));
    }
    records.push(CsvRecord::number(
        CsvSection::Metrics,
        cell_scope,
        "fit_max_error_mm",
        outcome.fit.max_error_mm,
        "mm",
        "maximum estimated fitted-surface error",
    ));
    records.push(CsvRecord::number(
        CsvSection::Metrics,
        cell_scope,
        "fit_error_limit_mm",
        outcome.fit.error_limit_mm,
        "mm",
        ERROR_LIMIT_FORMULA,
    ));
    for (metric, value) in [
        ("thickness_min_mm", outcome.thickness_stats.min_mm),
        ("thickness_mean_mm", outcome.thickness_stats.mean_mm),
        ("thickness_max_mm", outcome.thickness_stats.max_mm),
    ] {
        records.push(CsvRecord::number(
            CsvSection::Metrics,
            cell_scope,
            metric,
            value,
            "mm",
            THICKNESS_DEFINITION,
        ));
    }
    if let Some(stats) = stl_stats {
        records.push(CsvRecord::number(
            CsvSection::Metrics,
            cell_scope,
            "mesh_signed_volume_mm3",
            stats.signed_volume_mm3,
            "mm^3",
            "outward-oriented tessellation",
        ));
        let cell_volume = outcome.cell_size * outcome.cell_size * outcome.cell_size;
        let density = if cell_volume > 0.0 {
            stats.signed_volume_mm3 / cell_volume
        } else {
            f64::NAN
        };
        records.push(CsvRecord::number(
            CsvSection::Metrics,
            cell_scope,
            "density_achieved",
            density,
            "",
            "mesh signed volume / L^3",
        ));
        for (metric, value) in [
            ("stl_triangles", count(stats.triangle_count)),
            ("stl_shells", count(stats.shell_count)),
            ("stl_segments_per_edge", count(stats.segments_per_edge)),
            (
                "stl_max_sampled_deviation_mm",
                stats.max_sampled_deviation_mm,
            ),
        ] {
            let unit = if metric.ends_with("_mm") { "mm" } else { "" };
            records.push(CsvRecord::number(
                CsvSection::Metrics,
                cell_scope,
                metric,
                value,
                unit,
                "",
            ));
        }
    }
    records
}

fn csv_validation_records(outcome: &ExportOutcome, stl_stats: Option<&StlStats>) -> Vec<CsvRecord> {
    let cell_scope = "cell[0,0,0]";
    let mut records = vec![
        CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "compound_valid",
            true,
            "validate_brep passed",
        ),
        CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "fit_within_limit",
            outcome.fit.error_limit_met,
            ERROR_LIMIT_FORMULA,
        ),
        CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "thickness_positive",
            outcome.thickness_stats.min_mm > 0.0 && outcome.thickness_stats.valid_samples > 0,
            THICKNESS_DEFINITION,
        ),
    ];
    if let Some(stats) = stl_stats {
        records.push(CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "watertight",
            true,
            "every shell mesh has paired half-edges",
        ));
        records.push(CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "chordal_tolerance_met",
            stats.max_sampled_deviation_mm <= stats.chordal_tolerance_mm,
            "sampled deviation <= requested tolerance",
        ));
    }
    records
}

fn csv_records(outcome: &ExportOutcome, stl_stats: Option<&StlStats>) -> Vec<CsvRecord> {
    let mut records = csv_parameter_records(outcome, stl_stats);
    records.extend(csv_metric_records(outcome, stl_stats));
    records.extend(csv_validation_records(outcome, stl_stats));
    records
}
fn build_stl_outputs(
    brep: &Brep,
    options: &Options,
) -> Result<(Option<StlArtifact>, Option<StlStats>), CliError> {
    if options.stl_path.is_none() && options.csv_path.is_none() {
        return Ok((None, None));
    }
    let stl_options = StlOptions {
        chordal_tolerance_mm: options.stl_tolerance,
    };
    let output = write_stl(brep, &stl_options)
        .map_err(|source| CliError::Failure(ExportError::Stl(source).to_string()))?;
    let stats = StlStats::from_output(&output);
    let artifact = if options.stl_path.is_some() {
        let sha256 = sha256_hex(&output.bytes);
        Some(StlArtifact {
            bytes: output.bytes,
            sha256,
            stats: stats.clone(),
        })
    } else {
        None
    };
    Ok((artifact, Some(stats)))
}

fn attach_csv(
    outcome: &mut ExportOutcome,
    options: &Options,
    stl_stats: Option<&StlStats>,
) -> Result<(), CliError> {
    if options.csv_path.is_none() {
        return Ok(());
    }
    let records = csv_records(outcome, stl_stats);
    let csv_options = CsvOptions {
        sections: options.csv_sections.clone(),
    };
    let text = write_csv(&records, &csv_options)
        .map_err(|source| CliError::Failure(ExportError::Csv(source).to_string()))?;
    let sha256 = sha256_hex(text.as_bytes());
    outcome.csv = Some(CsvArtifact {
        text,
        sha256,
        sections: options.csv_sections.clone(),
    });
    Ok(())
}

/// Runs the complete physical-cell pipeline and returns STEP text and stats.
pub fn run_export(options: &Options) -> Result<ExportOutcome, CliError> {
    let total_start = Instant::now();
    let field_start = Instant::now();
    let prepared = prepare_field(&options.field, &options.params, options.cell_size)
        .map_err(CliError::Usage)?;
    let field_ms = elapsed_ms(field_start);
    let source = source_from_prepared(&prepared);

    let scale = options.cell_size / TAU;
    let newton_tolerance = NEWTON_TOLERANCE_FACTOR * options.cell_size;
    let cell = Cell {
        min: [0.0; 3],
        max: [options.cell_size; 3],
    };
    let minus_spec = SurfaceSpec {
        field: &prepared.field,
        level: options.level - options.thickness,
        tol: newton_tolerance,
    };
    let plus_spec = SurfaceSpec {
        field: &prepared.field,
        level: options.level + options.thickness,
        tol: newton_tolerance,
    };
    let center_spec = SurfaceSpec {
        field: &prepared.field,
        level: options.level,
        tol: newton_tolerance,
    };
    let layout_opts = scale_layout_opts(scale);
    let split_opts = scale_split_opts(scale);
    let fit_opts = FitOpts {
        tolerance: options.fit_tolerance,
        ..FitOpts::default()
    };
    let (minus_split, plus_split, trace_ms, split_ms) =
        trace_and_split(&minus_spec, &plus_spec, cell, &layout_opts, &split_opts)?;

    let fit_start = Instant::now();
    let sheet = assemble_sheet(
        &center_spec,
        options.thickness,
        &minus_split,
        &plus_split,
        &fit_opts,
    )
    .map_err(|source| CliError::Failure(ExportError::Sheet(source).to_string()))?;
    let fit_ms = elapsed_ms(fit_start);

    let thickness_start = Instant::now();
    let thickness_stats = measure_thickness(&prepared.field, &sheet.brep, options.thickness)
        .map_err(|source| CliError::Failure(ExportError::Thickness(source).to_string()))?;
    let thickness_ms = elapsed_ms(thickness_start);

    let validate_start = Instant::now();
    let brep_report = validate_brep(&sheet.brep)
        .map_err(|source| CliError::Failure(ExportError::Validation(source).to_string()))?;
    let validate_ms = elapsed_ms(validate_start);
    let step = export_step(&sheet.brep, options)?;
    let fit = fit_stats(&sheet, options);
    let topology = topology_from_report(&brep_report, sheet.cap_faces, sheet.box_edge_segments);

    let (stl, stl_stats) = build_stl_outputs(&sheet.brep, options)?;

    let timings = Timings {
        field: field_ms,
        trace: trace_ms,
        split: split_ms,
        fit: fit_ms,
        thickness: thickness_ms,
        validate: validate_ms,
        step: step.elapsed_ms,
        total: elapsed_ms(total_start),
    };
    let mut outcome = ExportOutcome {
        source,
        cell_size: options.cell_size,
        phase_scale: scale,
        level: options.level,
        thickness: options.thickness,
        fit,
        topology,
        thickness_stats,
        schema: step.schema,
        uncertainty_mm: step.uncertainty_mm,
        step_text: step.text,
        step_sha256: step.sha256,
        stl,
        csv: None,
        timings,
    };

    attach_csv(&mut outcome, options, stl_stats.as_ref())?;
    outcome.timings.total = elapsed_ms(total_start);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::{THICKNESS_GRID_SIDE, scale_layout_opts, scale_split_opts};
    use tpms_trace::{LayoutOpts, SplitOpts};

    #[test]
    fn options_scale_phase_lengths_and_gradients_into_millimetres() {
        let scale = 10.0 / TAU;
        let layout = scale_layout_opts(scale);
        let base_layout = LayoutOpts::default();
        assert!((layout.vertex_tolerance - base_layout.vertex_tolerance * scale).abs() <= 1e-18);
        assert!((layout.initial_step - base_layout.initial_step * scale).abs() <= 1e-18);
        assert!((layout.min_step - base_layout.min_step * scale).abs() <= 1e-18);
        assert!((layout.max_step - base_layout.max_step * scale).abs() <= 1e-18);
        assert!((layout.min_gradient - base_layout.min_gradient / scale).abs() <= 1e-18);
        assert_eq!(layout.max_steps, base_layout.max_steps);
        assert_eq!(layout.max_corrections, base_layout.max_corrections);
        assert_eq!(layout.line_scan, base_layout.line_scan);
        assert_eq!(layout.max_turn, base_layout.max_turn);

        let split = scale_split_opts(scale);
        let base_split = SplitOpts::default();
        assert!((split.join_tolerance - base_split.join_tolerance * scale).abs() <= 1e-18);
        assert!(
            (split.projection.max_step - base_split.projection.max_step * scale).abs() <= 1e-18
        );
        assert!(
            (split.projection.min_gradient - base_split.projection.min_gradient / scale).abs()
                <= 1e-18
        );
        assert_eq!(
            split.projection.max_iterations,
            base_split.projection.max_iterations
        );
        assert_eq!(split.boundary_samples, base_split.boundary_samples);
        assert_eq!(split.interior_samples, base_split.interior_samples);
        assert_eq!(split.half_edge_samples, base_split.half_edge_samples);
        assert_eq!(split.max_jump_ratio, base_split.max_jump_ratio);
    }

    #[test]
    fn thickness_grid_is_fixed_at_nine_per_axis() {
        assert_eq!(THICKNESS_GRID_SIDE, 9);
    }
}
