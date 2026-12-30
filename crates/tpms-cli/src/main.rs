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

fn write_outputs(outputs: &[(&Path, &[u8])]) -> Result<(), CliError> {
    let mut temps: Vec<(&Path, PathBuf)> = Vec::with_capacity(outputs.len());
    for (index, (path, bytes)) in outputs.iter().enumerate() {
        let temp = temp_sibling(path, &format!("out{index}-tmp"));
        if let Err(source) = fs::write(&temp, bytes) {
            remove_if_present(&temp);
            for (_, written) in &temps {
                remove_if_present(written);
            }
            return Err(io_failure("write temporary output for", path, &source));
        }
        temps.push((path, temp));
    }
    for (index, (path, temp)) in temps.iter().enumerate() {
        if let Err(source) = fs::rename(temp, path) {
            for (_, remaining) in temps.iter().skip(index) {
                remove_if_present(remaining);
            }
            return Err(io_failure("write output to", path, &source));
        }
    }
    Ok(())
}

fn run_command(options: &Options) -> Result<(), CliError> {
    let outcome: ExportOutcome = run_export(options)?;
    let report_text = match options.report_path.as_ref() {
        Some(_) => Some(render_report(&outcome).map_err(CliError::Failure)?),
        None => None,
    };
    let mut outputs: Vec<(&Path, &[u8])> = Vec::new();
    outputs.push((&options.step_path, outcome.step_text.as_bytes()));
    if let (Some(path), Some(stl)) = (options.stl_path.as_ref(), outcome.stl.as_ref()) {
        outputs.push((path, &stl.bytes));
    }
    if let (Some(path), Some(csv)) = (options.csv_path.as_ref(), outcome.csv.as_ref()) {
        outputs.push((path, csv.text.as_bytes()));
    }
    if let (Some(path), Some(text)) = (options.report_path.as_ref(), report_text.as_deref()) {
        outputs.push((path, text.as_bytes()));
    }
    write_outputs(&outputs)?;
    print!(
        "{}",
        render_summary(
            &outcome,
            &options.step_path,
            options.report_path.as_deref(),
            options.stl_path.as_deref(),
            options.csv_path.as_deref(),
        )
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
