// SPDX-License-Identifier: Apache-2.0

//! Versioned `.tpms` project format, migrations and the shared physical-cell
//! export pipeline (D-039).
//!
//! [`project`] owns the guide section 41.4 v1 RON schema, unknown-field
//! preservation, ordered migration hooks and atomic file writes. [`pipeline`]
//! runs the cursor-preserving field -> trace -> split -> sheet -> validation
//! path for one uniform Gyroid or Schwarz P cell and returns STEP, STL and CSV
//! artifacts with measured statistics and digests. True uniform thickness is
//! refused with a typed pending-P2-04 error; the preview mesh is never part of
//! any export.

mod sha256;

pub mod pipeline;
pub mod project;

pub use pipeline::{ExportBundle, ExportReport, PipelineError, run_export};
pub use project::{
    CsvSectionSetting, DensityTarget, Distribution, DistributionMap, DomainShape, ExportSchema,
    ExportSettings, FitTolerance, GradedParameter, LastReport, LoadedProject, MigrationFn,
    MigrationRegistry, ModelMode, PROJECT_VERSION, Params, Project, ProjectBackend, ProjectError,
    Region, RegionGrid, Specimen, ThicknessMode, ThicknessSpec, load_project, load_project_file,
    load_project_with_registry, save_project, save_project_file,
};
pub use tpms_field::Preset;
