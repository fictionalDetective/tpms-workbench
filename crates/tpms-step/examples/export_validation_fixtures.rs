// SPDX-License-Identifier: Apache-2.0

//! Dev-only fixture generator for the P1-22 `FreeCAD` validation job.
//!
//! Run from the repository root:
//! `cargo run -p tpms-step --example export_validation_fixtures -- <out-dir>`
//!
//! Writes the synthetic curved solid in AP242 and AP214 form. The files are
//! generated from the same fixture and writer the snapshot tests guard, so
//! `FreeCAD` always validates the current output instead of a checked-in copy.

#[path = "../tests/support/mod.rs"]
mod support;

use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

use tpms_step::{StepOptions, StepSchema, write_step};

fn main() -> Result<(), Box<dyn Error>> {
    let out_dir = match env::args_os().nth(1) {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from("target/freecad-validation"),
    };
    fs::create_dir_all(&out_dir)?;
    let brep = support::curved_solid()?;
    let ap214 = StepOptions {
        schema: StepSchema::Ap214,
        ..StepOptions::default()
    };
    let fixtures = [
        ("curved-ap242.step", StepOptions::default()),
        ("curved-ap214.step", ap214),
    ];
    for (file_name, options) in &fixtures {
        let path = out_dir.join(file_name);
        let text = write_step(&brep, options)?;
        fs::write(&path, text.as_bytes())?;
        println!("wrote {} ({} bytes)", path.display(), text.len());
    }
    Ok(())
}
