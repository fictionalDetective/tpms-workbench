// SPDX-License-Identifier: Apache-2.0

//! P2-00 throwaway prototype: true wall-thickness shell for the gyroid cell.
//!
//! Both cases build the closed shell from the normalised-distance field
//! `d(p) = (f(p) - c) / ||grad f(p)||` with `|d(p)| <= t(p)/2`; the implicit
//! solid used for tracing is the algebraically equivalent
//! `g(p) = (f(p) - c)^2 - (t(p)/2)^2 * ||grad f(p)||^2 <= 0`.
//!
//! The periodic layout builder cannot trace the non-periodic linear `t(x)`
//! case directly, so it continues the constant-thickness topology. By default
//! it uses the candidate 3 hybrid: the normal-projected offset is sampled and
//! the skin patches are re-fitted inside their layout sub-boxes with fixed
//! boundary curves. `--direct` selects candidate 1 (direct control-net
//! continuation) for the comparison recorded in the report.
//! Kept outside the cargo workspace as required by the P2-00 spike card.

mod morph;
mod planar;
mod solid;

use std::f64::consts::TAU;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tpms_brep::{Brep, BrepReport, FaceGeometry, validate_brep};
use tpms_field::{Arena, Axis, ExprId, Field, Node, Preset};
use tpms_fit::{FitOpts, eval_surface_first_derivs};
use tpms_step::{StepOptions, StlOptions, write_step, write_stl};
use tpms_trace::{
    Cell, LayoutOpts, ProjectOpts, SplitOpts, SurfaceSpec, build_layout, split_layout,
};

use crate::solid::assemble_shell_cell;

const CELL_MM: f64 = 10.0;
const FIT_TOLERANCE_MM: f64 = 0.01;
const NEWTON_TOLERANCE_FACTOR: f64 = 1e-10;
const CONST_THICKNESS_MM: f64 = 0.30;
const LINEAR_T0_MM: f64 = 0.20;
const LINEAR_T1_MM: f64 = 0.40;
const THICKNESS_ABS_TOLERANCE_MM: f64 = 0.02;
const THICKNESS_REL_TOLERANCE: f64 = 0.02;
const FACE_SAMPLE_SIDE: usize = 7;
const RAY_STEP_MM: f64 = 0.004;
const RAY_MAX_MM: f64 = 2.0;
const STL_CHORDAL_TOLERANCE_MM: f64 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Const,
    Linear,
}

impl Case {
    fn name(self) -> &'static str {
        match self {
            Self::Const => "const",
            Self::Linear => "linear",
        }
    }

    fn target(self, x_mm: f64) -> f64 {
        match self {
            Self::Const => CONST_THICKNESS_MM,
            Self::Linear => LINEAR_T0_MM + (LINEAR_T1_MM - LINEAR_T0_MM) * (x_mm / CELL_MM),
        }
    }
}

struct RunReport {
    case: Case,
    layout_faces: usize,
    layout_edges: usize,
    layout_vertices: usize,
    quads: usize,
    skin_faces: usize,
    cap_faces: usize,
    box_edge_segments: usize,
    shells: usize,
    degree: usize,
    control_points: usize,
    fit_max_error_mm: f64,
    skin_residual_mm: f64,
    brep: BrepReport,
    thickness: ThicknessStats,
    min_shell_gradient: f64,
    step_bytes: usize,
    step_sha256: String,
    stl_bytes: usize,
    stl_sha256: String,
    stl_triangles: usize,
    stl_shells: usize,
    stl_volume_mm3: f64,
    stl_signed_volume_mm3: f64,
    stl_segments_per_edge: usize,
    stl_max_deviation_mm: f64,
    stl_tolerance_mm: f64,
    timings_ms: Timings,
}

#[derive(Debug, Clone, Copy, Default)]
struct Timings {
    field: u128,
    trace_split: u128,
    assemble: u128,
    step: u128,
    stl: u128,
    measure: u128,
    total: u128,
}

#[derive(Debug, Clone, Copy)]
struct ThicknessStats {
    samples: usize,
    min_mm: f64,
    mean_mm: f64,
    max_mm: f64,
    max_abs_error_mm: f64,
    rms_error_mm: f64,
    max_error_over_tolerance: f64,
    within_tolerance: usize,
    tolerance_failures: usize,
}

