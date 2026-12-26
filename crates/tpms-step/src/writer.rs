// SPDX-License-Identifier: Apache-2.0

//! STEP header options and the deterministic core writer (D-028).

use crate::error::StepError;
use crate::parser::self_check;
use crate::value::{EntityId, StepValue, emit_value, validate_entity_name, write_text};

/// Default output file name written into `FILE_NAME`.
pub const DEFAULT_FILE_NAME: &str = "cell.step";
/// Default `FILE_DESCRIPTION` text.
pub const DEFAULT_DESCRIPTION: &str = "TPMS Workbench export";
/// Fixed default timestamp for deterministic output; callers set the real one.
pub const DEFAULT_TIMESTAMP: &str = "1970-01-01T00:00:00";
/// Default geometric uncertainty: one tenth of the Phase 1 `1e-2` tolerance.
pub const DEFAULT_UNCERTAINTY: f64 = 1e-3;
/// `FILE_NAME` originating-system field.
pub const ORIGINATING_SYSTEM: &str = "TPMS Workbench";
/// `FILE_NAME` preprocessor-version field.
pub const PREPROCESSOR_VERSION: &str = concat!("tpms-step ", env!("CARGO_PKG_VERSION"));
/// Part 21 implementation level in `FILE_DESCRIPTION`.
pub const IMPLEMENTATION_LEVEL: &str = "2;1";
/// Maximum parenthesized list nesting accepted by the writer and self-check.
pub const MAX_LIST_DEPTH: usize = 32;

/// STEP application protocol selected for `FILE_SCHEMA` (D-028).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepSchema {
    /// AP242 managed model based 3D engineering (default).
    Ap242,
    /// AP214 automotive design, kept for the interop matrix.
    Ap214,
}

impl StepSchema {
    /// The exact schema identifier written inside `FILE_SCHEMA`.
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Ap242 => "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF",
            Self::Ap214 => "AUTOMOTIVE_DESIGN",
        }
    }
}

/// Options for one deterministic STEP export.
///
/// The defaults are fixed constants (no clock or environment reads) so
/// repeated exports of the same writer calls are byte-identical. Callers set
/// `timestamp`, names and `uncertainty` explicitly for a real export.
#[derive(Debug, Clone, PartialEq)]
pub struct StepOptions {
    /// Schema identifier: AP242 (default) or AP214.
    pub schema: StepSchema,
    /// File name recorded in `FILE_NAME`.
    pub file_name: String,
    /// Description recorded in `FILE_DESCRIPTION`.
    pub description: String,
    /// Author recorded in `FILE_NAME`.
    pub author: String,
    /// Organization recorded in `FILE_NAME`.
    pub organization: String,
    /// ISO-8601 export timestamp recorded in `FILE_NAME`, never read from a clock.
    pub timestamp: String,
    /// Geometric uncertainty (one tenth of the fit tolerance, default `1e-3`);
    /// must be finite and non-negative.
    pub uncertainty: f64,
}

impl Default for StepOptions {
    fn default() -> Self {
        Self {
            schema: StepSchema::Ap242,
            file_name: String::from(DEFAULT_FILE_NAME),
            description: String::from(DEFAULT_DESCRIPTION),
            author: String::from(ORIGINATING_SYSTEM),
            organization: String::new(),
            timestamp: String::from(DEFAULT_TIMESTAMP),
            uncertainty: DEFAULT_UNCERTAINTY,
        }
    }
}

/// Deterministic STEP Part 21 core writer.
///
/// `new` validates the options and writes the exchange preamble and `HEADER`
/// section. `add_entity` assigns IDs from one counter starting at `1`, writes
/// `DATA` entities in call order and leaves the buffer and counter unchanged
/// when validation fails. `finish` appends the data/footer terminators, runs
/// the built-in [`self_check`] and returns the complete text with `\n` line
/// endings on every platform. Geometry/topology helpers and product structure
/// are layered on top in P1-20.
#[derive(Debug)]
pub struct StepWriter {
    buffer: String,
    next_id: Option<u32>,
}

impl StepWriter {
    /// Starts a file with the header described by `options`.
    ///
    /// # Errors
    ///
    /// Returns [`StepError::InvalidUncertainty`] when `options.uncertainty` is
    /// non-finite or negative.
    pub fn new(options: &StepOptions) -> Result<Self, StepError> {
        if !options.uncertainty.is_finite() || options.uncertainty < 0.0 {
            return Err(StepError::InvalidUncertainty {
                value: options.uncertainty,
            });
        }
        let mut buffer = String::with_capacity(512);
        write_header(&mut buffer, options);
        Ok(Self {
            buffer,
            next_id: Some(1),
        })
    }

