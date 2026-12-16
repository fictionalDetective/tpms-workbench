// SPDX-License-Identifier: Apache-2.0

//! Build automation for the workspace.
//!
//! The gate is `cargo xtask check`. Its output contract:
//!
//! - one `PASS <stage>` line per stage that passed;
//! - on failure `FAIL <stage>`, the first 40 lines of the problem, the log path,
//!   and exit code 1;
//! - the full text of every failure is written to `target/xtask/check.log`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};

const LOG_DIR: &str = "target/xtask";
const CHECK_LOG: &str = "target/xtask/check.log";
const LAST_FAIL: &str = "target/xtask/last-fail.txt";
const HEAD_LINES: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Fmt,
    Clippy,
    Test,
    Deny,
    Doc,
}

impl Stage {
    const ALL: [Self; 5] = [Self::Fmt, Self::Clippy, Self::Test, Self::Deny, Self::Doc];

    const fn name(self) -> &'static str {
        match self {
            Self::Fmt => "fmt",
            Self::Clippy => "clippy",
            Self::Test => "test",
            Self::Deny => "deny",
            Self::Doc => "doc",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.name() == name)
    }

    fn command(self) -> Command {
        let cargo = env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
        let mut cmd = Command::new(cargo);
        match self {
            Self::Fmt => {
                cmd.args(["fmt", "--all", "--check"]);
            }
            Self::Clippy => {
                cmd.args([
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ]);
            }
            Self::Test => {
                if nextest_available() {
                    cmd.args(["nextest", "run", "--workspace", "--no-tests=pass"]);
                } else {
                    cmd.args(["test", "--workspace"]);
                }
            }
            Self::Deny => {
                cmd.args(["deny", "check"]);
            }
            Self::Doc => {
                cmd.args(["doc", "--workspace", "--no-deps"]);
            }
        }
        cmd
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Check,
    Quick,
    Full,
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        print_usage();
        return ExitCode::from(2);
    };

    let flags: Vec<String> = args.collect();
    match command.as_str() {
        "ci" => gate(Mode::Full),
        "help" | "--help" | "-h" => {
            print_usage();
            ExitCode::SUCCESS
        }
        "check" => match parse_mode(&flags) {
            Ok(mode) => gate(mode),
            Err(message) => {
                eprintln!("{message}");
                ExitCode::from(2)
            }
        },
        other => {
            if let Some(stage) = Stage::parse(other) {
                gate_stages(&[stage])
            } else {
                eprintln!("unknown command: {other}");
                print_usage();
                ExitCode::from(2)
            }
        }
    }
}

fn print_usage() {
    println!("cargo xtask <command> [flags]");
    println!();
    println!("  check             fmt + clippy + test (the gate)");
    println!("  check --quick     re-run only the stage that failed last time");
    println!("  check --full      check + deny + doc");
    println!("  ci                alias for check --full");
    println!("  fmt|clippy|test|deny|doc   run one stage");
    println!();
    println!("Failures print {HEAD_LINES} lines and are logged to {CHECK_LOG}.");
}

fn parse_mode(flags: &[String]) -> Result<Mode, String> {
    flags
        .iter()
        .try_fold(Mode::Check, |_mode, flag| match flag.as_str() {
            "--quick" => Ok(Mode::Quick),
            "--full" => Ok(Mode::Full),
            other => Err(format!("unknown flag: {other}")),
        })
}

fn gate(mode: Mode) -> ExitCode {
    let stages = match mode {
        Mode::Check => vec![Stage::Fmt, Stage::Clippy, Stage::Test],
        Mode::Full => Stage::ALL.to_vec(),
        Mode::Quick => {
            let recorded = read_last_fail();
            if recorded.is_empty() {
                vec![Stage::Fmt, Stage::Clippy, Stage::Test]
            } else {
                recorded
            }
        }
    };
    gate_stages(&stages)
}

fn gate_stages(stages: &[Stage]) -> ExitCode {
    let log_path = PathBuf::from(CHECK_LOG);
    let mut failures: Vec<(Stage, String)> = Vec::new();

    for stage in stages {
        match stage.command().output() {
            Ok(output) if output.status.success() => {
                let detail = pass_detail(*stage, &merged(&output));
                println!("PASS {}{}", stage.name(), render_detail(detail));
            }
            Ok(output) => failures.push((*stage, merged(&output))),
            Err(err) => failures.push((*stage, format!("could not run cargo: {err}"))),
        }
    }

    if failures.is_empty() {
        if let Err(err) = clear_last_fail() {
            eprintln!("could not clear {LAST_FAIL}: {err}");
        }
        println!("gate: PASS ({})", plural(stages.len()));
        return ExitCode::SUCCESS;
    }

    print!("{}", render_failures(&failures, stages.len(), &log_path));
    if let Err(err) = write_log(&failures, &log_path) {
        eprintln!("could not write {}: {err}", log_path.display());
    }
    if let Err(err) = record_last_fail(&failures) {
        eprintln!("could not write {LAST_FAIL}: {err}");
    }
    ExitCode::from(1)
}

fn merged(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text
}

/// A short, honest detail line for a passing stage: the test count, so that
/// "six tests passed" and "nothing ran" never look the same.
fn pass_detail(stage: Stage, output: &str) -> Option<String> {
    if stage != Stage::Test {
        return None;
    }
    output.lines().map(str::trim).find_map(|line| {
        if let Some((_, rest)) = line.split_once(']') {
            let rest = rest.trim();
            if rest.contains("tests run:") {
                return Some(rest.to_string());
            }
        }
        line.starts_with("test result:").then(|| line.to_string())
    })
}

