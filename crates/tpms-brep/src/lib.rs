// SPDX-License-Identifier: Apache-2.0

//! Topology, skin and sheet assembly and orientation checks for B-rep models.
//!
//! P1-17 provides the B-rep entity set ([`Brep`], [`Vertex`], [`Edge`],
//! [`Face`], [`Shell`]), canonical shared-edge skin assembly
//! ([`assemble_skin`], [`SkinAssembly`], [`SkinSide`]) with one global
//! same-resolution fit, and the two topology validators [`validate_brep`] and
//! [`validate_skin_assembly`] with their typed reports and errors. P1-18 adds
//! planar multi-loop faces ([`Plane`], [`FaceGeometry::Plane`]), box-edge
//! segments and closed sheet-cell assembly ([`assemble_sheet`],
//! [`SheetAssembly`]) with planar validation in [`validate_brep`]. No STEP
//! serialization is part of this crate yet.

mod assemble;
mod brep;
mod planar;
mod sheet;
mod tessellate;
mod validate;

pub use assemble::assemble_skin;
pub use brep::{
    Brep, Edge, EdgeUse, Face, FaceGeometry, Plane, SheetAssembly, Shell, SkinAssembly, SkinSide,
    Vertex,
};
pub use sheet::assemble_sheet;
pub use tessellate::{
    DEFAULT_CHORDAL_TOLERANCE_MM, MAX_SEGMENTS_PER_EDGE, MIN_SEGMENTS_PER_EDGE, ShellMesh,
    TessError, TessOptions, Tessellation, tessellate_brep,
};
pub use validate::{
    BrepError, BrepReport, BrepShellReport, EdgeEndpoint, SkinComponentReport, SkinReport,
    validate_brep, validate_skin_assembly,
};
