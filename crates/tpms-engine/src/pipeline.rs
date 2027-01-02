// SPDX-License-Identifier: Apache-2.0

//! Shared physical-cell export pipeline (D-039).
//!
//! One run validates the project request, traces and splits both field-offset
//! skins, fits and assembles the closed sheet cell, samples thickness, checks
//! the B-rep, and writes STEP, STL and CSV from that validated B-rep. The
//! preview mesh is never involved. Only uniform single cells with
//! [`ThicknessMode::NominalFieldOffset`] are representable in Phase 1; every
//! other request fails with a typed [`PipelineError`].

use std::f64::consts::{PI, TAU};
use std::fmt;
use std::time::Instant;

use tpms_brep::{Brep, BrepError, FaceGeometry, SheetAssembly, assemble_sheet, validate_brep};
use tpms_field::{Arena, EvalError, ExprError, ExprId, Field, Node, Preset, ScalarEvaluator};
use tpms_fit::{FitOpts, SplineError, eval_surface};
use tpms_step::{
    CsvError, CsvOptions, CsvRecord, CsvSection, StepError, StepOptions, StlError, StlOptions,
    StlOutput, write_csv, write_step, write_stl,
};
use tpms_trace::{
    Cell, LayoutError, LayoutOpts, ProjectOpts, SplitError, SplitLayout, SplitOpts, SurfaceSpec,
    build_layout, split_layout,
};

use crate::project::{
    CsvSectionSetting, ExportSchema, ExportSettings, ModelMode, PROJECT_VERSION, Project,
    ProjectBackend, Specimen, ThicknessMode,
};
use crate::sha256::sha256_hex;

/// Fixed per-face midpoint sampling side used for approximate thickness.
pub const THICKNESS_GRID_SIDE: u8 = 9;
/// Exit-criterion geometric error factor: `eps = 1e-3 * L`.
pub const ERROR_FACTOR: f64 = 1e-3;
/// Human-readable thickness definition recorded in CSV notes.
pub const THICKNESS_DEFINITION: &str =
    "2 * t / ||grad_phys(f)|| at 9x9 midpoints on fitted B-spline skin faces";
/// Human-readable geometric error limit formula.
pub const ERROR_LIMIT_FORMULA: &str = "1e-3 * L";
const NEWTON_TOLERANCE_FACTOR: f64 = 1e-10;
const FIT_DEGREE_MIN: u32 = 1;
const FIT_DEGREE_MAX: u32 = 5;

/// Fit error and control-point summary in millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct FitSummary {
    /// Common B-spline degree.
    pub degree: usize,
    /// Relative fit tolerance stored in the project.
    pub tolerance_rel: f64,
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
    /// `max_error_mm / L`.
    pub max_error_rel: f64,
    /// Accepted control-point count on the minus skin.
    pub minus_control_points: usize,
    /// Accepted control-point count on the plus skin.
    pub plus_control_points: usize,
    /// Whether `max_error_mm <= error_limit_mm`.
    pub error_limit_met: bool,
}

/// Per-shell report values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellSummary {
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

/// Closed B-rep topology summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologySummary {
    /// Total vertices.
    pub vertices: usize,
    /// Total edges.
    pub edges: usize,
    /// Total faces.
    pub faces: usize,
    /// Total closed shells.
    pub shells: usize,
    /// Sum of shell Euler characteristics.
    pub euler_characteristic: i64,
    /// Sum of shell genera.
    pub genus: usize,
    /// Per-shell values in shell order.
    pub per_shell: Vec<ShellSummary>,
    /// Planar cap face count.
    pub cap_faces: usize,
    /// Straight box-edge segment count.
    pub box_edge_segments: usize,
    /// Exported solid body count, one per closed shell.
    pub solid_bodies: usize,
    /// Whether the export has exactly one solid body.
    pub single_solid: bool,
}

/// Approximate field-offset wall-thickness summary.
#[derive(Debug, Clone, PartialEq)]
pub struct ThicknessSummary {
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

/// Tessellation statistics and derived relative density.
#[derive(Debug, Clone, PartialEq)]
pub struct TessellationSummary {
    /// Number of triangles written to STL.
    pub triangle_count: usize,
    /// Number of watertight shell meshes.
    pub shell_count: usize,
    /// Common edge subdivision count.
    pub segments_per_edge: usize,
    /// Requested chordal tolerance in millimetres.
    pub chordal_tolerance_mm: f64,
    /// Sampled chordal deviation accepted by the tessellator in millimetres.
    pub max_sampled_deviation_mm: f64,
    /// Signed volume enclosed by the outward shell meshes in mm^3.
    pub signed_volume_mm3: f64,
    /// `signed_volume_mm3 / L^3`.
    pub relative_density: f64,
}

/// Size and lowercase SHA-256 digest of one output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSummary {
    /// Output size in bytes.
    pub bytes: usize,
    /// Lowercase SHA-256 digest of the exact output bytes.
    pub sha256: String,
}

