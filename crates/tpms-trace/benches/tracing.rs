// SPDX-License-Identifier: Apache-2.0

//! P1-27 criterion benchmarks for planar section tracing, layout building,
//! n-gon splitting and patch sampling.
//!
//! Run with:
//!
//! ```text
//! cargo bench --locked -p tpms-trace --bench tracing
//! ```
//!
//! Inputs are the gyroid phase field in the default cell `[0, 2*pi]^3` with
//! the library's default options, which are the same options `tpms-cli`
//! scales for physical exports. Setup work is done once outside the timed
//! closure.

use std::error::Error;
use std::f64::consts::TAU;
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use tpms_field::{Arena, Axis, Field, Preset};
use tpms_trace::{
    Cell, DEFAULT_PATCH_RESOLUTION, LayoutOpts, Plane, Rect2, SplitOpts, SurfaceSpec, TraceOpts,
    build_layout, sample_patch, split_layout, trace_section,
};

const LEVEL: f64 = 0.0;

fn preset_field(preset: Preset) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn bench_tracing(c: &mut Criterion) {
    let field = match preset_field(Preset::Gyroid) {
        Ok(field) => field,
        Err(error) => {
            eprintln!("skipping tracing benchmarks: {error}");
            return;
        }
    };
    let spec = SurfaceSpec {
        field: &field,
        level: LEVEL,
        tol: 1e-10,
    };

    let mut group = c.benchmark_group("tracing");

    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-std::f64::consts::PI, -std::f64::consts::PI],
        max: [std::f64::consts::PI, std::f64::consts::PI],
    };
    let trace_opts = TraceOpts::default();
    group.bench_function("trace_section_gyroid_x0", |b| {
        b.iter(|| {
            black_box(trace_section(
                &spec,
                black_box(plane),
                black_box(rect),
                &trace_opts,
            ))
        });
    });

    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let layout_opts = LayoutOpts::default();
    group.bench_function("build_layout_gyroid", |b| {
        b.iter(|| black_box(build_layout(&spec, black_box(cell), &layout_opts)));
    });

    let layout = match build_layout(&spec, cell, &layout_opts) {
        Ok(layout) => layout,
        Err(error) => {
            eprintln!("skipping split/sample benchmarks: build_layout failed: {error}");
            group.finish();
            return;
        }
    };
    let split_opts = SplitOpts::default();
    group.bench_function("split_layout_gyroid", |b| {
        b.iter(|| black_box(split_layout(&spec, black_box(&layout), &split_opts)));
    });

    let split = match split_layout(&spec, &layout, &split_opts) {
        Ok(split) => split,
        Err(error) => {
            eprintln!("skipping sample benchmark: split_layout failed: {error}");
            group.finish();
            return;
        }
    };
    let Some(quad) = split.quads.first() else {
        eprintln!("skipping sample benchmark: split layout has no quads");
        group.finish();
        return;
    };
    group.bench_function("sample_patch_gyroid_quad_17x17", |b| {
        b.iter(|| {
            black_box(sample_patch(
                &spec,
                black_box(quad),
                DEFAULT_PATCH_RESOLUTION,
            ))
        });
    });

    group.finish();
}

criterion_group!(benches, bench_tracing);
criterion_main!(benches);
