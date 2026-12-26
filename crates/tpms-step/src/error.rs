// SPDX-License-Identifier: Apache-2.0

//! Typed failures for STEP core writing, real formatting and self-checking.

use std::fmt;

use tpms_brep::BrepError;

/// A failure while formatting, emitting or self-checking STEP Part 21 text.
#[derive(Debug, Clone, PartialEq)]
pub enum StepError {
    /// A real value was NaN or infinite and cannot become a STEP real.
    NonFiniteReal {
        /// The rejected value.
        value: f64,
    },
    /// A real value could not be decomposed into decimal digits.
    UnformattableReal {
        /// The value whose decimal digits were unavailable.
        value: f64,
    },
    /// The single entity-ID counter ran past `u32::MAX`.
    EntityIdOverflow,
    /// A B-rep failed validation before STEP geometry was emitted.
    InvalidBrep {
        /// Underlying B-rep validator failure.
        source: BrepError,
    },
    /// A complex entity was supplied with no component parts.
    EmptyComplexEntity,
    /// An entity keyword did not match `[A-Z][A-Z0-9_]*`.
    InvalidEntityName {
        /// The rejected keyword.
        name: String,
    },
    /// An enumeration value did not match `[A-Z][A-Z0-9_]*`.
    InvalidEnumeration {
        /// The rejected enumeration value.
        name: String,
    },
    /// The header uncertainty was not finite and non-negative.
    InvalidUncertainty {
        /// The rejected uncertainty value.
        value: f64,
    },
    /// The self-check parser found unexpected syntax.
    Syntax {
        /// One-based line number of the unexpected input.
        line: usize,
        /// One-based column number of the unexpected input.
        column: usize,
        /// Description of the expected token.
        expected: &'static str,
    },
    /// A quoted STEP string reached end of input or a raw newline.
    UnterminatedString {
        /// One-based line where the string opened.
        line: usize,
        /// One-based column where the string opened.
        column: usize,
    },
    /// A numeric token was neither a valid integer nor a valid finite real.
    InvalidNumber {
        /// One-based line where the number started.
        line: usize,
        /// One-based column where the number started.
        column: usize,
        /// The rejected token text.
        text: String,
    },
    /// A real token had an exponent but no decimal point.
    RealMissingDecimalPoint {
        /// One-based line where the number started.
        line: usize,
        /// One-based column where the number started.
        column: usize,
        /// The rejected token text.
        text: String,
    },
    /// An entity ID after `#` was missing, zero or larger than `u32::MAX`.
    InvalidEntityId {
        /// One-based line where the `#` appeared.
        line: usize,
        /// One-based column where the `#` appeared.
        column: usize,
        /// The digits collected after `#` (possibly empty).
        text: String,
    },
    /// The same numeric entity ID was defined twice in `DATA`.
    DuplicateEntityId {
        /// The repeated entity ID.
        id: u32,
        /// One-based line of the first definition.
        first_line: usize,
        /// One-based line of the repeated definition.
        line: usize,
    },
    /// A `#n` reference had no matching entity in `DATA`.
    UnresolvedReference {
        /// The unresolved entity ID.
        id: u32,
        /// One-based line where the reference appeared.
        line: usize,
        /// One-based column where the reference appeared.
        column: usize,
    },
    /// Nested STEP lists exceeded the configured depth limit.
    NestingTooDeep {
        /// The attempted nesting depth.
        depth: usize,
        /// The maximum allowed nesting depth.
        max: usize,
    },
}

impl fmt::Display for StepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteReal { value } => {
                write!(f, "STEP real must be finite, got {value}")
            }
            Self::UnformattableReal { value } => {
                write!(f, "STEP real {value} could not be formatted")
            }
            Self::EntityIdOverflow => f.write_str("STEP entity id counter overflowed"),
            Self::InvalidBrep { source } => {
                write!(f, "invalid B-rep for STEP export: {source}")
            }
            Self::EmptyComplexEntity => {
                f.write_str("STEP complex entity requires at least one component part")
            }
            Self::InvalidEntityName { name } => {
                write!(f, "invalid STEP entity keyword `{name}`")
            }
            Self::InvalidEnumeration { name } => {
                write!(f, "invalid STEP enumeration literal `{name}`")
            }
            Self::InvalidUncertainty { value } => {
                write!(
                    f,
                    "STEP uncertainty must be finite and non-negative, got {value}"
                )
            }
            Self::Syntax {
                line,
                column,
                expected,
            } => write!(
                f,
                "STEP syntax error at line {line}, column {column}: expected {expected}"
            ),
            Self::UnterminatedString { line, column } => write!(
                f,
                "unterminated STEP string starting at line {line}, column {column}"
            ),
            Self::InvalidNumber { line, column, text } => write!(
                f,
                "invalid STEP number `{text}` at line {line}, column {column}"
            ),
            Self::RealMissingDecimalPoint { line, column, text } => write!(
                f,
                "STEP real `{text}` at line {line}, column {column} lacks a decimal point"
            ),
            Self::InvalidEntityId { line, column, text } => write!(
                f,
                "invalid STEP entity id `#{text}` at line {line}, column {column}"
            ),
            Self::DuplicateEntityId {
                id,
                first_line,
                line,
            } => write!(
                f,
                "duplicate STEP entity id #{id} at line {line} (first defined at line {first_line})"
            ),
            Self::UnresolvedReference { id, line, column } => write!(
                f,
                "unresolved STEP entity reference #{id} at line {line}, column {column}"
            ),
            Self::NestingTooDeep { depth, max } => write!(
                f,
                "STEP list nesting depth {depth} exceeds the maximum of {max}"
            ),
        }
    }
}

impl std::error::Error for StepError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidBrep { source } => Some(source),
            _ => None,
        }
    }
}