fn main() {
    if let Err(message) = run() {
        eprintln!("p2-00-thickness: error: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut out_dir = PathBuf::from("out");
    let mut stl_tol = STL_CHORDAL_TOLERANCE_MM;
    let mut cases = vec![Case::Const, Case::Linear];
    let mut direct = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => {
                let Some(value) = args.next() else {
                    return Err("--out requires a directory".to_owned());
                };
                out_dir = PathBuf::from(value);
            }
            "--case" => {
                let Some(value) = args.next() else {
                    return Err("--case requires const, linear or all".to_owned());
                };
                cases = match value.as_str() {
                    "const" => vec![Case::Const],
                    "linear" => vec![Case::Linear],
                    "all" => vec![Case::Const, Case::Linear],
                    other => return Err(format!("unknown case {other}")),
                };
            }
            "--stl-tol" => {
                let Some(value) = args.next() else {
                    return Err("--stl-tol requires a value".to_owned());
                };
                stl_tol = value
                    .parse::<f64>()
                    .map_err(|err| format!("--stl-tol: {err}"))?;
            }
            "--direct" => direct = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    fs::create_dir_all(&out_dir).map_err(|err| format!("create {}: {err}", out_dir.display()))?;
    println!(
        "P2-00 true-thickness spike prototype (candidate 3 hybrid; --direct = candidate 1 direct continuation)"
    );
    println!(
        "inputs: family=gyroid cell_mm={CELL_MM} fit_tolerance_mm={FIT_TOLERANCE_MM} \
         const_t_mm={CONST_THICKNESS_MM} linear_t_mm={LINEAR_T0_MM}..{LINEAR_T1_MM} \
         tolerance=max({THICKNESS_ABS_TOLERANCE_MM}mm, {:.0}% of target)",
        THICKNESS_REL_TOLERANCE * 100.0
    );
    for case in cases {
        let report = run_case(case, &out_dir, stl_tol, direct)?;
        print_report(&report);
    }
    Ok(())
}

fn run_case(case: Case, out_dir: &Path, stl_tol: f64, direct: bool) -> Result<RunReport, String> {
    let total_start = Instant::now();
    let field_start = Instant::now();
    let base_field = build_base_field(CELL_MM)?;
    let shell_field = build_shell_field(CELL_MM, case)?;
    // The linear target is not cell-periodic, so the periodic layout builder
    // cannot trace it directly. Both cases therefore start from the constant
    // shell topology; the linear case is continued onto its varying target.
    let (minus_field, plus_field) = build_offset_fields(CELL_MM, Case::Const)?;
    let field_ms = field_start.elapsed().as_millis();

    let cell = Cell {
        min: [0.0; 3],
        max: [CELL_MM; 3],
    };
    let tolerance = NEWTON_TOLERANCE_FACTOR * CELL_MM;
    let minus_spec = SurfaceSpec {
        field: &minus_field,
        level: 0.0,
        tol: tolerance,
    };
    let plus_spec = SurfaceSpec {
        field: &plus_field,
        level: 0.0,
        tol: tolerance,
    };
    let mm_per_radian = CELL_MM / TAU;
    let layout_opts = scale_layout_opts(mm_per_radian);
    let split_opts = scale_split_opts(mm_per_radian);

    let trace_start = Instant::now();
    let minus_layout = build_layout(&minus_spec, cell, &layout_opts)
        .map_err(|err| format!("layout minus {}: {err}", case.name()))?;
    let plus_layout = build_layout(&plus_spec, cell, &layout_opts)
        .map_err(|err| format!("layout plus {}: {err}", case.name()))?;
    let minus_split = split_layout(&minus_spec, &minus_layout, &split_opts)
        .map_err(|err| format!("split minus {}: {err}", case.name()))?;
    let plus_split = split_layout(&plus_spec, &plus_layout, &split_opts)
        .map_err(|err| format!("split plus {}: {err}", case.name()))?;
    let trace_split_ms = trace_start.elapsed().as_millis();

    let assemble_start = Instant::now();
    let fit_opts = FitOpts {
        degree: 3,
        tolerance: FIT_TOLERANCE_MM,
        ..FitOpts::default()
    };
    let mut solid = assemble_shell_cell(
        &minus_spec,
        &minus_split,
        &plus_spec,
        &plus_split,
        &fit_opts,
    )
    .map_err(|err| format!("assemble {}: {err}", case.name()))?;
    let half_thickness = |x_mm: f64| 0.5 * case.target(x_mm.clamp(0.0, CELL_MM));
    let continuation = morph::Continuation {
        base: &base_field,
        shell: &shell_field,
        half_thickness: &half_thickness,
        reference_half: 0.5 * CONST_THICKNESS_MM,
        refit: matches!(case, Case::Linear) && !direct,
        cell_min: [0.0, 0.0, 0.0],
        cell_max: [CELL_MM, CELL_MM, CELL_MM],
    };
    let skin_residual_mm = match case {
        Case::Const => morph::skin_residual(&solid.brep, &continuation)
            .map_err(|err| format!("skin residual {}: {err}", case.name()))?,
        Case::Linear => morph::morph_brep(&mut solid.brep, &continuation)
            .map_err(|err| format!("morph {}: {err}", case.name()))?,
    };
    let assemble_ms = assemble_start.elapsed().as_millis();
    let layout_faces = minus_layout.faces.len() + plus_layout.faces.len();
    let layout_edges = minus_layout.edges.len() + plus_layout.edges.len();
    let layout_vertices = minus_layout.vertices.len() + plus_layout.vertices.len();
    let quads = minus_split.quads.len() + plus_split.quads.len();

    let step_start = Instant::now();
    let step_options = StepOptions {
        uncertainty: FIT_TOLERANCE_MM / 10.0,
        ..StepOptions::default()
    };
    let step_text = write_step(&solid.brep, &step_options)
        .map_err(|err| format!("STEP {}: {err}", case.name()))?;
    let step_ms = step_start.elapsed().as_millis();

    let step_path = out_dir.join(format!("{}.step", case.name()));
    fs::write(&step_path, step_text.as_bytes())
        .map_err(|err| format!("write {}: {err}", step_path.display()))?;

    let stl_start = Instant::now();
    let stl_output = write_stl(
        &solid.brep,
        &StlOptions {
            chordal_tolerance_mm: stl_tol,
        },
    )
    .map_err(|err| format!("STL {}: {err}", case.name()))?;
    let stl_ms = stl_start.elapsed().as_millis();

    let stl_path = out_dir.join(format!("{}.stl", case.name()));
    fs::write(&stl_path, &stl_output.bytes)
        .map_err(|err| format!("write {}: {err}", stl_path.display()))?;

    let measure_start = Instant::now();
    let csv_path = out_dir.join(format!("{}_thickness.csv", case.name()));
    let (thickness, min_shell_gradient) =
        measure_wall(&solid.brep, &base_field, &shell_field, case, &csv_path)?;
    let measure_ms = measure_start.elapsed().as_millis();

    let brep = validate_brep(&solid.brep)
        .map_err(|err| format!("validate_brep {}: {err}", case.name()))?;
    let total_ms = total_start.elapsed().as_millis();

    Ok(RunReport {
        case,
        layout_faces,
        layout_edges,
        layout_vertices,
        quads,
        skin_faces: solid.skin_faces,
        cap_faces: solid.cap_faces,
        box_edge_segments: solid.box_edge_segments,
        shells: solid.shells,
        degree: solid.degree,
        control_points: solid.control_points,
        fit_max_error_mm: solid.max_error,
        skin_residual_mm,
        brep,
        thickness,
        min_shell_gradient,
        step_bytes: step_text.len(),
        step_sha256: sha256_hex(step_text.as_bytes()),
        stl_bytes: stl_output.bytes.len(),
        stl_sha256: sha256_hex(&stl_output.bytes),
        stl_triangles: stl_output.triangle_count,
        stl_shells: stl_output.shell_count,
        stl_volume_mm3: stl_output.signed_volume_mm3.abs(),
        stl_signed_volume_mm3: stl_output.signed_volume_mm3,
        stl_segments_per_edge: stl_output.segments_per_edge,
        stl_max_deviation_mm: stl_output.max_sampled_deviation_mm,
        stl_tolerance_mm: stl_tol,
        timings_ms: Timings {
            field: field_ms,
            trace_split: trace_split_ms,
            assemble: assemble_ms,
            step: step_ms,
            stl: stl_ms,
            measure: measure_ms,
            total: total_ms,
        },
    })
}

fn print_report(report: &RunReport) {
    let th = &report.thickness;
    println!("CASE {}", report.case.name());
    println!(
        "  layout: faces={} edges={} vertices={} quads={}",
        report.layout_faces, report.layout_edges, report.layout_vertices, report.quads
    );
    println!(
        "  brep: skin_faces={} cap_faces={} box_edge_segments={} shells={} \
         vertices={} edges={} faces={} euler={} genus={}",
        report.skin_faces,
        report.cap_faces,
        report.box_edge_segments,
        report.shells,
        report.brep.vertices,
        report.brep.edges,
        report.brep.faces,
        report.brep.euler_characteristic,
        report.brep.genus
    );
    let shell_text = report
        .brep
        .shells
        .iter()
        .map(|shell| {
            format!(
                "shell{}[v={},e={},f={},chi={},g={}]",
                shell.shell,
                shell.vertices,
                shell.edges,
                shell.faces,
                shell.euler_characteristic,
                shell.genus
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    println!("  shell_details: {shell_text}");
    println!(
        "  fit: degree={} control_points={} max_error_mm={:.9} tolerance_mm={:.6} \
         skin_residual_mm={:.9}",
        report.degree,
        report.control_points,
        report.fit_max_error_mm,
        FIT_TOLERANCE_MM,
        report.skin_residual_mm
    );
    println!(
        "  thickness: samples={} min_mm={:.9} mean_mm={:.9} max_mm={:.9} \
         max_abs_error_mm={:.9} rms_error_mm={:.9} max_error_over_tolerance={:.6} \
         within_tolerance={} failures={} min_shell_gradient={:.9}",
        th.samples,
        th.min_mm,
        th.mean_mm,
        th.max_mm,
        th.max_abs_error_mm,
        th.rms_error_mm,
        th.max_error_over_tolerance,
        th.within_tolerance,
        th.tolerance_failures,
        report.min_shell_gradient
    );
    println!(
        "  step: bytes={} sha256={}",
        report.step_bytes, report.step_sha256
    );
    println!(
        "  stl: bytes={} sha256={} triangles={} shells={} segments_per_edge={} \
         chordal_tolerance_mm={:.6} max_sampled_deviation_mm={:.9} \
         signed_volume_mm3={:.9} volume_mm3={:.9} relative_density={:.9}",
        report.stl_bytes,
        report.stl_sha256,
        report.stl_triangles,
        report.stl_shells,
        report.stl_segments_per_edge,
        report.stl_tolerance_mm,
        report.stl_max_deviation_mm,
        report.stl_signed_volume_mm3,
        report.stl_volume_mm3,
        report.stl_volume_mm3 / (CELL_MM * CELL_MM * CELL_MM)
    );
    let t = report.timings_ms;
    println!(
        "  timings_ms: field={} trace_split={} assemble={} step={} stl={} measure={} total={}",
        t.field, t.trace_split, t.assemble, t.step, t.stl, t.measure, t.total
    );
}

fn build_base_field(cell_size: f64) -> Result<Field, String> {
    let mut source = Arena::new();
    let source_root = Preset::Gyroid.build(&mut source);
    let mut out = Arena::new();
    let scale = out.constant(TAU / cell_size);
    let root = map_physical(&source, source_root, &mut out, scale)?;
    Field::new(out, root, Vec::new()).map_err(|err| format!("base field: {err}"))
}

fn build_shell_field(cell_size: f64, case: Case) -> Result<Field, String> {
    let mut source = Arena::new();
    let source_root = Preset::Gyroid.build(&mut source);
    let mut out = Arena::new();
    let scale = out.constant(TAU / cell_size);
    let f = map_physical(&source, source_root, &mut out, scale)?;
    let gradient = out
        .gradient_roots(f)
        .map_err(|err| format!("gradient roots: {err}"))?;
    let gx2 = out.mul(gradient[0], gradient[0]);
    let gy2 = out.mul(gradient[1], gradient[1]);
    let gz2 = out.mul(gradient[2], gradient[2]);
    let gxy2 = out.add(gx2, gy2);
    let grad_norm_sq = out.add(gxy2, gz2);
    // Arena variables are physical cell millimetres; only mapped formula
    // variables carry the phase scale.
    let x_phys = out.var(Axis::X);

    let half_t = match case {
        Case::Const => out.constant(0.5 * CONST_THICKNESS_MM),
        Case::Linear => {
            let slope = out.constant((LINEAR_T1_MM - LINEAR_T0_MM) / cell_size);
            let t0 = out.constant(LINEAR_T0_MM);
            let slope_x = out.mul(slope, x_phys);
            let t_expr = out.add(t0, slope_x);
            let half = out.constant(0.5);
            out.mul(half, t_expr)
        }
    };
    let half_t_sq = out.mul(half_t, half_t);
    let rhs = out.mul(half_t_sq, grad_norm_sq);
    let lhs = out.mul(f, f);
    let neg_rhs = out.neg(rhs);
    let root = out.add(lhs, neg_rhs);
    Field::new(out, root, Vec::new()).map_err(|err| format!("shell field: {err}"))
}

fn build_offset_fields(cell_size: f64, case: Case) -> Result<(Field, Field), String> {
    fn build_one(cell_size: f64, case: Case, upper: bool) -> Result<Field, String> {
        let mut source = Arena::new();
        let source_root = Preset::Gyroid.build(&mut source);
        let mut out = Arena::new();
        let scale = out.constant(TAU / cell_size);
        let f = map_physical(&source, source_root, &mut out, scale)?;
        let gradient = out
            .gradient_roots(f)
            .map_err(|err| format!("gradient roots: {err}"))?;
        let gx2 = out.mul(gradient[0], gradient[0]);
        let gy2 = out.mul(gradient[1], gradient[1]);
        let gz2 = out.mul(gradient[2], gradient[2]);
        let gxy2 = out.add(gx2, gy2);
        let grad_norm_sq = out.add(gxy2, gz2);
        // sqrt(||grad f||^2) by six Newton steps from 0.9. For the gyroid
        // physical gradient magnitude lies in [0.88, 1.09] mm^-1, so the
        // iteration converges to double precision.
        let mut grad_norm = out.constant(0.9);
        for _ in 0..6 {
            let inverse = out.powi(grad_norm, -1);
            let quotient = out.mul(grad_norm_sq, inverse);
            let sum = out.add(grad_norm, quotient);
            let half = out.constant(0.5);
            grad_norm = out.mul(half, sum);
        }
        let x_phys = out.var(Axis::X);
        let t_expr = match case {
            Case::Const => out.constant(CONST_THICKNESS_MM),
            Case::Linear => {
                let slope = out.constant((LINEAR_T1_MM - LINEAR_T0_MM) / cell_size);
                let t0 = out.constant(LINEAR_T0_MM);
                let slope_x = out.mul(slope, x_phys);
                out.add(t0, slope_x)
            }
        };
        let half = out.constant(0.5);
        let half_t = out.mul(half, t_expr);
        let h = out.mul(half_t, grad_norm);
        let root = if upper {
            // f - c - h = 0
            let neg_h = out.neg(h);
            out.add(f, neg_h)
        } else {
            // f - c + h = 0
            out.add(f, h)
        };
        Field::new(out, root, Vec::new()).map_err(|err| format!("offset field: {err}"))
    }

    let minus = build_one(cell_size, case, false)?;
    let plus = build_one(cell_size, case, true)?;
    Ok((minus, plus))
}

fn map_physical(
    source: &Arena,
    root: ExprId,
    out: &mut Arena,
    scale: ExprId,
) -> Result<ExprId, String> {
    let nodes = source
        .nodes()
        .get(..=root.index())
        .ok_or_else(|| "expression root is outside the arena".to_owned())?;
    let mut mapped = Vec::with_capacity(nodes.len());
    for node in nodes {
        let id = match *node {
            Node::Const(bits) => out.constant(f64::from_bits(bits)),
            Node::Var(axis) => {
                let variable = out.var(axis);
                out.mul(scale, variable)
            }
            Node::Param(id) => out.param(id),
            Node::Add(lhs, rhs) => {
                out.add(mapped_child(&mapped, lhs)?, mapped_child(&mapped, rhs)?)
            }
            Node::Mul(lhs, rhs) => {
                out.mul(mapped_child(&mapped, lhs)?, mapped_child(&mapped, rhs)?)
            }
            Node::Neg(value) => out.neg(mapped_child(&mapped, value)?),
            Node::Powi(base, exponent) => out.powi(mapped_child(&mapped, base)?, exponent),
            Node::Sin(value) => out.sin(mapped_child(&mapped, value)?),
            Node::Cos(value) => out.cos(mapped_child(&mapped, value)?),
            Node::Exp(value) => out.exp(mapped_child(&mapped, value)?),
            Node::Abs(value) => out.abs(mapped_child(&mapped, value)?),
            Node::Sign(value) => out.sign(mapped_child(&mapped, value)?),
            Node::Min(lhs, rhs) => {
                out.min(mapped_child(&mapped, lhs)?, mapped_child(&mapped, rhs)?)
            }
            Node::Max(lhs, rhs) => {
                out.max(mapped_child(&mapped, lhs)?, mapped_child(&mapped, rhs)?)
            }
        };
        mapped.push(id);
    }
    mapped
        .get(root.index())
        .copied()
        .ok_or_else(|| "mapped expression root is missing".to_owned())
}

fn mapped_child(mapped: &[ExprId], id: ExprId) -> Result<ExprId, String> {
    mapped
        .get(id.index())
        .copied()
        .ok_or_else(|| "mapped child is missing".to_owned())
}

fn scale_layout_opts(scale_mm_per_radian: f64) -> LayoutOpts {
    let base = LayoutOpts::default();
    LayoutOpts {
        vertex_tolerance: base.vertex_tolerance * scale_mm_per_radian,
        initial_step: base.initial_step * scale_mm_per_radian,
        min_step: base.min_step * scale_mm_per_radian,
        max_step: base.max_step * scale_mm_per_radian,
        min_gradient: base.min_gradient / scale_mm_per_radian,
        ..base
    }
}

fn scale_split_opts(scale_mm_per_radian: f64) -> SplitOpts {
    let base = SplitOpts::default();
    let projection = ProjectOpts {
        min_gradient: base.projection.min_gradient / scale_mm_per_radian,
        // The shell field is a physical second-order field whose Newton step is
        // an actual millimetre distance. A split face frame can start outside
        // the cell, so allow up to half a cell for the initial projection.
        max_step: 0.5 * scale_mm_per_radian * TAU,
        ..base.projection
    };
    SplitOpts {
        join_tolerance: base.join_tolerance * scale_mm_per_radian,
        projection,
        ..base
    }
}

fn tolerance_for(target: f64) -> f64 {
    THICKNESS_ABS_TOLERANCE_MM.max(THICKNESS_REL_TOLERANCE * target.abs())
}

struct SampleRow {
    face: usize,
    u: f64,
    v: f64,
    point: [f64; 3],
    wall_mm: f64,
    mid_x_mm: f64,
    target_mm: f64,
    error_mm: f64,
    tolerance_mm: f64,
    within: bool,
}

fn measure_wall(
    brep: &Brep,
    base_field: &Field,
    shell_field: &Field,
    case: Case,
    csv_path: &Path,
) -> Result<(ThicknessStats, f64), String> {
    let mut rows = Vec::new();
    let mut min_shell_gradient = f64::INFINITY;
    for (face_index, face) in brep.faces.iter().enumerate() {
        let FaceGeometry::BSpline(surface) = &face.geometry else {
            continue;
        };
        let (u0, u1) = surface.domain_u();
        let (v0, v1) = surface.domain_v();
        for i in 0..FACE_SAMPLE_SIDE {
            for j in 0..FACE_SAMPLE_SIDE {
                let u = u0 + (u1 - u0) * (i as f64 + 0.5) / FACE_SAMPLE_SIDE as f64;
                let v = v0 + (v1 - v0) * (j as f64 + 0.5) / FACE_SAMPLE_SIDE as f64;
                let eval = eval_surface_first_derivs(surface, u, v)
                    .map_err(|err| format!("sample face {face_index}: {err}"))?;
                let gradient = shell_field
                    .grad(eval.point)
                    .map_err(|err| format!("shell gradient at face {face_index}: {err}"))?;
                let norm = length(gradient);
                if !norm.is_finite() || norm <= 0.0 {
                    return Err(format!("degenerate shell gradient at face {face_index}"));
                }
                min_shell_gradient = min_shell_gradient.min(norm);
                let outward = scale_vector(gradient, 1.0 / norm);
                let inward = scale_vector(outward, -1.0);
                let (wall_mm, mid_x_mm) =
                    solve_wall_and_mid(shell_field, base_field, eval.point, inward, case)
                        .map_err(|err| format!("ray at face {face_index}: {err}"))?;
                let target_mm = case.target(mid_x_mm);
                let tolerance_mm = tolerance_for(target_mm);
                let error_mm = wall_mm - target_mm;
                rows.push(SampleRow {
                    face: face_index,
                    u,
                    v,
                    point: eval.point,
                    wall_mm,
                    mid_x_mm,
                    target_mm,
                    error_mm,
                    tolerance_mm,
                    within: error_mm.abs() <= tolerance_mm,
                });
            }
        }
    }
    if rows.is_empty() {
        return Err("no B-spline face samples were measured".to_owned());
    }
    write_samples(csv_path, &rows)?;
    let mut min_mm = f64::INFINITY;
    let mut max_mm = f64::NEG_INFINITY;
    let mut sum = 0.0_f64;
    let mut max_abs_error = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    let mut max_ratio = 0.0_f64;
    let mut within = 0_usize;
    for row in &rows {
        min_mm = min_mm.min(row.wall_mm);
        max_mm = max_mm.max(row.wall_mm);
        sum += row.wall_mm;
        max_abs_error = max_abs_error.max(row.error_mm.abs());
        sum_sq += row.error_mm * row.error_mm;
        max_ratio = max_ratio.max(row.error_mm.abs() / row.tolerance_mm);
        if row.within {
            within += 1;
        }
    }
    let samples = rows.len();
    let stats = ThicknessStats {
        samples,
        min_mm,
        mean_mm: sum / samples as f64,
        max_mm,
        max_abs_error_mm: max_abs_error,
        rms_error_mm: (sum_sq / samples as f64).sqrt(),
        max_error_over_tolerance: max_ratio,
        within_tolerance: within,
        tolerance_failures: samples - within,
    };
    Ok((stats, min_shell_gradient))
}

fn solve_wall_and_mid(
    shell_field: &Field,
    base_field: &Field,
    origin: [f64; 3],
    inward: [f64; 3],
    case: Case,
) -> Result<(f64, f64), String> {
    let g0 = shell_field
        .eval(origin)
        .map_err(|err| format!("shell eval: {err}"))?;
    if !g0.is_finite() {
        return Err("non-finite shell value at sample".to_owned());
    }
    let max_steps = (RAY_MAX_MM / RAY_STEP_MM).ceil() as usize;
    let mut inside = g0 <= 0.0;
    let mut wall = None;
    let mut previous = 0.0_f64;
    for step_index in 1..=max_steps {
        let s = step_index as f64 * RAY_STEP_MM;
        let q = point_along(origin, inward, s);
        let g = shell_field
            .eval(q)
            .map_err(|err| format!("shell ray eval: {err}"))?;
        if !g.is_finite() {
            return Err("non-finite shell value on ray".to_owned());
        }
        if !inside {
            if g <= 0.0 {
                inside = true;
            }
        } else if g > 0.0 {
            wall = Some(bisect_shell(shell_field, origin, inward, previous, s)?);
            break;
        }
        previous = s;
    }
    let Some(wall_mm) = wall else {
        return Err("wall exit was not found along the inward normal".to_owned());
    };
    let mid_x = bisect_mid(base_field, origin, inward, wall_mm, case)?;
    Ok((wall_mm, mid_x))
}

fn bisect_shell(
    field: &Field,
    origin: [f64; 3],
    direction: [f64; 3],
    low: f64,
    high: f64,
) -> Result<f64, String> {
    let mut a = low;
    let mut b = high;
    let ga = field
        .eval(point_along(origin, direction, a))
        .map_err(|err| format!("shell bisect eval: {err}"))?;
    if ga > 0.0 {
        return Err("wall bracket does not start inside the solid".to_owned());
    }
    for _ in 0..60 {
        let mid = 0.5 * (a + b);
        let gm = field
            .eval(point_along(origin, direction, mid))
            .map_err(|err| format!("shell bisect eval: {err}"))?;
        if gm > 0.0 {
            b = mid;
        } else {
            a = mid;
        }
        if b - a < 1e-12 {
            break;
        }
    }
    Ok(0.5 * (a + b))
}

fn bisect_mid(
    base_field: &Field,
    origin: [f64; 3],
    direction: [f64; 3],
    wall_mm: f64,
    case: Case,
) -> Result<f64, String> {
    let f_at = |s: f64| -> Result<f64, String> {
        base_field
            .eval(point_along(origin, direction, s))
            .map_err(|err| format!("mid eval: {err}"))
    };
    let mut a = 0.0_f64;
    let mut b = wall_mm;
    let mut fa = f_at(a)?;
    let fb = f_at(b)?;
    if fa == 0.0 {
        let p = point_along(origin, direction, a);
        return Ok(p[0]);
    }
    if fa.signum() == fb.signum() {
        // A very small target or a pocket can leave the wall entirely on one
        // side of the mid-surface. Fall back to the midpoint of the wall.
        let p = point_along(origin, direction, 0.5 * wall_mm);
        return Ok(case.clamp_mid_x(p[0]));
    }
    for _ in 0..60 {
        let mid = 0.5 * (a + b);
        let fm = f_at(mid)?;
        if fm == 0.0 {
            a = mid;
            b = mid;
            break;
        }
        if (fm > 0.0) == (fa > 0.0) {
            a = mid;
            fa = fm;
        } else {
            b = mid;
        }
        if b - a < 1e-12 {
            break;
        }
    }
    let p = point_along(origin, direction, 0.5 * (a + b));
    Ok(case.clamp_mid_x(p[0]))
}

impl Case {
    fn clamp_mid_x(self, x: f64) -> f64 {
        x.clamp(0.0, CELL_MM)
    }
}

fn write_samples(path: &Path, rows: &[SampleRow]) -> Result<(), String> {
    let mut text = String::from(
        "face,u,v,x_mm,y_mm,z_mm,wall_mm,mid_x_mm,target_mm,error_mm,tolerance_mm,within_tolerance\n",
    );
    for row in rows {
        writeln!(
            text,
            "{},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{:.9},{}",
            row.face,
            row.u,
            row.v,
            row.point[0],
            row.point[1],
            row.point[2],
            row.wall_mm,
            row.mid_x_mm,
            row.target_mm,
            row.error_mm,
            row.tolerance_mm,
            if row.within { 1 } else { 0 }
        )
        .map_err(|err| format!("format CSV: {err}"))?;
    }
    fs::write(path, text).map_err(|err| format!("write {}: {err}", path.display()))
}

fn point_along(origin: [f64; 3], direction: [f64; 3], distance: f64) -> [f64; 3] {
    [
        origin[0] + distance * direction[0],
        origin[1] + distance * direction[1],
        origin[2] + distance * direction[2],
    ]
}

fn length(vector: [f64; 3]) -> f64 {
    (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt()
}

fn scale_vector(vector: [f64; 3], factor: f64) -> [f64; 3] {
    [vector[0] * factor, vector[1] * factor, vector[2] * factor]
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize_hex()
}

struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffer_len: usize,
    total_bits: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buffer: [0; 64],
            buffer_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
            self.buffer_len += take;
            data = &data[take..];
            if self.buffer_len == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buffer_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0_u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffer_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total_bits;
        self.update(&[0x80]);
        let pad_zeroes = (56_usize + 64 - self.buffer_len % 64) % 64;
        let zeros = vec![0_u8; pad_zeroes];
        self.update(&zeros);
        let length_bytes = bit_len.to_be_bytes();
        self.update(&length_bytes);
        let mut out = String::with_capacity(64);
        for word in self.state {
            let _ = write!(out, "{word:08x}");
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a_2f98,
            0x7137_4491,
            0xb5c0_fbcf,
            0xe9b5_dba5,
            0x3956_c25b,
            0x59f1_11f1,
            0x923f_82a4,
            0xab1c_5ed5,
            0xd807_aa98,
            0x1283_5b01,
            0x2431_85be,
            0x550c_7dc3,
            0x72be_5d74,
            0x80de_b1fe,
            0x9bdc_06a7,
            0xc19b_f174,
            0xe49b_69c1,
            0xefbe_4786,
            0x0fc1_9dc6,
            0x240c_a1cc,
            0x2de9_2c6f,
            0x4a74_84aa,
            0x5cb0_a9dc,
            0x76f9_88da,
            0x983e_5152,
            0xa831_c66d,
            0xb003_27c8,
            0xbf59_7fc7,
            0xc6e0_0bf3,
            0xd5a7_9147,
            0x06ca_6351,
            0x1429_2967,
            0x27b7_0a85,
            0x2e1b_2138,
            0x4d2c_6dfc,
            0x5338_0d13,
            0x650a_7354,
            0x766a_0abb,
            0x81c2_c92e,
            0x9272_2c85,
            0xa2bf_e8a1,
            0xa81a_664b,
            0xc24b_8b70,
            0xc76c_51a3,
            0xd192_e819,
            0xd699_0624,
            0xf40e_3585,
            0x106a_a070,
            0x19a4_c116,
            0x1e37_6c08,
            0x2748_774c,
            0x34b0_bcb5,
            0x391c_0cb3,
            0x4ed8_aa4a,
            0x5b9c_ca4f,
            0x682e_6ff3,
            0x748f_82ee,
            0x78a5_636f,
            0x84c8_7814,
            0x8cc7_0208,
            0x90be_fffa,
            0xa450_6ceb,
            0xbef9_a3f7,
            0xc671_78f2,
        ];
        let mut w = [0_u32; 64];
        for (index, chunk) in block.chunks_exact(4).enumerate() {
            if let Some(slot) = w.get_mut(index) {
                *slot = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            }
        }
        for index in 16..64 {
            let s0 = {
                let v = w[index - 15];
                v.rotate_right(7) ^ v.rotate_right(18) ^ (v >> 3)
            };
            let s1 = {
                let v = w[index - 2];
                v.rotate_right(17) ^ v.rotate_right(19) ^ (v >> 10)
            };
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}