/// Complete deterministic export statistics.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportReport {
    /// Surface family exported.
    pub family: Preset,
    /// Project model mode (uniform for this pipeline).
    pub mode: ModelMode,
    /// Cubic cell size `L` in millimetres.
    pub cell_size_mm: f64,
    /// Sheet centre level `c`.
    pub level: f64,
    /// Thickness interpretation label.
    pub thickness_mode: ThicknessMode,
    /// Requested nominal physical thickness in millimetres.
    pub thickness_target_mm: f64,
    /// Thickness tolerance stored in the project in millimetres.
    pub thickness_tolerance_mm: f64,
    /// Field-offset half-thickness `t = target_mm * pi / L`.
    pub thickness_offset: f64,
    /// Fit summary.
    pub fit: FitSummary,
    /// Topology summary.
    pub topology: TopologySummary,
    /// Thickness summary.
    pub thickness: ThicknessSummary,
    /// Tessellation summary.
    pub tessellation: TessellationSummary,
    /// STEP schema used.
    pub step_schema: ExportSchema,
    /// STEP output summary.
    pub step: FileSummary,
    /// STL output summary.
    pub stl: FileSummary,
    /// CSV output summary.
    pub csv: FileSummary,
    /// CSV sections emitted, in canonical order.
    pub csv_sections: Vec<CsvSectionSetting>,
    /// Whole-run elapsed time in milliseconds (the only non-deterministic field).
    pub elapsed_ms: f64,
}

/// All three outputs and their shared report from one validated run.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportBundle {
    /// Deterministic report, including sizes and digests.
    pub report: ExportReport,
    /// Complete validated STEP text.
    pub step_text: String,
    /// Complete binary STL bytes in millimetres.
    pub stl_bytes: Vec<u8>,
    /// Complete deterministic CSV text.
    pub csv_text: String,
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

/// Typed pipeline failures.
#[derive(Debug)]
pub enum PipelineError {
    /// The project declares a version other than [`PROJECT_VERSION`].
    UnsupportedProjectVersion {
        /// Version found in the project.
        version: u32,
    },
    /// The project mode is not representable by the single-cell pipeline.
    UnsupportedMode(ModelMode),
    /// A stored project feature is not representable by the pipeline.
    UnsupportedFeature(&'static str),
    /// The requested execution backend is not available in Phase 1.
    UnsupportedBackend {
        /// Requested backend preference.
        backend: ProjectBackend,
    },
    /// Only a single cell `[1, 1, 1]` is representable in Phase 1.
    UnsupportedCells {
        /// Requested cell counts.
        cells: [u32; 3],
    },
    /// Schwarz D is geometry-blocked and Neovius is unsupported here.
    UnsupportedFamily {
        /// Rejected surface family.
        family: Preset,
    },
    /// A numeric project parameter is out of range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Short reason.
        message: &'static str,
    },
    /// True uniform thickness is refused until the P2-04 production implementation lands (P2-00 passed 2026-01-02).
    TrueUniformPending,
    /// Building the physical field failed.
    Field(ExprError),
    /// Substituting physical coordinates into the preset expression failed.
    FieldMapping(&'static str),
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
    /// Thickness sampling failed.
    Thickness(ThicknessError),
    /// STEP writing or self-check failed.
    Step(StepError),
    /// STL tessellation or writing failed.
    Stl(StlError),
    /// CSV formatting failed.
    Csv(CsvError),
}

impl fmt::Display for PipelineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedProjectVersion { version } => write!(
                formatter,
                "project version {version} cannot be exported by version {PROJECT_VERSION}"
            ),
            Self::UnsupportedMode(mode) => write!(
                formatter,
                "project mode {mode:?} is not supported by the single-cell export pipeline"
            ),
            Self::UnsupportedFeature(feature) => {
                write!(formatter, "{feature} is not supported by the export pipeline")
            }
            Self::UnsupportedBackend { backend } => write!(
                formatter,
                "execution backend {backend:?} is not available; the Phase 1 pipeline runs on CPU"
            ),
            Self::UnsupportedCells { cells } => write!(
                formatter,
                "cell counts {cells:?} are not supported; the pipeline exports one uniform cell"
            ),
            Self::UnsupportedFamily { family } => match family {
                Preset::SchwarzD => formatter.write_str(
                    "Schwarz D export is unsupported until the sheet split geometry blocker is resolved",
                ),
                Preset::Neovius => {
                    formatter.write_str("Neovius export is unsupported in the Phase 1 pipeline")
                }
                other => write!(formatter, "surface family {other} is unsupported"),
            },
            Self::InvalidParameter { name, message } => {
                write!(formatter, "invalid project parameter `{name}`: {message}")
            }
            Self::TrueUniformPending => formatter.write_str(
                "true uniform thickness is pending P2-04 and cannot be exported; use NominalFieldOffset",
            ),
            Self::Field(source) => write!(formatter, "build physical field: {source}"),
            Self::FieldMapping(message) => {
                write!(formatter, "map preset expression to physical coordinates: {message}")
            }
            Self::Layout { side, source } => {
                write!(formatter, "trace layout for {side} skin: {source}")
            }
            Self::Split { side, source } => {
                write!(formatter, "split layout for {side} skin: {source}")
            }
            Self::Sheet(source) => write!(formatter, "assemble sheet cell: {source}"),
            Self::Validation(source) => write!(formatter, "validate B-rep: {source}"),
            Self::Thickness(source) => write!(formatter, "measure thickness: {source}"),
            Self::Step(source) => write!(formatter, "write STEP: {source}"),
            Self::Stl(source) => write!(formatter, "write STL: {source}"),
            Self::Csv(source) => write!(formatter, "write CSV: {source}"),
        }
    }
}