fn render_detail(detail: Option<String>) -> String {
    detail.map_or_else(String::new, |text| format!(" ({text})"))
}

fn plural(stages: usize) -> String {
    if stages == 1 {
        String::from("1 stage")
    } else {
        format!("{stages} stages")
    }
}

fn render_failures(failures: &[(Stage, String)], total: usize, log: &Path) -> String {
    let blocks: String = failures
        .iter()
        .map(|(stage, text)| render_failure(*stage, text, log))
        .collect();
    format!(
        "{blocks}gate: FAIL ({} of {})\n",
        failures.len(),
        plural(total)
    )
}

fn render_failure(stage: Stage, output: &str, log: &Path) -> String {
    let lines: Vec<&str> = output.lines().collect();
    let kept = lines.len().min(HEAD_LINES);
    let omitted = lines.len() - kept;

    let mut head = String::new();
    for line in &lines[..kept] {
        head.push_str("  ");
        head.push_str(line);
        head.push('\n');
    }
    let tail = if omitted == 0 {
        String::new()
    } else {
        format!("  ... {omitted} more lines\n")
    };
    format!(
        "FAIL {}\n{head}{tail}  log: {}\n",
        stage.name(),
        log.display()
    )
}

fn write_log(failures: &[(Stage, String)], log: &Path) -> std::io::Result<()> {
    fs::create_dir_all(LOG_DIR)?;
    let mut text = String::new();
    for (stage, body) in failures {
        text.push_str("===== FAIL ");
        text.push_str(stage.name());
        text.push_str(" =====\n");
        text.push_str(body);
        text.push_str(if body.ends_with('\n') { "\n" } else { "\n\n" });
    }
    fs::write(log, text)
}

fn record_last_fail(failures: &[(Stage, String)]) -> std::io::Result<()> {
    fs::create_dir_all(LOG_DIR)?;
    let names: Vec<&str> = failures.iter().map(|(stage, _)| stage.name()).collect();
    fs::write(LAST_FAIL, names.join("\n"))
}

fn clear_last_fail() -> std::io::Result<()> {
    match fs::remove_file(LAST_FAIL) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn read_last_fail() -> Vec<Stage> {
    fs::read_to_string(LAST_FAIL).map_or_else(
        |_| Vec::new(),
        |text| text.lines().filter_map(Stage::parse).collect(),
    )
}

fn nextest_available() -> bool {
    let cargo = env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    Command::new(cargo)
        .args(["nextest", "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_line_is_exact() {
        assert_eq!(format!("PASS {}", Stage::Clippy.name()), "PASS clippy");
    }

    #[test]
    fn failures_render_head_and_log_path() {
        let body = (1..=50)
            .map(|n| format!("error line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let log = Path::new("target/xtask/check.log");
        let rendered = render_failure(Stage::Test, &body, log);

        assert!(rendered.starts_with("FAIL test\n"), "{rendered}");
        assert!(rendered.contains("  error line 1\n"), "{rendered}");
        assert!(rendered.contains("  error line 40\n"), "{rendered}");
        assert!(!rendered.contains("error line 41"), "{rendered}");
        assert!(rendered.contains("  ... 10 more lines\n"), "{rendered}");
        assert!(
            rendered.contains("  log: target/xtask/check.log\n"),
            "{rendered}"
        );
    }

    #[test]
    fn short_failures_are_not_truncated() {
        let rendered = render_failure(Stage::Fmt, "a\nb", Path::new("l"));
        assert!(rendered.contains("  a\n  b\n"), "{rendered}");
        assert!(!rendered.contains("more lines"), "{rendered}");
    }

    #[test]
    fn summary_reports_the_failing_fraction() {
        let failures = vec![(Stage::Clippy, String::from("boom"))];
        let rendered = render_failures(&failures, 3, Path::new("l"));
        assert!(
            rendered.ends_with("gate: FAIL (1 of 3 stages)\n"),
            "{rendered}"
        );
    }

    #[test]
    fn pass_detail_reports_nextest_counts() {
        let output =
            "   Compiling xtask\n     Summary [   0.1s] 6 tests run: 6 passed, 0 skipped\n";
        assert_eq!(
            pass_detail(Stage::Test, output),
            Some(String::from("6 tests run: 6 passed, 0 skipped"))
        );
    }

    #[test]
    fn pass_detail_reports_cargo_test_counts() {
        let output = "test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured\n";
        assert_eq!(
            pass_detail(Stage::Test, output),
            Some(String::from(
                "test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured"
            ))
        );
    }

    #[test]
    fn pass_detail_is_only_for_the_test_stage() {
        assert_eq!(pass_detail(Stage::Fmt, "6 tests run: 6 passed"), None);
        assert_eq!(render_detail(None), "");
        assert_eq!(
            render_detail(Some(String::from("1 test run: 1 passed"))),
            " (1 test run: 1 passed)"
        );
    }

    #[test]
    fn plural_agrees_with_the_count() {
        assert_eq!(plural(1), "1 stage");
        assert_eq!(plural(3), "3 stages");
    }

    #[test]
    fn stage_names_round_trip() {
        for stage in Stage::ALL {
            assert_eq!(Stage::parse(stage.name()), Some(stage));
        }
        assert_eq!(Stage::parse("nope"), None);
    }

    #[test]
    fn modes_parse_and_reject_unknown_flags() {
        assert_eq!(parse_mode(&[]), Ok(Mode::Check));
        assert_eq!(parse_mode(&[String::from("--quick")]), Ok(Mode::Quick));
        assert_eq!(parse_mode(&[String::from("--full")]), Ok(Mode::Full));
        assert!(parse_mode(&[String::from("--wat")]).is_err());
    }
}