    /// Validates and appends one `#id=NAME(arguments);` line.
    ///
    /// # Errors
    ///
    /// Returns typed errors for an invalid keyword, non-finite real, invalid
    /// enumeration, list nesting beyond [`MAX_LIST_DEPTH`] or counter
    /// overflow. On error nothing is appended and the ID counter is unchanged.
    pub fn add_entity(
        &mut self,
        name: &str,
        arguments: &[StepValue],
    ) -> Result<EntityId, StepError> {
        validate_entity_name(name)?;
        let mut arguments_text = String::with_capacity(64);
        for (index, argument) in arguments.iter().enumerate() {
            if index > 0 {
                arguments_text.push(',');
            }
            emit_value(&mut arguments_text, argument, 0)?;
        }
        self.push_line(format_args!("{name}({arguments_text})"))
    }

    /// Validates and appends one complex instance
    /// `#id=(KEYWORD(arguments) KEYWORD(arguments) ...);` line.
    ///
    /// Component parts are separated by one space. The whole line is formatted
    /// before an ID is allocated, so an error leaves the writer unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`StepError::EmptyComplexEntity`] when `parts` is empty, typed
    /// keyword/value errors for any component part, or counter overflow. On
    /// error nothing is appended and the ID counter is unchanged.
    pub fn add_complex_entity(
        &mut self,
        parts: &[(&str, &[StepValue])],
    ) -> Result<EntityId, StepError> {
        if parts.is_empty() {
            return Err(StepError::EmptyComplexEntity);
        }
        let mut parts_text = String::with_capacity(64);
        for (part_index, &(keyword, arguments)) in parts.iter().enumerate() {
            validate_entity_name(keyword)?;
            if part_index > 0 {
                parts_text.push(' ');
            }
            parts_text.push_str(keyword);
            parts_text.push('(');
            for (argument_index, argument) in arguments.iter().enumerate() {
                if argument_index > 0 {
                    parts_text.push(',');
                }
                emit_value(&mut parts_text, argument, 0)?;
            }
            parts_text.push(')');
        }
        self.push_line(format_args!("({parts_text})"))
    }

    /// Allocates the next ID, appends one complete `#id=<body>;\n` line and
    /// advances the counter.
    fn push_line(&mut self, body: std::fmt::Arguments<'_>) -> Result<EntityId, StepError> {
        let raw_id = self.next_id.ok_or(StepError::EntityIdOverflow)?;
        let next_id = raw_id.checked_add(1);
        self.buffer.push('#');
        self.buffer.push_str(&raw_id.to_string());
        self.buffer.push('=');
        self.buffer.push_str(&body.to_string());
        self.buffer.push_str(";\n");
        self.next_id = next_id;
        Ok(EntityId::new(raw_id))
    }

    /// Appends `ENDSEC;`/`END-ISO-10303-21;`, self-checks the full text and
    /// returns it.
    ///
    /// # Errors
    ///
    /// Returns any [`StepError`] reported by [`self_check`]. The writer
    /// validates its own output, so a failure signals an internal or caller
    /// construction defect rather than untrusted input.
    pub fn finish(mut self) -> Result<String, StepError> {
        self.buffer.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        self_check(&self.buffer)?;
        Ok(self.buffer)
    }
}

fn write_header(buffer: &mut String, options: &StepOptions) {
    buffer.push_str("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((");
    write_text(buffer, &options.description);
    buffer.push_str("),'");
    buffer.push_str(IMPLEMENTATION_LEVEL);
    buffer.push_str("');\nFILE_NAME(");
    write_text(buffer, &options.file_name);
    buffer.push(',');
    write_text(buffer, &options.timestamp);
    buffer.push_str(",(");
    write_text(buffer, &options.author);
    buffer.push_str("),(");
    write_text(buffer, &options.organization);
    buffer.push_str("),");
    write_text(buffer, PREPROCESSOR_VERSION);
    buffer.push(',');
    write_text(buffer, ORIGINATING_SYSTEM);
    buffer.push_str(",'');\nFILE_SCHEMA((");
    write_text(buffer, options.schema.identifier());
    buffer.push_str("));\nENDSEC;\nDATA;\n");
}