impl std::error::Error for PipelineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Field(source) => Some(source),
            Self::Layout { source, .. } => Some(source),
            Self::Split { source, .. } => Some(source),
            Self::Sheet(source) | Self::Validation(source) => Some(source),
            Self::Thickness(source) => Some(source),
            Self::Step(source) => Some(source),
            Self::Stl(source) => Some(source),
            Self::Csv(source) => Some(source),
            Self::UnsupportedProjectVersion { .. }
            | Self::UnsupportedMode(_)
            | Self::UnsupportedFeature(_)
            | Self::UnsupportedBackend { .. }
            | Self::UnsupportedCells { .. }
            | Self::UnsupportedFamily { .. }
            | Self::InvalidParameter { .. }
            | Self::TrueUniformPending
            | Self::FieldMapping(_) => None,
        }
    }
}

fn valid_positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn validate_specimen(specimen: &Specimen) -> Result<(), PipelineError> {
    let size = specimen.size_mm;
    let size_bad = |message| PipelineError::InvalidParameter {
        name: "size_mm",
        message,
    };
    if !size.iter().all(|value| value.is_finite() && *value > 0.0) {
        return Err(size_bad("must be finite and positive"));
    }
    if size[1].to_bits() != size[0].to_bits() || size[2].to_bits() != size[0].to_bits() {
        return Err(size_bad("the export pipeline requires one cubic cell"));
    }
    if specimen.cells != [1, 1, 1] {
        return Err(PipelineError::UnsupportedCells {
            cells: specimen.cells,
        });
    }
    if matches!(specimen.family, Preset::SchwarzD | Preset::Neovius) {
        return Err(PipelineError::UnsupportedFamily {
            family: specimen.family,
        });
    }
    if specimen.thickness.mode == ThicknessMode::TrueUniform {
        return Err(PipelineError::TrueUniformPending);
    }
    if !valid_positive(specimen.thickness.target_mm) {
        return Err(PipelineError::InvalidParameter {
            name: "thickness.target_mm",
            message: "must be finite and positive",
        });
    }
    if !specimen.thickness.tolerance_mm.is_finite() || specimen.thickness.tolerance_mm < 0.0 {
        return Err(PipelineError::InvalidParameter {
            name: "thickness.tolerance_mm",
            message: "must be finite and non-negative",
        });
    }
    if !specimen.level.is_finite() {
        return Err(PipelineError::InvalidParameter {
            name: "level",
            message: "must be finite",
        });
    }
    if specimen.density.is_some() {
        return Err(PipelineError::UnsupportedFeature(
            "density target calibration",
        ));
    }
    if !valid_positive(specimen.fit.tolerance_rel) {
        return Err(PipelineError::InvalidParameter {
            name: "fit.tolerance_rel",
            message: "must be finite and positive",
        });
    }
    if !(FIT_DEGREE_MIN..=FIT_DEGREE_MAX).contains(&specimen.fit.degree) {
        return Err(PipelineError::InvalidParameter {
            name: "fit.degree",
            message: "must be between 1 and 5",
        });
    }
    Ok(())
}

