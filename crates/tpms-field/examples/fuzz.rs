// SPDX-License-Identifier: Apache-2.0

//! Dependency-free seeded fuzz harness for the formula parser and printer
//! (P1-05, decision D-014).
//!
//! Usage:
//!
//! ```text
//! cargo run -p tpms-field --release --example fuzz -- parser --duration-secs 600 --seed 1
//! cargo run -p tpms-field --release --example fuzz -- printer --duration-secs 600 --seed 1
//! ```
//!
//! The run prints a `RESULT: PASS ...` line with seed, elapsed seconds,
//! iterations and outcome counters, or `RESULT: FAIL ...` with the replay
//! command for the first failing case.

#[allow(dead_code)]
#[path = "../tests/support/fuzz/mod.rs"]
mod fuzz;

use std::process::ExitCode;

fn main() -> ExitCode {
    fuzz::cli_main(std::env::args().skip(1))
}
