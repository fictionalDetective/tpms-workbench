// SPDX-License-Identifier: Apache-2.0

//! P1-27 criterion benchmark for fitting and assembling one real gyroid sheet
//! cell: both fitted skins, planar caps and final validation.
//!
//! Run with:
//!
//! ```text
//! cargo bench --locked -p tpms-brep --bench fitting
//! ```
//!
//! Layout building and n-gon splitting are setup outside the timed closure:
//! the benchmark measures the fit and assembly stage of a unit cell (guide
//! section 24), not projection or tracing.

use std::error::Error;
use std::f64::consts::TAU;
use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use tpms_brep::assemble_sheet;
use tpms_field::{Arena, Field, Preset};
use tpms_fit::FitOpts;
use tpms_trace::{
    Cell, LayoutOpts, SplitLayout, SplitOpts, SurfaceSpec, build_layout, split_layout,
};

fn preset_field(preset: Preset) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn split_at(field: &Field, level: f64) -> Result<SplitLayout, Box<dyn Error>> {
    let spec = SurfaceSpec {
        field,
        level,
        tol: 1e-10,
    };
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let layout = build_layout(&spec, cell, &LayoutOpts::default())?;
    Ok(split_layout(&spec, &layout, &SplitOpts::default())?)
}

fn bench_unit_cell_fit(c: &mut Criterion) {
    let field = match preset_field(Preset::Gyroid) {
        Ok(field) => field,
        Err(error) => {
            eprintln!("skipping unit-cell fit benchmark: {error}");
            return;
        }
    };
    let minus_split = match split_at(&field, -0.5) {
        Ok(split) => split,
        Err(error) => {
            eprintln!("skipping unit-cell fit benchmark: split at -0.5 failed: {error}");
            return;
        }
    };
    let plus_split = match split_at(&field, 0.5) {
        Ok(split) => split,
        Err(error) => {
            eprintln!("skipping unit-cell fit benchmark: split at +0.5 failed: {error}");
            return;
        }
    };
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = FitOpts {
        tolerance: 1e-2,
        ..FitOpts::default()
    };
    if let Err(error) = assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &opts) {
        eprintln!("skipping unit-cell fit benchmark: assemble_sheet failed: {error}");
        return;
    }

    let mut group = c.benchmark_group("fitting_unit_cell");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(5));
    group.bench_function("assemble_sheet_gyroid_t0.5", |b| {
        b.iter(|| black_box(assemble_sheet(&spec, 0.5, &minus_split, &plus_split, &opts)));
    });
    group.finish();
}

criterion_group!(benches, bench_unit_cell_fit);
criterion_main!(benches);