fn validate_export(settings: &ExportSettings) -> Result<(), PipelineError> {
    if !valid_positive(settings.stl_tolerance_mm) {
        return Err(PipelineError::InvalidParameter {
            name: "export.stl_tolerance_mm",
            message: "must be finite and positive",
        });
    }
    for (index, section) in settings.csv_sections.iter().enumerate() {
        if settings.csv_sections[..index].contains(section) {
            return Err(PipelineError::InvalidParameter {
                name: "export.csv_sections",
                message: "must not contain duplicates",
            });
        }
    }
    Ok(())
}

fn validate_project(project: &Project) -> Result<(), PipelineError> {
    if project.version != PROJECT_VERSION {
        return Err(PipelineError::UnsupportedProjectVersion {
            version: project.version,
        });
    }
    if project.mode != ModelMode::Uniform {
        return Err(PipelineError::UnsupportedMode(project.mode));
    }
    if project.backend == ProjectBackend::Gpu {
        return Err(PipelineError::UnsupportedBackend {
            backend: project.backend,
        });
    }
    if !project.maps.is_empty() {
        return Err(PipelineError::UnsupportedFeature("distribution maps"));
    }
    if !project.regions.is_empty() {
        return Err(PipelineError::UnsupportedFeature("heterogeneous regions"));
    }
    validate_specimen(&project.specimen)?;
    validate_export(&project.export)
}

fn mapped_child(mapped: &[ExprId], id: ExprId) -> Result<ExprId, PipelineError> {
    mapped
        .get(id.index())
        .copied()
        .ok_or(PipelineError::FieldMapping(
            "expression child is outside the mapped prefix",
        ))
}

fn map_node(
    node: Node,
    out: &mut Arena,
    mapped: &[ExprId],
    scale: ExprId,
) -> Result<ExprId, PipelineError> {
    match node {
        Node::Const(bits) => Ok(out.constant(f64::from_bits(bits))),
        Node::Var(axis) => {
            let variable = out.var(axis);
            Ok(out.mul(scale, variable))
        }
        Node::Param(id) => Ok(out.param(id)),
        Node::Add(lhs, rhs) => Ok(out.add(mapped_child(mapped, lhs)?, mapped_child(mapped, rhs)?)),
        Node::Mul(lhs, rhs) => Ok(out.mul(mapped_child(mapped, lhs)?, mapped_child(mapped, rhs)?)),
        Node::Neg(value) => Ok(out.neg(mapped_child(mapped, value)?)),
        Node::Powi(base, exponent) => Ok(out.powi(mapped_child(mapped, base)?, exponent)),
        Node::Sin(value) => Ok(out.sin(mapped_child(mapped, value)?)),
        Node::Cos(value) => Ok(out.cos(mapped_child(mapped, value)?)),
        Node::Exp(value) => Ok(out.exp(mapped_child(mapped, value)?)),
        Node::Abs(value) => Ok(out.abs(mapped_child(mapped, value)?)),
        Node::Sign(value) => Ok(out.sign(mapped_child(mapped, value)?)),
        Node::Min(lhs, rhs) => Ok(out.min(mapped_child(mapped, lhs)?, mapped_child(mapped, rhs)?)),
        Node::Max(lhs, rhs) => Ok(out.max(mapped_child(mapped, lhs)?, mapped_child(mapped, rhs)?)),
    }
}

/// Rebuilds the arena prefix up to `root` with phase `X = (2*pi/L) * x`.
fn map_physical(
    source: &Arena,
    root: ExprId,
    phase_scale: f64,
) -> Result<(Arena, ExprId), PipelineError> {
    let nodes = source
        .nodes()
        .get(..=root.index())
        .ok_or(PipelineError::FieldMapping(
            "expression root is outside the arena",
        ))?;
    let mut out = Arena::new();
    let scale = out.constant(phase_scale);
    let mut mapped = Vec::with_capacity(nodes.len());
    for node in nodes {
        let id = map_node(*node, &mut out, &mapped, scale)?;
        mapped.push(id);
    }
    let physical_root = mapped
        .get(root.index())
        .copied()
        .ok_or(PipelineError::FieldMapping(
            "mapped expression root is missing",
        ))?;
    Ok((out, physical_root))
}

