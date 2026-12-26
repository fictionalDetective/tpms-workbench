// SPDX-License-Identifier: Apache-2.0

//! STEP AP242/AP214 writer core (P1-19, D-028).
//!
//! This crate currently provides the deterministic Part 21 core:
//! [`StepSchema`] selection, [`StepOptions`], the single-counter
//! [`StepWriter`], [`StepValue`] arguments, the N7 [`format_real`] formatter
//! and the built-in [`self_check`] syntax/reference parser. Header, numbering,
//! number formatting and text escaping are complete and tested.
//!
//! Geometry/topology entity builders (`CARTESIAN_POINT` through
//! `MANIFOLD_SOLID_BREP`), the product-definition chain, the millimetre
//! geometric context and FreeCAD/commercial-CAD validation are P1-20; no
//! CAD-valid export is claimed here yet.

mod error;
mod number;
mod parser;
mod value;
mod writer;

pub use error::StepError;
pub use number::format_real;
pub use parser::{SelfCheckReport, self_check};
pub use value::{EntityId, StepValue};
pub use writer::{
    DEFAULT_DESCRIPTION, DEFAULT_FILE_NAME, DEFAULT_TIMESTAMP, DEFAULT_UNCERTAINTY,
    IMPLEMENTATION_LEVEL, MAX_LIST_DEPTH, ORIGINATING_SYSTEM, PREPROCESSOR_VERSION, StepOptions,
    StepSchema, StepWriter,
};
