// SPDX-License-Identifier: Apache-2.0

//! P1-05: deterministic fuzz-harness self-tests.
//!
//! Short seeded runs must cover both accepted and rejected inputs, all printer
//! error variants and printable round trips without a property failure or panic.
//! Wall-clock runs use the same loop as the 10-minute acceptance sessions.

#[allow(dead_code)]
#[path = "support/fuzz/mod.rs"]
mod fuzz;

use std::time::Duration;

use fuzz::{
    RunOptions, Stats, format_report, run_parser, run_parser_iterations, run_printer,
    run_printer_iterations,
};

const PARSER_SEED: u64 = 0x5EED_0001;
const PRINTER_SEED: u64 = 0x5EED_0002;
const SHORT_ITERATIONS: u64 = 1200;

#[test]
fn parser_fuzz_short_run_covers_acceptance_rejection_and_roundtrips() {
    let report = run_parser_iterations(PARSER_SEED, SHORT_ITERATIONS);
    assert!(
        report.failures.is_empty(),
        "parser fuzz failed:\n{}",
        format_report(&report)
    );
    assert_eq!(report.stats.iterations, SHORT_ITERATIONS);
    assert_eq!(report.target, "parser");
    let stats = &report.stats.parser;
    assert!(stats.parse_ok > 0, "no successful parses: {stats:?}");
    assert!(stats.parse_err > 0, "no rejected inputs: {stats:?}");
    assert!(stats.roundtrip_ok > 0, "no round trips: {stats:?}");
    assert!(stats.roundtrip_ok <= stats.parse_ok);
}

#[test]
fn printer_fuzz_short_run_covers_every_error_variant_and_roundtrips() {
    let report = run_printer_iterations(PRINTER_SEED, SHORT_ITERATIONS);
    assert!(
        report.failures.is_empty(),
        "printer fuzz failed:\n{}",
        format_report(&report)
    );
    assert_eq!(report.stats.iterations, SHORT_ITERATIONS);
    assert_eq!(report.target, "printer");
    let stats = &report.stats.printer;
    assert!(stats.print_ok > 0, "no printed outputs: {stats:?}");
    assert!(stats.print_err > 0, "no typed errors: {stats:?}");
    assert!(stats.roundtrip_ok > 0, "no round trips: {stats:?}");
    assert!(stats.unknown > 0, "UnknownExpr not covered: {stats:?}");
    assert!(
        stats.non_finite > 0,
        "NonFiniteConstant not covered: {stats:?}"
    );
    assert!(
        stats.negative > 0,
        "NegativeConstant not covered: {stats:?}"
    );
    assert!(
        stats.missing_param > 0,
        "MissingParameter not covered: {stats:?}"
    );
    assert!(
        stats.invalid_param > 0,
        "InvalidParameterName not covered: {stats:?}"
    );
    assert!(
        stats.duplicate_param > 0,
        "DuplicateParameterName not covered: {stats:?}"
    );
    assert!(
        stats.unsupported_node > 0,
        "UnsupportedNode not covered: {stats:?}"
    );
    assert!(
        stats.malformed_graph > 0,
        "MalformedGraph not covered: {stats:?}"
    );
}

#[test]
fn fuzz_runs_are_deterministic_for_a_seed_and_iteration_count() {
    let first = run_parser_iterations(PARSER_SEED, 200);
    let second = run_parser_iterations(PARSER_SEED, 200);
    assert_eq!(first.stats, second.stats);
    assert!(first.failures.is_empty(), "{}", format_report(&first));
    assert!(second.failures.is_empty(), "{}", format_report(&second));

    let first = run_printer_iterations(PRINTER_SEED, 200);
    let second = run_printer_iterations(PRINTER_SEED, 200);
    assert_eq!(first.stats, second.stats);
    assert!(first.failures.is_empty(), "{}", format_report(&first));
    assert!(second.failures.is_empty(), "{}", format_report(&second));
}

#[test]
fn wall_clock_runs_use_the_same_loop_and_report_pass() {
    let options = RunOptions::for_duration(PARSER_SEED, Duration::from_millis(25));
    let parser = run_parser(options);
    assert!(parser.failures.is_empty(), "{}", format_report(&parser));
    assert!(parser.stats.iterations > 0);
    assert!(parser.stats.parser.parse_ok > 0);
    assert!(format_report(&parser).starts_with("RESULT: PASS target=parser"));

    let options = RunOptions::for_duration(PRINTER_SEED, Duration::from_millis(25));
    let printer = run_printer(options);
    assert!(printer.failures.is_empty(), "{}", format_report(&printer));
    assert!(printer.stats.iterations > 0);
    assert!(printer.stats.printer.print_ok > 0);
    assert!(format_report(&printer).starts_with("RESULT: PASS target=printer"));
}

#[test]
fn stats_default_is_zero_and_reports_include_counters() {
    let stats = Stats::default();
    assert_eq!(stats.iterations, 0);
    assert_eq!(stats.parser, fuzz::ParserStats::default());
    assert_eq!(stats.printer, fuzz::PrinterStats::default());

    let report = run_parser_iterations(PARSER_SEED, 10);
    let text = format_report(&report);
    assert!(text.contains("target=parser"));
    assert!(text.contains("parse_ok="));
    assert!(text.contains("failures=0"));
}