fn scale_layout_opts(scale_mm_per_radian: f64) -> LayoutOpts {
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

fn scale_split_opts(scale_mm_per_radian: f64) -> SplitOpts {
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

fn trace_and_split(
    minus_spec: &SurfaceSpec<'_>,
    plus_spec: &SurfaceSpec<'_>,
    cell: Cell,
    layout_opts: &LayoutOpts,
    split_opts: &SplitOpts,
) -> Result<(SplitLayout, SplitLayout), PipelineError> {
    let minus_layout =
        build_layout(minus_spec, cell, layout_opts).map_err(|source| PipelineError::Layout {
            side: "minus",
            source,
        })?;
    let plus_layout =
        build_layout(plus_spec, cell, layout_opts).map_err(|source| PipelineError::Layout {
            side: "plus",
            source,
        })?;
    let minus_split = split_layout(minus_spec, &minus_layout, split_opts).map_err(|source| {
        PipelineError::Split {
            side: "minus",
            source,
        }
    })?;
    let plus_split = split_layout(plus_spec, &plus_layout, split_opts).map_err(|source| {
        PipelineError::Split {
            side: "plus",
            source,
        }
    })?;
    Ok((minus_split, plus_split))
}

fn measure_thickness(
    field: &Field,
    brep: &Brep,
    thickness: f64,
) -> Result<ThicknessSummary, ThicknessError> {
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
    Ok(ThicknessSummary {
        grid_side: usize::from(THICKNESS_GRID_SIDE),
        face_count,
        valid_samples: valid,
        skipped_samples: skipped,
        min_mm: minimum,
        mean_mm: mean,
        max_mm: maximum,
    })
}

fn fit_summary(
    sheet: &SheetAssembly,
    specimen: &Specimen,
    cell_size: f64,
    fit_tolerance_mm: f64,
) -> FitSummary {
    let error_limit_mm = ERROR_FACTOR * cell_size;
    let max_error_mm = sheet.minus_max_error.max(sheet.plus_max_error);
    FitSummary {
        degree: sheet.degree,
        tolerance_rel: specimen.fit.tolerance_rel,
        tolerance_mm: fit_tolerance_mm,
        error_limit_mm,
        minus_max_error_mm: sheet.minus_max_error,
        plus_max_error_mm: sheet.plus_max_error,
        max_error_mm,
        max_error_rel: max_error_mm / cell_size,
        minus_control_points: sheet.minus_control_points,
        plus_control_points: sheet.plus_control_points,
        error_limit_met: max_error_mm <= error_limit_mm,
    }
}

fn topology_summary(
    report: &tpms_brep::BrepReport,
    cap_faces: usize,
    box_edge_segments: usize,
) -> TopologySummary {
    let per_shell = report
        .shells
        .iter()
        .map(|shell| ShellSummary {
            shell: shell.shell,
            vertices: shell.vertices,
            edges: shell.edges,
            faces: shell.faces,
            euler_characteristic: shell.euler_characteristic,
            genus: shell.genus,
        })
        .collect::<Vec<_>>();
    let solid_bodies = report.shells.len();
    TopologySummary {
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

fn tessellation_summary(output: &StlOutput, cell_size: f64) -> TessellationSummary {
    let cell_volume = cell_size * cell_size * cell_size;
    TessellationSummary {
        triangle_count: output.triangle_count,
        shell_count: output.shell_count,
        segments_per_edge: output.segments_per_edge,
        chordal_tolerance_mm: output.chordal_tolerance_mm,
        max_sampled_deviation_mm: output.max_sampled_deviation_mm,
        signed_volume_mm3: output.signed_volume_mm3,
        relative_density: output.signed_volume_mm3 / cell_volume,
    }
}

fn canonical_csv_settings(settings: &ExportSettings) -> Vec<CsvSectionSetting> {
    [
        CsvSectionSetting::Parameters,
        CsvSectionSetting::Metrics,
        CsvSectionSetting::Validation,
    ]
    .into_iter()
    .filter(|section| settings.csv_sections.contains(section))
    .collect()
}

fn preset_token(family: Preset) -> &'static str {
    match family {
        Preset::Gyroid => "gyroid",
        Preset::SchwarzP => "schwarz-p",
        Preset::SchwarzD => "schwarz-d",
        Preset::Neovius => "neovius",
    }
}

fn schema_token(schema: ExportSchema) -> &'static str {
    match schema {
        ExportSchema::Ap242 => "ap242",
        ExportSchema::Ap214 => "ap214",
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "CSV/report counts are far below the 2^53 exact integer limit of f64"
)]
fn count(value: usize) -> f64 {
    value as f64
}

fn csv_identification_records(report: &ExportReport) -> Vec<CsvRecord> {
    let specimen_scope = "specimen";
    vec![
        CsvRecord::text(
            CsvSection::Parameters,
            "project",
            "mode",
            "Uniform",
            "",
            "single uniform cell",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            specimen_scope,
            "source",
            "preset",
            "",
            "",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            specimen_scope,
            "preset",
            preset_token(report.family),
            "",
            "",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            specimen_scope,
            "formula",
            report.family.formula(),
            "",
            "phase coordinates",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            specimen_scope,
            "shape",
            "Box",
            "",
            "",
        ),
    ]
}

fn csv_specimen_parameter_records(report: &ExportReport) -> Vec<CsvRecord> {
    let specimen_scope = "specimen";
    vec![
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "cell_size_mm",
            report.cell_size_mm,
            "mm",
            "",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "level",
            report.level,
            "",
            "sheet centre level f = c",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "thickness_target_mm",
            report.thickness_target_mm,
            "mm",
            "nominal target mapped to field offset t = target_mm * pi / L",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "thickness_tolerance_mm",
            report.thickness_tolerance_mm,
            "mm",
            "",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "thickness_offset",
            report.thickness_offset,
            "",
            "field-offset half-thickness t",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            specimen_scope,
            "thickness_mode",
            "NominalFieldOffset",
            "",
            "not true uniform thickness; pending P2-04",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "fit_tolerance_rel",
            report.fit.tolerance_rel,
            "",
            "",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "fit_tolerance_mm",
            report.fit.tolerance_mm,
            "mm",
            "",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            specimen_scope,
            "fit_degree",
            count(report.fit.degree),
            "",
            "",
        ),
    ]
}

fn csv_export_parameter_records(report: &ExportReport) -> Vec<CsvRecord> {
    let export_scope = "export";
    let sections = report
        .csv_sections
        .iter()
        .map(|section| match section {
            CsvSectionSetting::Parameters => "parameters",
            CsvSectionSetting::Metrics => "metrics",
            CsvSectionSetting::Validation => "validation",
        })
        .collect::<Vec<_>>()
        .join(",");
    vec![
        CsvRecord::text(
            CsvSection::Parameters,
            export_scope,
            "step_schema",
            schema_token(report.step_schema),
            "",
            "",
        ),
        CsvRecord::number(
            CsvSection::Parameters,
            export_scope,
            "stl_tolerance_mm",
            report.tessellation.chordal_tolerance_mm,
            "mm",
            "chordal tolerance",
        ),
        CsvRecord::text(
            CsvSection::Parameters,
            export_scope,
            "csv_sections",
            sections,
            "",
            "canonical order",
        ),
    ]
}

fn csv_parameter_records(report: &ExportReport) -> Vec<CsvRecord> {
    let mut records = csv_identification_records(report);
    records.extend(csv_specimen_parameter_records(report));
    records.extend(csv_export_parameter_records(report));
    records
}

fn csv_metric_records(report: &ExportReport) -> Vec<CsvRecord> {
    let cell_scope = "cell[0,0,0]";
    let mut records = Vec::new();
    for (metric, value, note) in [
        ("vertices", report.topology.vertices, "B-rep vertices"),
        ("edges", report.topology.edges, "B-rep edges"),
        ("faces", report.topology.faces, "B-rep faces"),
        ("shells", report.topology.shells, "closed B-rep shells"),
        ("solid_bodies", report.topology.solid_bodies, ""),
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
        report.fit.max_error_mm,
        "mm",
        "maximum estimated fitted-surface error",
    ));
    records.push(CsvRecord::number(
        CsvSection::Metrics,
        cell_scope,
        "fit_max_error_rel",
        report.fit.max_error_rel,
        "",
        "fit_max_error_mm / L",
    ));
    records.push(CsvRecord::number(
        CsvSection::Metrics,
        cell_scope,
        "fit_error_limit_mm",
        report.fit.error_limit_mm,
        "mm",
        ERROR_LIMIT_FORMULA,
    ));
    for (metric, value) in [
        ("thickness_min_mm", report.thickness.min_mm),
        ("thickness_mean_mm", report.thickness.mean_mm),
        ("thickness_max_mm", report.thickness.max_mm),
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
    records.push(CsvRecord::number(
        CsvSection::Metrics,
        cell_scope,
        "mesh_signed_volume_mm3",
        report.tessellation.signed_volume_mm3,
        "mm^3",
        "outward-oriented tessellation",
    ));
    records.push(CsvRecord::number(
        CsvSection::Metrics,
        cell_scope,
        "density_achieved",
        report.tessellation.relative_density,
        "",
        "mesh signed volume / L^3",
    ));
    for (metric, value, unit) in [
        (
            "stl_triangles",
            count(report.tessellation.triangle_count),
            "",
        ),
        ("stl_shells", count(report.tessellation.shell_count), ""),
        (
            "stl_segments_per_edge",
            count(report.tessellation.segments_per_edge),
            "",
        ),
        (
            "stl_max_sampled_deviation_mm",
            report.tessellation.max_sampled_deviation_mm,
            "mm",
        ),
    ] {
        records.push(CsvRecord::number(
            CsvSection::Metrics,
            cell_scope,
            metric,
            value,
            unit,
            "",
        ));
    }
    records
}

fn csv_validation_records(report: &ExportReport) -> Vec<CsvRecord> {
    let cell_scope = "cell[0,0,0]";
    vec![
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
            report.fit.error_limit_met,
            ERROR_LIMIT_FORMULA,
        ),
        CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "thickness_positive",
            report.thickness.min_mm > 0.0 && report.thickness.valid_samples > 0,
            THICKNESS_DEFINITION,
        ),
        CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "watertight",
            true,
            "every shell mesh has paired half-edges",
        ),
        CsvRecord::boolean(
            CsvSection::Validation,
            cell_scope,
            "chordal_tolerance_met",
            report.tessellation.max_sampled_deviation_mm
                <= report.tessellation.chordal_tolerance_mm,
            "sampled deviation <= requested tolerance",
        ),
    ]
}

