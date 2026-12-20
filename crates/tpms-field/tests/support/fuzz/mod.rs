// SPDX-License-Identifier: Apache-2.0

//! Deterministic, dependency-free fuzz harness for the parser and printer.
//!
//! P1-05 asks for 10 minutes of parser and printer fuzzing with no panic. The
//! pinned toolchain has no `cargo-fuzz` and the workspace forbids new
//! dependencies without explicit approval, so the targets share this small
//! standard-library harness (decision D-014). Inputs are generated from a
//! seeded `SplitMix64` stream: fixed seeds and iteration counts replay a run
//! exactly.

mod parser;
mod printer;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::time::{Duration, Instant};

pub use parser::ParserStats;
pub use printer::PrinterStats;

/// Maximum generated source length in bytes; larger inputs are truncated.
const MAX_INPUT_LEN: usize = 8192;

/// Seeded `SplitMix64` generator; the same seed always yields the same cases.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Creates a generator from `seed`.
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Returns the next 64-bit output.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    /// Returns a value in `0..upper`, or 0 when `upper <= 1`.
    pub fn below(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        let upper = u64::try_from(upper).unwrap_or(u64::MAX);
        let value = self.next_u64() % upper;
        usize::try_from(value).unwrap_or(0)
    }

    /// Returns `true` with probability `numerator / 256`.
    pub fn chance(&mut self, numerator: u64) -> bool {
        self.next_u64() % 256 < numerator
    }

    /// Picks an element from a non-empty slice.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    /// Returns a value in `low..=high`.
    pub fn range_i32(&mut self, low: i32, high: i32) -> i32 {
        let span = i64::from(high) - i64::from(low) + 1;
        let span = u64::try_from(span).unwrap_or(1);
        let offset = self.next_u64() % span;
        let offset = i64::try_from(offset).unwrap_or(0);
        i32::try_from(i64::from(low) + offset).unwrap_or(low)
    }
}

/// Counters collected by one target run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// Total iterations attempted across the selected targets.
    pub iterations: u64,
    /// Parser counters (zero when only the printer target ran).
    pub parser: ParserStats,
    /// Printer counters (zero when only the parser target ran).
    pub printer: PrinterStats,
}

/// One failing iteration: the seeded case and why it failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Target name (`parser` or `printer`).
    pub target: &'static str,
    /// Run seed; pass it to `--seed` together with `iteration + 1`.
    pub seed: u64,
    /// Zero-based iteration index of the failure.
    pub iteration: u64,
    /// Short description of the generated case.
    pub input: String,
    /// Property failure text or panic message.
    pub detail: String,
}

/// Options for one target run.
#[derive(Debug, Clone, Copy)]
pub struct RunOptions {
    /// Seed for the input generator.
    pub seed: u64,
    /// Stop after this many iterations when set.
    pub iterations: Option<u64>,
    /// Stop once this much wall time has elapsed when set.
    pub duration: Option<Duration>,
    /// How often to call `progress`; `None` disables progress output.
    pub progress_interval: Option<Duration>,
    /// Optional progress callback.
    pub progress: Option<fn(&str, &Stats, Duration)>,
}

impl RunOptions {
    /// Options for a deterministic iteration-bounded run.
    pub fn for_iterations(seed: u64, iterations: u64) -> Self {
        Self {
            seed,
            iterations: Some(iterations),
            duration: None,
            progress_interval: None,
            progress: None,
        }
    }

    /// Options for a wall-clock-bounded run.
    pub fn for_duration(seed: u64, duration: Duration) -> Self {
        Self {
            seed,
            iterations: None,
            duration: Some(duration),
            progress_interval: None,
            progress: None,
        }
    }
}

/// Result of one target run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Target name.
    pub target: &'static str,
    /// Run seed.
    pub seed: u64,
    /// Collected counters.
    pub stats: Stats,
    /// Wall time spent.
    pub elapsed: Duration,
    /// Empty on success; at most one failure because a run stops at the first.
    pub failures: Vec<Failure>,
}

type Step = fn(&mut Rng, &mut Stats, &mut String) -> Result<(), String>;

