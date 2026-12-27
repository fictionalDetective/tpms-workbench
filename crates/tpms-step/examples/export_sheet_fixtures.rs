// SPDX-License-Identifier: Apache-2.0

//! Dev-only real-sheet fixture generator for the P1-23 volume check.
//!
//! Run from the repository root:
//! `cargo run -p tpms-step --example export_sheet_fixtures -- <out-dir>`
//!
//! Builds the gyroid and Schwarz P sheet cells `abs(f) <= 0.5` in the phase
//! cell `[0, 2*pi]^3` through the full trace -> split -> fit -> B-rep pipeline
//! and writes each as an AP242 STEP file. No geometry is hard-coded here; the
//! files are regenerated from the current Rust pipeline.

use std::env;
use std::error::Error;
use std::f64::consts::TAU;
use std::fs;
use std::path::PathBuf;

use tpms_brep::assemble_sheet;
use tpms_field::{Arena, Field, Preset};
use tpms_fit::FitOpts;
use tpms_step::{StepOptions, write_step};
use tpms_trace::{Cell, LayoutOpts, SplitOpts, SurfaceSpec, build_layout, split_layout};

const THICKNESS: f64 = 0.5;
const FIT_TOLERANCE: f64 = 1e-2;

fn preset_field(preset: Preset) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn cell() -> Cell {
    Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let out_dir = match env::args_os().nth(1) {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from("target/freecad-volume"),
    };
    fs::create_dir_all(&out_dir)?;

    let fit = FitOpts {
        tolerance: FIT_TOLERANCE,
        ..FitOpts::default()
    };
    let fixtures = [
        ("gyroid-sheet.step", Preset::Gyroid),
        ("schwarz-p-sheet.step", Preset::SchwarzP),
    ];
    for (file_name, preset) in fixtures {
        let field = preset_field(preset)?;
        let minus_spec = SurfaceSpec {
            field: &field,
            level: -THICKNESS,
            tol: 1e-10,
        };
        let plus_spec = SurfaceSpec {
            field: &field,
            level: THICKNESS,
            tol: 1e-10,
        };
        let minus_layout = build_layout(&minus_spec, cell(), &LayoutOpts::default())?;
        let plus_layout = build_layout(&plus_spec, cell(), &LayoutOpts::default())?;
        let minus_split = split_layout(&minus_spec, &minus_layout, &SplitOpts::default())?;
        let plus_split = split_layout(&plus_spec, &plus_layout, &SplitOpts::default())?;
        let spec = SurfaceSpec {
            field: &field,
            level: 0.0,
            tol: 1e-10,
        };
        let sheet = assemble_sheet(&spec, THICKNESS, &minus_split, &plus_split, &fit)?;
        let text = write_step(&sheet.brep, &StepOptions::default())?;
        let path = out_dir.join(file_name);
        fs::write(&path, text.as_bytes())?;
        println!(
            "wrote {} ({} bytes, {} vertices, {} edges, {} faces, {} shells)",
            path.display(),
            text.len(),
            sheet.brep.vertices.len(),
            sheet.brep.edges.len(),
            sheet.brep.faces.len(),
            sheet.brep.shells.len()
        );
    }
    Ok(())
}