fn csv_records(report: &ExportReport) -> Vec<CsvRecord> {
    let mut records = csv_parameter_records(report);
    records.extend(csv_metric_records(report));
    records.extend(csv_validation_records(report));
    records
}

fn elapsed_ms(start: Instant) -> f64 {
    let milliseconds = start.elapsed().as_secs_f64() * 1000.0;
    (milliseconds * 1000.0).round() / 1000.0
}

fn build_physical_field(family: Preset, cell_size: f64) -> Result<Field, PipelineError> {
    let mut source = Arena::new();
    let source_root = family.build(&mut source);
    let (arena, root) = map_physical(&source, source_root, TAU / cell_size)?;
    Field::new(arena, root, Vec::new()).map_err(PipelineError::Field)
}

struct ValidatedCell {
    sheet: SheetAssembly,
    fit: FitSummary,
    topology: TopologySummary,
    thickness: ThicknessSummary,
}

fn assemble_validated_cell(
    field: &Field,
    specimen: &Specimen,
    cell_size: f64,
    thickness_offset: f64,
    fit_tolerance_mm: f64,
) -> Result<ValidatedCell, PipelineError> {
    let newton_tolerance = NEWTON_TOLERANCE_FACTOR * cell_size;
    let cell = Cell {
        min: [0.0; 3],
        max: [cell_size; 3],
    };
    let minus_spec = SurfaceSpec {
        field,
        level: specimen.level - thickness_offset,
        tol: newton_tolerance,
    };
    let plus_spec = SurfaceSpec {
        field,
        level: specimen.level + thickness_offset,
        tol: newton_tolerance,
    };
    let center_spec = SurfaceSpec {
        field,
        level: specimen.level,
        tol: newton_tolerance,
    };
    let mm_per_radian = cell_size / TAU;
    let layout_opts = scale_layout_opts(mm_per_radian);
    let split_opts = scale_split_opts(mm_per_radian);
    let degree =
        usize::try_from(specimen.fit.degree).map_err(|_| PipelineError::InvalidParameter {
            name: "fit.degree",
            message: "must fit in usize",
        })?;
    let fit_opts = FitOpts {
        degree,
        tolerance: fit_tolerance_mm,
        ..FitOpts::default()
    };
    let (minus_split, plus_split) =
        trace_and_split(&minus_spec, &plus_spec, cell, &layout_opts, &split_opts)?;
    let sheet = assemble_sheet(
        &center_spec,
        thickness_offset,
        &minus_split,
        &plus_split,
        &fit_opts,
    )
    .map_err(PipelineError::Sheet)?;
    let thickness = measure_thickness(field, &sheet.brep, thickness_offset)
        .map_err(PipelineError::Thickness)?;
    let brep_report = validate_brep(&sheet.brep).map_err(PipelineError::Validation)?;
    let fit = fit_summary(&sheet, specimen, cell_size, fit_tolerance_mm);
    let topology = topology_summary(&brep_report, sheet.cap_faces, sheet.box_edge_segments);
    Ok(ValidatedCell {
        sheet,
        fit,
        topology,
        thickness,
    })
}

