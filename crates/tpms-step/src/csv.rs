// SPDX-License-Identifier: Apache-2.0

//! Deterministic, versioned CSV export records (D-009, D-039).
//!
//! [`write_csv`] writes `version,section,scope,metric,value,unit,note` with
//! `version = 1`, LF line endings, fixed nine-decimal numbers, `true`/`false`
//! booleans and RFC 4180 quoting for text. Records are emitted in canonical
//! section order (`Parameters`, `Metrics`, `Validation`), keeping their order
//! within a section. Column order and number formatting are pinned by a golden
//! test; changing either needs a CSV version bump and a new golden file.

use std::fmt;

/// Version of the CSV record layout written by [`write_csv`].
pub const CSV_VERSION: u32 = 1;

/// Fixed CSV header line (without the trailing newline).
pub const CSV_HEADER: &str = "version,section,scope,metric,value,unit,note";

/// Record section, in canonical emission order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CsvSection {
    /// Export inputs: mode, specimen, thickness mode, tolerances.
    Parameters,
    /// Measured outputs: density, thickness, fit error, tessellation counts.
    Metrics,
    /// Pass/fail checks: validity, thickness, density, watertightness.
    Validation,
}

impl CsvSection {
    /// Stable section label used in the CSV `section` column.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Parameters => "Parameters",
            Self::Metrics => "Metrics",
            Self::Validation => "Validation",
        }
    }

    /// All sections in canonical emission order.
    pub const fn all() -> [Self; 3] {
        [Self::Parameters, Self::Metrics, Self::Validation]
    }
}

/// Typed CSV cell value.
#[derive(Debug, Clone, PartialEq)]
pub enum CsvValue {
    /// A finite number rendered with exactly nine decimal places.
    Number(f64),
    /// A boolean rendered as `true` or `false`.
    Bool(bool),
    /// Free text, RFC 4180 quoted when needed.
    Text(String),
}

/// One CSV row before section ordering and formatting.
#[derive(Debug, Clone, PartialEq)]
pub struct CsvRecord {
    /// Section this row belongs to.
    pub section: CsvSection,
    /// Scope of the row (for example `specimen` or `cell[0,0,0]`).
    pub scope: String,
    /// Metric or parameter name.
    pub metric: String,
    /// Typed value.
    pub value: CsvValue,
    /// Unit label, or empty when dimensionless.
    pub unit: String,
    /// Optional note; may be empty.
    pub note: String,
}

impl CsvRecord {
    /// Builds a numeric record.
    pub fn number(
        section: CsvSection,
        scope: impl Into<String>,
        metric: impl Into<String>,
        value: f64,
        unit: impl Into<String>,
        note: impl Into<String>,
    ) -> Self {
        Self {
            section,
            scope: scope.into(),
            metric: metric.into(),
            value: CsvValue::Number(value),
            unit: unit.into(),
            note: note.into(),
        }
    }

    /// Builds a boolean record.
    pub fn boolean(
        section: CsvSection,
        scope: impl Into<String>,
        metric: impl Into<String>,
        value: bool,
        note: impl Into<String>,
    ) -> Self {
        Self {
            section,
            scope: scope.into(),
            metric: metric.into(),
            value: CsvValue::Bool(value),
            unit: String::new(),
            note: note.into(),
        }
    }

    /// Builds a text record.
    pub fn text(
        section: CsvSection,
        scope: impl Into<String>,
        metric: impl Into<String>,
        value: impl Into<String>,
        unit: impl Into<String>,
        note: impl Into<String>,
    ) -> Self {
        Self {
            section,
            scope: scope.into(),
            metric: metric.into(),
            value: CsvValue::Text(value.into()),
            unit: unit.into(),
            note: note.into(),
        }
    }
}

/// CSV writing options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvOptions {
    /// Sections to include; emitted in canonical order regardless of the order
    /// given here. Defaults to all three sections.
    pub sections: Vec<CsvSection>,
}

impl Default for CsvOptions {
    fn default() -> Self {
        Self {
            sections: CsvSection::all().to_vec(),
        }
    }
}

impl CsvOptions {
    /// Returns options that emit only the given sections.
    pub fn with_sections(sections: impl IntoIterator<Item = CsvSection>) -> Self {
        Self {
            sections: sections.into_iter().collect(),
        }
    }
}

