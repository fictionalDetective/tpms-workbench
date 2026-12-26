// SPDX-License-Identifier: Apache-2.0

//! STEP AP242/AP214 writer for B-rep models (P1-19/P1-20, D-028/D-029).
//!
//! This crate provides the deterministic Part 21 core ([`StepSchema`],
//! [`StepOptions`], the single-counter [`StepWriter`] with simple and complex
//! entity emission, [`StepValue`] arguments including typed values, the N7
//! [`format_real`] formatter and the built-in [`self_check`]
//! syntax/reference parser) and [`write_step`], which serializes a validated
//! `tpms_brep::Brep` into an AP242 or AP214 entity graph with product
//! structure, millimetre/radian/uncertainty geometric context, geometry and
//! topology.
//!
//! [`write_step`] checks `options.uncertainty` and runs
//! `tpms_brep::validate_brep` before emitting geometry, preserves stored loop
//! orientation and `Face::same_sense`, and self-checks its own output. It is
//! a library entry point only: no export UI/command, STL/CSV/`.tpms` writer,
//! commercial-CAD matrix or dense-volume gate is part of this crate yet.

mod error;
mod export;
mod number;
mod parser;
mod value;
mod writer;

pub use error::StepError;
pub use export::write_step;
pub use number::format_real;
pub use parser::{SelfCheckReport, self_check};
pub use value::{EntityId, StepValue};
pub use writer::{
    DEFAULT_DESCRIPTION, DEFAULT_FILE_NAME, DEFAULT_TIMESTAMP, DEFAULT_UNCERTAINTY,
    IMPLEMENTATION_LEVEL, MAX_LIST_DEPTH, ORIGINATING_SYSTEM, PREPROCESSOR_VERSION, StepOptions,
    StepSchema, StepWriter,
};
