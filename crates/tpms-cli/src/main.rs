// SPDX-License-Identifier: Apache-2.0

//! `tpms-cli`: formula or preset in, deterministic STEP and statistics out.

mod args;
mod error;
mod pipeline;
mod prepare;
mod report;
mod sha256;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use args::{HELP, Options, ParseOutcome, VERSION, parse_args};
use error::CliError;
use pipeline::{ExportOutcome, run_export};
use report::{render_report, render_summary};

fn io_failure(action: &str, path: &Path, source: &io::Error) -> CliError {
    CliError::Failure(format!(
        "I/O error while {action} {}: {source}",
        path.display()
    ))
}

fn temp_sibling(path: &Path, tag: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{tag}-{}", std::process::id()));
    PathBuf::from(name)
}

fn remove_if_present(path: &Path) {
    drop(fs::remove_file(path));
}

fn write_report_and_step(
    step_path: &Path,
    report_path: Option<&Path>,
    step_bytes: &[u8],
    report_bytes: Option<&[u8]>,
) -> Result<(), CliError> {
    let step_temp = temp_sibling(step_path, "step-tmp");
    fs::write(&step_temp, step_bytes)
        .map_err(|source| io_failure("write temporary STEP for", step_path, &source))?;
    let Some(report_path) = report_path else {
        if let Err(source) = fs::rename(&step_temp, step_path) {
            remove_if_present(&step_temp);
            return Err(io_failure("write STEP to", step_path, &source));
        }
        return Ok(());
    };
    let Some(report_bytes) = report_bytes else {
        remove_if_present(&step_temp);
        return Err(CliError::Failure(String::from(
            "internal error: report path requested without report bytes",
        )));
    };
    let report_temp = temp_sibling(report_path, "report-tmp");
    if let Err(source) = fs::write(&report_temp, report_bytes) {
        remove_if_present(&step_temp);
        return Err(io_failure(
            "write temporary report for",
            report_path,
            &source,
        ));
    }
    if let Err(source) = fs::rename(&step_temp, step_path) {
        remove_if_present(&step_temp);
        remove_if_present(&report_temp);
        return Err(io_failure("write STEP to", step_path, &source));
    }
    if let Err(source) = fs::rename(&report_temp, report_path) {
        remove_if_present(&report_temp);
        return Err(io_failure("write report to", report_path, &source));
    }
    Ok(())
}

fn run_command(options: &Options) -> Result<(), CliError> {
    let outcome: ExportOutcome = run_export(options)?;
    let report_text = match options.report_path.as_ref() {
        Some(_) => Some(render_report(&outcome).map_err(CliError::Failure)?),
        None => None,
    };
    write_report_and_step(
        &options.step_path,
        options.report_path.as_deref(),
        outcome.step_text.as_bytes(),
        report_text.as_deref().map(str::as_bytes),
    )?;
    print!(
        "{}",
        render_summary(&outcome, &options.step_path, options.report_path.as_deref())
    );
    Ok(())
}

fn execute() -> Result<(), CliError> {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    match parse_args(arguments).map_err(CliError::Usage)? {
        ParseOutcome::Help => {
            print!("{HELP}");
            Ok(())
        }
        ParseOutcome::Version => {
            println!("{VERSION}");
            Ok(())
        }
        ParseOutcome::Run(options) => run_command(&options),
    }
}

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tpms-cli: {error}");
            if matches!(error, CliError::Usage(_)) {
                eprintln!("Try 'tpms-cli --help' for usage.");
            }
            ExitCode::from(error.exit_code())
        }
    }
}