fn render_csv(
    report: &ExportReport,
    csv_sections: &[CsvSectionSetting],
) -> Result<String, PipelineError> {
    let records = csv_records(report);
    let sections = csv_sections
        .iter()
        .map(|section| section.to_csv_section())
        .collect::<Vec<CsvSection>>();
    let options = CsvOptions { sections };
    write_csv(&records, &options).map_err(PipelineError::Csv)
}

/// Runs one uniform physical-cell export and returns STEP, STL, CSV and report.
pub fn run_export(project: &Project) -> Result<ExportBundle, PipelineError> {
    let total_start = Instant::now();
    validate_project(project)?;
    let specimen = &project.specimen;
    let export = &project.export;
    let cell_size = specimen.size_mm[0];
    let thickness_offset = specimen.thickness.target_mm * PI / cell_size;
    let fit_tolerance_mm = specimen.fit.tolerance_rel * cell_size;
    let field = build_physical_field(specimen.family, cell_size)?;
    let validated = assemble_validated_cell(
        &field,
        specimen,
        cell_size,
        thickness_offset,
        fit_tolerance_mm,
    )?;
    let sheet = &validated.sheet;

    let step_options = StepOptions {
        schema: export.step_schema.to_step_schema(),
        uncertainty: fit_tolerance_mm / 10.0,
        ..StepOptions::default()
    };
    let step_text = write_step(&sheet.brep, &step_options).map_err(PipelineError::Step)?;
    let step_sha256 = sha256_hex(step_text.as_bytes());

    let stl_options = StlOptions {
        chordal_tolerance_mm: export.stl_tolerance_mm,
    };
    let stl_output = write_stl(&sheet.brep, &stl_options).map_err(PipelineError::Stl)?;
    let tessellation = tessellation_summary(&stl_output, cell_size);
    let stl_sha256 = sha256_hex(&stl_output.bytes);
    let stl_bytes = stl_output.bytes;

    let csv_sections = canonical_csv_settings(export);
    let mut report = ExportReport {
        family: specimen.family,
        mode: project.mode,
        cell_size_mm: cell_size,
        level: specimen.level,
        thickness_mode: specimen.thickness.mode,
        thickness_target_mm: specimen.thickness.target_mm,
        thickness_tolerance_mm: specimen.thickness.tolerance_mm,
        thickness_offset,
        fit: validated.fit,
        topology: validated.topology,
        thickness: validated.thickness,
        tessellation,
        step_schema: export.step_schema,
        step: FileSummary {
            bytes: step_text.len(),
            sha256: step_sha256,
        },
        stl: FileSummary {
            bytes: stl_bytes.len(),
            sha256: stl_sha256,
        },
        csv: FileSummary {
            bytes: 0,
            sha256: String::new(),
        },
        csv_sections: csv_sections.clone(),
        elapsed_ms: 0.0,
    };
    let csv_text = render_csv(&report, &csv_sections)?;
    report.csv = FileSummary {
        bytes: csv_text.len(),
        sha256: sha256_hex(csv_text.as_bytes()),
    };
    report.elapsed_ms = elapsed_ms(total_start);
    Ok(ExportBundle {
        report,
        step_text,
        stl_bytes,
        csv_text,
    })
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::{map_physical, scale_layout_opts, scale_split_opts};
    use tpms_field::{Arena, Field, Preset};
    use tpms_trace::{LayoutOpts, SplitOpts};

    #[test]
    fn preset_is_mapped_to_physical_millimetres() {
        let mut source = Arena::new();
        let root = Preset::SchwarzP.build(&mut source);
        let (arena, physical_root) = map_physical(&source, root, TAU / 10.0).expect("map physical");
        let field = Field::new(arena, physical_root, Vec::new()).expect("field");
        let value = field.eval([2.5, 0.0, 0.0]).expect("evaluate");
        assert!((value - 2.0).abs() <= 1e-12, "{value}");
        let gradient = field.grad([2.5, 0.0, 0.0]).expect("gradient");
        assert!((gradient[0] + TAU / 10.0).abs() <= 1e-12, "{gradient:?}");
        assert!(gradient[1].abs() <= 1e-12, "{gradient:?}");
        assert!(gradient[2].abs() <= 1e-12, "{gradient:?}");
    }

    #[test]
    fn options_scale_phase_lengths_and_gradients_into_millimetres() {
        let scale = 10.0 / TAU;
        let layout = scale_layout_opts(scale);
        let base_layout = LayoutOpts::default();
        assert!((layout.vertex_tolerance - base_layout.vertex_tolerance * scale).abs() <= 1e-18);
        assert!((layout.min_gradient - base_layout.min_gradient / scale).abs() <= 1e-18);
        let split = scale_split_opts(scale);
        let base_split = SplitOpts::default();
        assert!((split.join_tolerance - base_split.join_tolerance * scale).abs() <= 1e-18);
        assert!(
            (split.projection.max_step - base_split.projection.max_step * scale).abs() <= 1e-18
        );
    }
}