/// Typed CSV formatting failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvError {
    /// A required text field was empty.
    EmptyField {
        /// Zero-based record index in the input slice.
        record: usize,
        /// Field name.
        field: &'static str,
    },
    /// A numeric value was NaN or infinite.
    NonFiniteNumber {
        /// Zero-based record index in the input slice.
        record: usize,
        /// Metric name for context.
        metric: String,
    },
}

impl fmt::Display for CsvError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyField { record, field } => {
                write!(formatter, "CSV record {record} has an empty {field}")
            }
            Self::NonFiniteNumber { record, metric } => {
                write!(
                    formatter,
                    "CSV record {record} (`{metric}`) is not a finite number"
                )
            }
        }
    }
}

impl std::error::Error for CsvError {}

/// Formats one finite number as fixed nine-decimal text with `-0` normalised.
///
/// # Errors
///
/// Returns [`CsvError::NonFiniteNumber`] for NaN or infinity.
pub fn format_csv_number(value: f64, record: usize, metric: &str) -> Result<String, CsvError> {
    if !value.is_finite() {
        return Err(CsvError::NonFiniteNumber {
            record,
            metric: metric.to_owned(),
        });
    }
    let normalised = if value == 0.0 { 0.0 } else { value };
    let mut text = format!("{normalised:.9}");
    if text.starts_with('-')
        && text
            .chars()
            .skip(1)
            .all(|character| character == '0' || character == '.')
    {
        // A tiny negative value rounded to zero must not print `-0.000000000`.
        text.remove(0);
    }
    Ok(text)
}

fn quote(text: &str) -> String {
    let needs_quotes = text
        .chars()
        .any(|character| matches!(character, ',' | '"' | '\r' | '\n'));
    if needs_quotes {
        let mut quoted = String::with_capacity(text.len() + 2);
        quoted.push('"');
        for character in text.chars() {
            if character == '"' {
                quoted.push('"');
            }
            quoted.push(character);
        }
        quoted.push('"');
        quoted
    } else {
        text.to_owned()
    }
}

/// Writes deterministic versioned CSV text for the given records.
///
/// Records not selected by `options.sections` are skipped; selected records are
/// emitted in canonical section order and input order within each section.
///
/// # Errors
///
/// Returns [`CsvError::EmptyField`] when `scope`, `metric` or a text value is
/// empty, and [`CsvError::NonFiniteNumber`] for a NaN or infinite number. The
/// record index in the error is the index in `records`.
pub fn write_csv(records: &[CsvRecord], options: &CsvOptions) -> Result<String, CsvError> {
    let mut output = String::new();
    output.push_str(CSV_HEADER);
    output.push('\n');
    for section in CsvSection::all() {
        if !options.sections.contains(&section) {
            continue;
        }
        for (record_index, record) in records.iter().enumerate() {
            if record.section != section {
                continue;
            }
            if record.scope.is_empty() {
                return Err(CsvError::EmptyField {
                    record: record_index,
                    field: "scope",
                });
            }
            if record.metric.is_empty() {
                return Err(CsvError::EmptyField {
                    record: record_index,
                    field: "metric",
                });
            }
            let value = match &record.value {
                CsvValue::Number(number) => {
                    format_csv_number(*number, record_index, &record.metric)?
                }
                CsvValue::Bool(flag) => {
                    if *flag {
                        "true".to_owned()
                    } else {
                        "false".to_owned()
                    }
                }
                CsvValue::Text(text) => {
                    if text.is_empty() {
                        return Err(CsvError::EmptyField {
                            record: record_index,
                            field: "value",
                        });
                    }
                    quote(text)
                }
            };
            output.push_str(&CSV_VERSION.to_string());
            output.push(',');
            output.push_str(section.as_str());
            output.push(',');
            output.push_str(&quote(&record.scope));
            output.push(',');
            output.push_str(&quote(&record.metric));
            output.push(',');
            output.push_str(&value);
            output.push(',');
            output.push_str(&quote(&record.unit));
            output.push(',');
            output.push_str(&quote(&record.note));
            output.push('\n');
        }
    }
    Ok(output)
}
