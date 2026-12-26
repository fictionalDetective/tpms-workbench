// SPDX-License-Identifier: Apache-2.0

//! STEP entity IDs, argument values and Part 21 text/value emission.

use std::fmt;

use crate::error::StepError;
use crate::number::format_real;
use crate::writer::MAX_LIST_DEPTH;

/// Numeric ID of one `DATA` entity, rendered as `#n` in STEP text.
///
/// Values are created only by [`crate::StepWriter::add_entity`], keeping ID
/// assignment behind one counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(u32);

impl EntityId {
    pub(crate) const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// The positive numeric ID behind `#n`.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for EntityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// One STEP Part 21 argument value used by the writer core.
#[derive(Debug, Clone, PartialEq)]
pub enum StepValue {
    /// A finite real, formatted by [`crate::format_real`].
    Real(f64),
    /// A signed integer literal.
    Integer(i64),
    /// A text literal, escaped by the writer.
    Text(String),
    /// An enumeration name written as `.NAME.` (for example `UNSPECIFIED`).
    Enumeration(String),
    /// A `#n` reference to an emitted entity.
    Reference(EntityId),
    /// A parenthesized, comma-separated argument list.
    List(Vec<StepValue>),
    /// `$`, an omitted optional value.
    Omitted,
    /// `*`, a derived value.
    Derived,
    /// A typed value `NAME(value)` such as `LENGTH_MEASURE(1.0E-3)`.
    Typed {
        /// Uppercase type name matching `[A-Z][A-Z0-9_]*`.
        name: String,
        /// Wrapped argument value.
        value: Box<StepValue>,
    },
}

/// Validates an entity keyword (`[A-Z][A-Z0-9_]*`).
pub(crate) fn validate_entity_name(name: &str) -> Result<(), StepError> {
    if is_upper_identifier(name) {
        Ok(())
    } else {
        Err(StepError::InvalidEntityName {
            name: name.to_owned(),
        })
    }
}

/// Validates an enumeration literal body (`[A-Z][A-Z0-9_]*`).
pub(crate) fn validate_enumeration(name: &str) -> Result<(), StepError> {
    if is_upper_identifier(name) {
        Ok(())
    } else {
        Err(StepError::InvalidEnumeration {
            name: name.to_owned(),
        })
    }
}

fn is_upper_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && chars.all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
}

/// Appends one quoted STEP string with doubled apostrophes and `\X2\`/`\X4\`
/// escapes for backslash, control and non-ASCII characters.
pub(crate) fn write_text(out: &mut String, text: &str) {
    out.push('\'');
    for ch in text.chars() {
        match ch {
            '\'' => out.push_str("''"),
            '\\' => push_unicode_escape(out, ch),
            printable if (' '..='~').contains(&printable) => out.push(printable),
            other => push_unicode_escape(out, other),
        }
    }
    out.push('\'');
}

fn push_unicode_escape(out: &mut String, ch: char) {
    let code = ch as u32;
    if code <= 0xFFFF {
        out.push_str("\\X2\\");
        push_hex(out, code, 4);
        out.push_str("\\X0\\");
    } else {
        out.push_str("\\X4\\");
        push_hex(out, code, 8);
        out.push_str("\\X0\\");
    }
}

fn push_hex(out: &mut String, value: u32, digits: u32) {
    for shift in (0..digits).rev() {
        let nibble = (value >> (shift * 4)) & 0xF;
        let ch = char::from_digit(nibble, 16)
            .unwrap_or('0')
            .to_ascii_uppercase();
        out.push(ch);
    }
}

/// Appends one argument value, enforcing list-depth and literal validity.
pub(crate) fn emit_value(
    out: &mut String,
    value: &StepValue,
    depth: usize,
) -> Result<(), StepError> {
    match value {
        StepValue::Real(number) => out.push_str(&format_real(*number)?),
        StepValue::Integer(integer) => out.push_str(&integer.to_string()),
        StepValue::Text(text) => write_text(out, text),
        StepValue::Enumeration(name) => {
            validate_enumeration(name)?;
            out.push('.');
            out.push_str(name);
            out.push('.');
        }
        StepValue::Reference(id) => {
            out.push('#');
            out.push_str(&id.get().to_string());
        }
        StepValue::List(items) => {
            let next_depth = depth.saturating_add(1);
            if depth >= MAX_LIST_DEPTH {
                return Err(StepError::NestingTooDeep {
                    depth: next_depth,
                    max: MAX_LIST_DEPTH,
                });
            }
            out.push('(');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                emit_value(out, item, next_depth)?;
            }
            out.push(')');
        }
        StepValue::Omitted => out.push('$'),
        StepValue::Derived => out.push('*'),
        StepValue::Typed { name, value } => {
            validate_entity_name(name)?;
            let next_depth = depth.saturating_add(1);
            if depth >= MAX_LIST_DEPTH {
                return Err(StepError::NestingTooDeep {
                    depth: next_depth,
                    max: MAX_LIST_DEPTH,
                });
            }
            out.push_str(name);
            out.push('(');
            emit_value(out, value, next_depth)?;
            out.push(')');
        }
    }
    Ok(())
}
