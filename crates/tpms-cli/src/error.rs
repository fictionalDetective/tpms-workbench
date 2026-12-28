// SPDX-License-Identifier: Apache-2.0

//! Typed command-line failure classes and exit codes.

use std::fmt;

/// Why a `tpms-cli` invocation did not complete an export.
#[derive(Debug)]
pub enum CliError {
    /// Invalid arguments or formula/parameter binding; exit code 2.
    Usage(String),
    /// Geometry, fit, validation, STEP, report or I/O failure; exit code 1.
    Failure(String),
}

impl CliError {
    /// Process exit code for this failure class.
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Failure(_) => 1,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) | Self::Failure(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CliError {}