/// Runs the parser target.
pub fn run_parser(options: RunOptions) -> Report {
    run_target("parser", options, parser::step)
}

/// Runs the printer target.
pub fn run_printer(options: RunOptions) -> Report {
    run_target("printer", options, printer::step)
}

/// Checks a generated parser input and records its outcome.
pub fn run_parser_iterations(seed: u64, iterations: u64) -> Report {
    run_parser(RunOptions::for_iterations(seed, iterations))
}

/// Checks generated printer cases and records their outcome.
pub fn run_printer_iterations(seed: u64, iterations: u64) -> Report {
    run_printer(RunOptions::for_iterations(seed, iterations))
}

fn run_target(target: &'static str, options: RunOptions, step: Step) -> Report {
    let start = Instant::now();
    let mut rng = Rng::new(options.seed);
    let mut stats = Stats::default();
    let mut failures = Vec::new();
    let mut next_progress = options.progress_interval;
    let mut iteration: u64 = 0;

    loop {
        if options.iterations.is_some_and(|limit| iteration >= limit) {
            break;
        }
        let elapsed = start.elapsed();
        if options.duration.is_some_and(|limit| elapsed >= limit) {
            break;
        }
        if options.iterations.is_none() && options.duration.is_none() {
            break;
        }

        let mut context = String::new();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            step(&mut rng, &mut stats, &mut context)
        }));
        stats.iterations += 1;

        let failure = match outcome {
            Ok(Ok(())) => None,
            Ok(Err(detail)) => Some((context.clone(), detail)),
            Err(payload) => Some((
                context.clone(),
                format!("panic: {}", panic_message(payload.as_ref())),
            )),
        };
        if let Some((input, detail)) = failure {
            failures.push(Failure {
                target,
                seed: options.seed,
                iteration,
                input,
                detail,
            });
            break;
        }
        iteration += 1;

        if let (Some(interval), Some(callback)) = (options.progress_interval, options.progress)
            && !interval.is_zero()
        {
            let elapsed = start.elapsed();
            if next_progress.is_some_and(|next| elapsed >= next) {
                callback(target, &stats, elapsed);
                while next_progress.is_some_and(|next| elapsed >= next) {
                    next_progress = next_progress.and_then(|next| next.checked_add(interval));
                }
            }
        }
    }

    Report {
        target,
        seed: options.seed,
        stats,
        elapsed: start.elapsed(),
        failures,
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        String::from("non-string panic payload")
    }
}

/// Truncates a string to at most `max_chars` characters for reporting.
pub fn preview(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

/// Formats a report for stdout.
pub fn format_report(report: &Report) -> String {
    let elapsed = report.elapsed.as_secs_f64();
    if let Some(failure) = report.failures.first() {
        return format!(
            "RESULT: FAIL target={} seed={} iteration={} elapsed_secs={elapsed:.1}\n  replay: --seed {} --iterations {}\n  input={:?}\n  detail={}",
            report.target,
            report.seed,
            failure.iteration,
            failure.seed,
            failure.iteration + 1,
            preview(&failure.input, 600),
            failure.detail,
        );
    }
    let stats = &report.stats;
    let counters = if report.target == "parser" {
        format!(
            "parse_ok={} parse_err={} roundtrip_ok={}",
            stats.parser.parse_ok, stats.parser.parse_err, stats.parser.roundtrip_ok
        )
    } else {
        let p = &stats.printer;
        format!(
            "print_ok={} print_err={} roundtrip_ok={} unknown={} non_finite={} negative={} missing_param={} invalid_param={} duplicate_param={} unsupported_node={} malformed_graph={}",
            p.print_ok,
            p.print_err,
            p.roundtrip_ok,
            p.unknown,
            p.non_finite,
            p.negative,
            p.missing_param,
            p.invalid_param,
            p.duplicate_param,
            p.unsupported_node,
            p.malformed_graph,
        )
    };
    format!(
        "RESULT: PASS target={} seed={} elapsed_secs={elapsed:.1} iterations={} {counters} failures=0",
        report.target, report.seed, stats.iterations,
    )
}

fn print_progress(target: &str, stats: &Stats, elapsed: Duration) {
    println!(
        "[{target}] elapsed={:.1}s iterations={}",
        elapsed.as_secs_f64(),
        stats.iterations
    );
}

enum TargetChoice {
    Parser,
    Printer,
    Both,
}

struct Cli {
    target: TargetChoice,
    seed: u64,
    iterations: Option<u64>,
    duration: Option<Duration>,
    progress_interval: Option<Duration>,
    quiet: bool,
}

fn parse_cli(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
    let mut target = TargetChoice::Both;
    let mut seed = 0_u64;
    let mut iterations = None;
    let mut duration_secs = None;
    let mut progress_secs = 30_u64;
    let mut quiet = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "parser" => target = TargetChoice::Parser,
            "printer" => target = TargetChoice::Printer,
            "both" => target = TargetChoice::Both,
            "--seed" => {
                let value = args.next().ok_or("--seed needs a value")?;
                seed = value
                    .parse()
                    .map_err(|_| format!("invalid seed `{value}`"))?;
            }
            "--iterations" => {
                let value = args.next().ok_or("--iterations needs a value")?;
                let count: u64 = value
                    .parse()
                    .map_err(|_| format!("invalid iteration count `{value}`"))?;
                iterations = Some(count);
            }
            "--duration-secs" => {
                let value = args.next().ok_or("--duration-secs needs a value")?;
                let secs: u64 = value
                    .parse()
                    .map_err(|_| format!("invalid duration `{value}`"))?;
                duration_secs = Some(secs);
            }
            "--progress-secs" => {
                let value = args.next().ok_or("--progress-secs needs a value")?;
                progress_secs = value
                    .parse()
                    .map_err(|_| format!("invalid progress interval `{value}`"))?;
            }
            "--quiet" => quiet = true,
            "--help" | "-h" => return Err(String::from("help")),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    if iterations.is_none() && duration_secs.is_none() {
        duration_secs = Some(600);
    }
    let duration = duration_secs.map(Duration::from_secs);
    let progress_interval = if quiet || progress_secs == 0 {
        None
    } else {
        Some(Duration::from_secs(progress_secs))
    };
    Ok(Cli {
        target,
        seed,
        iterations,
        duration,
        progress_interval,
        quiet,
    })
}

fn usage() {
    println!(
        "usage: fuzz [parser|printer|both] [--seed N] [--iterations N] [--duration-secs N] [--progress-secs N] [--quiet]\n\
         default: both targets for 600 seconds each; a run stops at the first failure\n\
         replay: use the seed and `--iterations <failing iteration + 1>` printed in the failure"
    );
}

/// Parses command-line arguments, runs the selected target(s), prints the
/// result and returns a process exit code (0 pass, 1 failure, 2 usage).
pub fn cli_main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let cli = match parse_cli(args) {
        Ok(cli) => cli,
        Err(message) => {
            if message == "help" {
                usage();
                return ExitCode::SUCCESS;
            }
            eprintln!("error: {message}");
            usage();
            return ExitCode::from(2);
        }
    };
    let progress = if cli.quiet {
        None
    } else {
        Some(print_progress as fn(&str, &Stats, Duration))
    };
    let options = RunOptions {
        seed: cli.seed,
        iterations: cli.iterations,
        duration: cli.duration,
        progress_interval: cli.progress_interval,
        progress,
    };
    if !cli.quiet {
        match (cli.iterations, cli.duration) {
            (Some(iterations), _) => {
                println!("fuzz seed={} iterations={iterations}", cli.seed);
            }
            (None, Some(duration)) => {
                println!(
                    "fuzz seed={} duration_secs={}",
                    cli.seed,
                    duration.as_secs()
                );
            }
            (None, None) => {}
        }
    }
    let mut failed = false;
    let mut run = |report: Report| -> bool {
        println!("{}", format_report(&report));
        let passed = report.failures.is_empty();
        failed = failed || !passed;
        passed
    };
    match cli.target {
        TargetChoice::Parser => {
            run(run_parser(options));
        }
        TargetChoice::Printer => {
            run(run_printer(options));
        }
        TargetChoice::Both => {
            if run(run_parser(options)) {
                run(run_printer(options));
            }
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
