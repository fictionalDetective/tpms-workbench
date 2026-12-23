// SPDX-License-Identifier: Apache-2.0

//! P1-15 N5 estimator and bounded refinement-loop tests against independent
//! analytic, dense brute-force and recomputed oracles.

use std::error::Error;
use std::f64::consts::PI;

use tpms_field::{Arena, Axis, Field, ParamId};
use tpms_fit::{
    BSplineCurve, BSplineSurface, ControlGrid, FitError, FitOpts, Parameterization, PatchEdges,
    SplineError, estimate_patch_error, fit_patch, fit_patch_refined, refine_patch_edges,
};
use tpms_trace::{BoundaryCurve, SampleGrid, SurfaceSpec};

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn plane_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = arena.var(Axis::Z);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn constant_field(value: f64) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = arena.constant(value);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn sphere_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let x2 = arena.mul(x, x);
    let y2 = arena.mul(y, y);
    let z2 = arena.mul(z, z);
    let one = arena.constant(1.0);
    let neg_one = arena.neg(one);
    let xy = arena.add(x2, y2);
    let z2m = arena.add(z2, neg_one);
    let root = arena.add(xy, z2m);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn overflow_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let huge = arena.constant(1e308);
    let root = arena.mul(huge, x);
    Ok(Field::new(arena, root, Vec::new())?)
}

/// `f(x, y, z) = z - 0.5 - amplitude * sin(pi*x) * sin(y_frequency*y)`.
///
/// With `y_frequency = pi` the zero level set is the product bump
/// `z = 0.5 + amplitude * sin(pi*x) * sin(pi*y)`, whose boundary on the unit
/// square is the planar edge `z = 0.5`. With `y_frequency = 2*pi` the zero
/// level set is 1-periodic in `y`, so two vertically adjacent unit patches
/// share the same edge profile.
fn product_bump_field(amplitude: f64, y_frequency: f64) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let pi = arena.constant(PI);
    let fx = arena.constant(y_frequency);
    let px = arena.mul(pi, x);
    let py = arena.mul(fx, y);
    let sx = arena.sin(px);
    let sy = arena.sin(py);
    let product = arena.mul(sx, sy);
    let amp = arena.constant(amplitude);
    let bump = arena.mul(amp, product);
    let half = arena.constant(0.5);
    let base = arena.add(half, bump);
    let neg_base = arena.neg(base);
    let root = arena.add(z, neg_base);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn missing_param_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = arena.param(ParamId::new(0));
    Ok(Field::new(arena, root, Vec::new())?)
}

fn uniform_params(count: usize) -> Vec<f64> {
    let last = count.saturating_sub(1).max(1);
    (0..count)
        .map(|index| small_f64(index) / small_f64(last))
        .collect()
}

fn make_grid(nu: usize, nv: usize, points: Vec<[f64; 3]>) -> SampleGrid {
    SampleGrid {
        nu,
        nv,
        points,
        min_quality: 1.0,
        min_quality_cell: (0, 0),
        max_projection_residual: 0.0,
        orientation: 1.0,
        area: 1.0,
    }
}

fn bilinear_surface(controls: [[f64; 3]; 4]) -> Result<BSplineSurface, Box<dyn Error>> {
    let grid = ControlGrid::new(2, 2, controls.to_vec())?;
    Ok(BSplineSurface::new(
        1,
        1,
        vec![0.0, 0.0, 1.0, 1.0],
        vec![0.0, 0.0, 1.0, 1.0],
        grid,
    )?)
}

fn bilinear_point(controls: [[f64; 3]; 4], u: f64, v: f64) -> [f64; 3] {
    let w00 = (1.0 - u) * (1.0 - v);
    let w01 = (1.0 - u) * v;
    let w10 = u * (1.0 - v);
    let w11 = u * v;
    let weights = [w00, w01, w10, w11];
    let mut point = [0.0; 3];
    for (control, weight) in controls.iter().zip(weights.iter()) {
        for axis in 0..3 {
            point[axis] += weight * control[axis];
        }
    }
    point
}

fn flat_plane_surface() -> Result<BSplineSurface, Box<dyn Error>> {
    bilinear_surface([
        [0.0, 0.0, 0.5],
        [0.0, 1.0, 0.5],
        [1.0, 0.0, 0.5],
        [1.0, 1.0, 0.5],
    ])
}

fn clamped_uniform_knots(degree: usize, n_ctrl: usize) -> Vec<f64> {
    let mut knots = vec![0.0; degree + 1];
    let interior = n_ctrl.saturating_sub(degree + 1);
    for k in 1..=interior {
        knots.push(small_f64(k) / small_f64(interior + 1));
    }
    knots.resize(n_ctrl + degree + 1, 1.0);
    knots
}

fn curve(degree: usize, knots: &[f64], ctrl: &[[f64; 3]]) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(degree, knots.to_vec(), ctrl.to_vec())?)
}

fn planar_edges_with(
    degree: usize,
    n_u: usize,
    n_v: usize,
    y0: f64,
) -> Result<PatchEdges, Box<dyn Error>> {
    let knots_u = clamped_uniform_knots(degree, n_u);
    let knots_v = clamped_uniform_knots(degree, n_v);
    let mut c0_ctrl = Vec::with_capacity(n_u);
    let mut c1_ctrl = Vec::with_capacity(n_u);
    for i in 0..n_u {
        let t = small_f64(i) / small_f64(n_u.saturating_sub(1).max(1));
        c0_ctrl.push([t, y0, 0.5]);
        c1_ctrl.push([t, y0 + 1.0, 0.5]);
    }
    let mut d0_ctrl = Vec::with_capacity(n_v);
    let mut d1_ctrl = Vec::with_capacity(n_v);
    for j in 0..n_v {
        let s = small_f64(j) / small_f64(n_v.saturating_sub(1).max(1));
        d0_ctrl.push([0.0, y0 + s, 0.5]);
        d1_ctrl.push([1.0, y0 + s, 0.5]);
    }
    Ok(PatchEdges {
        c0: curve(degree, &knots_u, &c0_ctrl)?,
        c1: curve(degree, &knots_u, &c1_ctrl)?,
        d0: curve(degree, &knots_v, &d0_ctrl)?,
        d1: curve(degree, &knots_v, &d1_ctrl)?,
    })
}

fn planar_edges(y0: f64) -> Result<PatchEdges, Box<dyn Error>> {
    planar_edges_with(3, 4, 4, y0)
}

fn plane_grid(nu: usize, nv: usize, y0: f64) -> SampleGrid {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            points.push([u, y0 + v, 0.5]);
        }
    }
    make_grid(nu, nv, points)
}

fn bump_grid(nu: usize, nv: usize, amplitude: f64, y0: f64) -> SampleGrid {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            let z = 0.5 + amplitude * (PI * u).sin() * (PI * v).sin();
            points.push([u, y0 + v, z]);
        }
    }
    make_grid(nu, nv, points)
}

/// Grid on the 1-periodic-in-`y` product bump in `[0, 1] x [y0, y0 + 1]`.
fn periodic_bump_grid(nu: usize, nv: usize, amplitude: f64, y0: f64) -> SampleGrid {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            let z = 0.5 + amplitude * (PI * u).sin() * (2.0 * PI * v).sin();
            points.push([u, y0 + v, z]);
        }
    }
    make_grid(nu, nv, points)
}

fn opts_with(tolerance: f64, min_controls: usize, max_controls: usize) -> FitOpts {
    FitOpts {
        degree: 3,
        parameterization: Parameterization::ChordLength,
        tolerance,
        min_control_points: min_controls,
        max_control_points: max_controls,
    }
}

fn bits_equal(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn assert_point_bits(actual: [f64; 3], expected: [f64; 3], label: &str) {
    assert!(
        bits_equal(actual, expected),
        "{label}: expected {expected:?}, got {actual:?}"
    );
}

fn assert_edges_copied(surface: &BSplineSurface, edges: &PatchEdges) {
    let n_u = edges.c0.ctrl().len();
    let n_v = edges.d0.ctrl().len();
    assert_eq!(surface.ctrl().rows(), n_u, "surface control rows");
    assert_eq!(surface.ctrl().cols(), n_v, "surface control cols");
    assert_eq!(surface.knots_u().len(), edges.c0.knots().len());
    assert_eq!(surface.knots_v().len(), edges.d0.knots().len());
    for (index, (&actual, &expected)) in surface
        .knots_u()
        .iter()
        .zip(edges.c0.knots().iter())
        .enumerate()
    {
        assert_eq!(actual.to_bits(), expected.to_bits(), "u knot {index}");
    }
    for (index, (&actual, &expected)) in surface
        .knots_v()
        .iter()
        .zip(edges.d0.knots().iter())
        .enumerate()
    {
        assert_eq!(actual.to_bits(), expected.to_bits(), "v knot {index}");
    }
    let points = surface.ctrl().points();
    for (i, &expected) in edges.c0.ctrl().iter().enumerate() {
        assert_point_bits(points[i * n_v], expected, "c0 control");
    }
    for (i, &expected) in edges.c1.ctrl().iter().enumerate() {
        assert_point_bits(points[i * n_v + (n_v - 1)], expected, "c1 control");
    }
    for (j, &expected) in edges.d0.ctrl().iter().enumerate() {
        assert_point_bits(points[j], expected, "d0 control");
    }
    for (j, &expected) in edges.d1.ctrl().iter().enumerate() {
        assert_point_bits(points[(n_u - 1) * n_v + j], expected, "d1 control");
    }
}

#[test]
fn estimator_matches_analytic_plane_distance_worst_tie_and_mean() -> Result<(), Box<dyn Error>> {
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.5,
        tol: 1e-10,
    };
    let surface = bilinear_surface([
        [0.0, 0.0, 0.5],
        [0.0, 1.0, 0.5],
        [1.0, 0.0, 0.6],
        [1.0, 1.0, 0.6],
    ])?;
    let estimate = estimate_patch_error(&surface, &spec, (5, 4))?;
    assert_eq!(estimate.samples, 20);
    assert!(
        (estimate.max_error - 0.1).abs() <= 1e-12,
        "max {}",
        estimate.max_error
    );
    assert!(
        (estimate.mean_error - 0.05).abs() <= 1e-12,
        "mean {}",
        estimate.mean_error
    );
    assert_eq!(estimate.worst_parameter.to_bits(), 1.0_f64.to_bits());
    assert_eq!(
        estimate.worst_parameter_v.to_bits(),
        0.0_f64.to_bits(),
        "first row-major worst v"
    );

    let flat = bilinear_surface([
        [0.0, 0.0, 0.52],
        [0.0, 1.0, 0.52],
        [1.0, 0.0, 0.52],
        [1.0, 1.0, 0.52],
    ])?;
    let displaced = estimate_patch_error(&flat, &spec, (5, 4))?;
    let expected = (0.52_f64 - 0.5).abs();
    assert!((displaced.max_error - expected).abs() <= 1e-15);
    assert!((displaced.mean_error - expected).abs() <= 1e-15);
    assert_eq!(displaced.worst_parameter.to_bits(), 0.0_f64.to_bits());
    assert_eq!(displaced.worst_parameter_v.to_bits(), 0.0_f64.to_bits());
    Ok(())
}

#[test]
fn estimator_matches_sphere_formula_and_dense_bruteforce_reference() -> Result<(), Box<dyn Error>> {
    let field = sphere_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let controls = [
        [1.02, -0.05, -0.04],
        [1.02, -0.05, 0.04],
        [1.08, 0.05, -0.04],
        [1.08, 0.05, 0.04],
    ];
    let surface = bilinear_surface(controls)?;
    let (nu, nv) = (7_usize, 5_usize);
    let estimate = estimate_patch_error(&surface, &spec, (nu, nv))?;
    assert_eq!(estimate.samples, nu * nv);

    // Independent formula oracle for |f| / ||grad f|| on the sphere field.
    let mut expected_max = 0.0_f64;
    let mut expected_sum = 0.0_f64;
    let mut expected_u = 0.0_f64;
    let mut expected_v = 0.0_f64;
    let mut nodes = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let u = small_f64(i) / small_f64(nu - 1);
        for j in 0..nv {
            let v = small_f64(j) / small_f64(nv - 1);
            let p = bilinear_point(controls, u, v);
            let r = p[0].hypot(p[1]).hypot(p[2]);
            let error = (r * r - 1.0).abs() / (2.0 * r);
            nodes.push(p);
            if error > expected_max {
                expected_max = error;
                expected_u = u;
                expected_v = v;
            }
            expected_sum += error;
        }
    }
    let expected_mean = expected_sum / small_f64(nu * nv);
    assert!((estimate.max_error - expected_max).abs() <= 1e-12);
    assert!((estimate.mean_error - expected_mean).abs() <= 1e-12);
    assert_eq!(estimate.worst_parameter.to_bits(), expected_u.to_bits());
    assert_eq!(estimate.worst_parameter_v.to_bits(), expected_v.to_bits());

    // Dense brute-force nearest-point cloud on the sphere near +X.
    let side = 160_usize;
    let extent = 0.12_f64;
    let mut cloud = Vec::with_capacity((side + 1) * (side + 1));
    for a in 0..=side {
        let y = -extent + 2.0 * extent * small_f64(a) / small_f64(side);
        for b in 0..=side {
            let z = -extent + 2.0 * extent * small_f64(b) / small_f64(side);
            let x = (1.0 - y * y - z * z).sqrt();
            cloud.push([x, y, z]);
        }
    }
    let mut brute_max = 0.0_f64;
    let mut brute_sum = 0.0_f64;
    for p in &nodes {
        let mut best = f64::INFINITY;
        for q in &cloud {
            let dx = p[0] - q[0];
            let dy = p[1] - q[1];
            let dz = p[2] - q[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best {
                best = d2;
            }
        }
        let distance = best.sqrt();
        if distance > brute_max {
            brute_max = distance;
        }
        brute_sum += distance;
    }
    let brute_mean = brute_sum / small_f64(nu * nv);
    let max_gap = (estimate.max_error - brute_max).abs();
    let mean_gap = (estimate.mean_error - brute_mean).abs();
    println!(
        "sphere estimator max={} mean={} brute max={} mean={} max_gap={} mean_gap={}",
        estimate.max_error, estimate.mean_error, brute_max, brute_mean, max_gap, mean_gap
    );
    assert!(
        max_gap <= 5e-3,
        "estimator/brute-force max gap {max_gap:e} exceeds 5e-3"
    );
    assert!(
        mean_gap <= 5e-3,
        "estimator/brute-force mean gap {mean_gap:e} exceeds 5e-3"
    );
    assert!(brute_max >= expected_max - 1e-9);
    Ok(())
}

#[test]
fn already_good_patch_accepts_first_candidate_without_inserting_knots() -> Result<(), Box<dyn Error>>
{
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.5,
        tol: 1e-10,
    };
    let grid = plane_grid(6, 5, 0.0);
    let edges = planar_edges(0.0)?;
    let opts = opts_with(1e-9, 4, 12);
    let (surface, report) = fit_patch_refined(&grid, &edges, &spec, &opts)?;
    assert_eq!(report.iterations, 1);
    assert_eq!(report.control_points, 16);
    assert!(
        report.max_error <= 1e-12,
        "plane max_error {}",
        report.max_error
    );
    assert!(
        report.mean_error <= 1e-12,
        "plane mean_error {}",
        report.mean_error
    );
    assert!(
        (0.0..=1.0).contains(&report.worst_parameter)
            && (0.0..=1.0).contains(&report.worst_parameter_v),
        "plane worst parameter within the unit square"
    );
    assert_edges_copied(&surface, &edges);

    let (single, _) = fit_patch(&grid, &edges, &spec, &opts)?;
    assert_eq!(surface.knots_u(), single.knots_u());
    assert_eq!(surface.knots_v(), single.knots_v());
    assert_eq!(surface.ctrl().points().len(), single.ctrl().points().len());
    for (a, b) in surface.ctrl().points().iter().zip(single.ctrl().points()) {
        assert_point_bits(*a, *b, "single-fit surface control");
    }
    Ok(())
}

#[test]
fn refinement_reaches_tolerance_and_uses_refined_edges() -> Result<(), Box<dyn Error>> {
    let field = product_bump_field(0.05, PI)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let grid = bump_grid(21, 21, 0.05, 0.0);
    let edges = planar_edges(0.0)?;
    let opts = opts_with(3e-3, 4, 12);
    let (surface, report) = fit_patch_refined(&grid, &edges, &spec, &opts)?;
    assert!(report.iterations > 1, "expected refinement, got {report:?}");
    assert!(report.max_error <= opts.tolerance);
    assert_eq!(
        report.control_points,
        surface.ctrl().rows() * surface.ctrl().cols()
    );
    let expected_side = 4 + 2 * (report.iterations - 1);
    assert_eq!(surface.ctrl().rows(), expected_side);
    assert_eq!(surface.ctrl().cols(), expected_side);
    let mut expected_edges = edges.clone();
    for _ in 1..report.iterations {
        expected_edges = refine_patch_edges(&expected_edges)?;
    }
    assert_edges_copied(&surface, &expected_edges);

    let dense = (4 * (grid.nu - 1) + 1, 4 * (grid.nv - 1) + 1);
    let estimate = estimate_patch_error(&surface, &spec, dense)?;
    assert_eq!(report.max_error.to_bits(), estimate.max_error.to_bits());
    assert_eq!(report.mean_error.to_bits(), estimate.mean_error.to_bits());
    assert_eq!(
        report.worst_parameter.to_bits(),
        estimate.worst_parameter.to_bits()
    );
    assert_eq!(
        report.worst_parameter_v.to_bits(),
        estimate.worst_parameter_v.to_bits()
    );
    println!(
        "bump refinement: iterations={} controls={} max_error={:.6e} mean_error={:.6e} worst=({:.4},{:.4})",
        report.iterations,
        report.control_points,
        report.max_error,
        report.mean_error,
        report.worst_parameter,
        report.worst_parameter_v
    );

    let (again_surface, again_report) = fit_patch_refined(&grid, &edges, &spec, &opts)?;
    assert_eq!(report, again_report);
    for (a, b) in surface
        .ctrl()
        .points()
        .iter()
        .zip(again_surface.ctrl().points())
    {
        assert_point_bits(*a, *b, "deterministic refined control");
    }
    Ok(())
}

#[test]
fn budget_exhaustion_reports_achieved_error_and_never_accepts() -> Result<(), Box<dyn Error>> {
    let field = product_bump_field(0.05, PI)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let grid = bump_grid(21, 21, 0.05, 0.0);
    let edges = planar_edges(0.0)?;
    let dense = (4 * (grid.nu - 1) + 1, 4 * (grid.nv - 1) + 1);

    let loose = opts_with(1.0, 4, 12);
    let (initial_surface, initial_report) = fit_patch_refined(&grid, &edges, &spec, &loose)?;
    assert_eq!(initial_report.iterations, 1);
    assert_eq!(initial_report.control_points, 16);
    let initial_estimate = estimate_patch_error(&initial_surface, &spec, dense)?;
    assert_eq!(
        initial_report.max_error.to_bits(),
        initial_estimate.max_error.to_bits()
    );
    assert!(initial_report.max_error > 3e-3);

    // Budget 8: candidates at 4, 6 and 8 controls per direction, then stop.
    let tight = opts_with(1e-9, 4, 8);
    let error = fit_patch_refined(&grid, &edges, &spec, &tight)
        .expect_err("tight tolerance must exhaust the budget");
    let FitError::ToleranceNotMet { report } = &error else {
        return Err(format!("expected ToleranceNotMet, got {error:?}").into());
    };
    assert_eq!(report.iterations, 3);
    assert_eq!(report.control_points, 64);
    assert!(report.max_error > tight.tolerance);
    assert!(report.mean_error <= report.max_error);
    let mut final_edges = edges.clone();
    final_edges = refine_patch_edges(&final_edges)?;
    final_edges = refine_patch_edges(&final_edges)?;
    let (final_surface, _) = fit_patch(&grid, &final_edges, &spec, &opts_with(1.0, 4, 8))?;
    let final_estimate = estimate_patch_error(&final_surface, &spec, dense)?;
    assert_eq!(
        report.max_error.to_bits(),
        final_estimate.max_error.to_bits()
    );
    assert_eq!(
        report.mean_error.to_bits(),
        final_estimate.mean_error.to_bits()
    );
    assert_eq!(
        report.worst_parameter.to_bits(),
        final_estimate.worst_parameter.to_bits()
    );
    assert_eq!(
        report.worst_parameter_v.to_bits(),
        final_estimate.worst_parameter_v.to_bits()
    );
    assert!(error.to_string().contains("did not meet tolerance"));
    println!(
        "budget exhaustion: iterations={} controls={} achieved max_error={:.6e} mean_error={:.6e}",
        report.iterations, report.control_points, report.max_error, report.mean_error
    );

    // Budget 4: no +2 step fits, so the loop reports the initial candidate.
    let no_room = opts_with(1e-9, 4, 4);
    let error = fit_patch_refined(&grid, &edges, &spec, &no_room)
        .expect_err("tolerance within one candidate is impossible");
    let FitError::ToleranceNotMet {
        report: first_report,
    } = &error
    else {
        return Err(format!("expected ToleranceNotMet, got {error:?}").into());
    };
    assert_eq!(first_report.iterations, 1);
    assert_eq!(first_report.control_points, 16);
    assert_eq!(
        first_report.max_error.to_bits(),
        initial_report.max_error.to_bits()
    );
    assert_eq!(
        first_report.mean_error.to_bits(),
        initial_report.mean_error.to_bits()
    );
    Ok(())
}

#[test]
fn adjacent_patches_keep_shared_refined_edge_bit_identical() -> Result<(), Box<dyn Error>> {
    let field = product_bump_field(0.05, 2.0 * PI)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let grid_a = periodic_bump_grid(21, 21, 0.05, 0.0);
    let grid_b = periodic_bump_grid(21, 21, 0.05, 1.0);
    let edges_a = planar_edges(0.0)?;
    let edges_b = planar_edges(1.0)?;
    // Shared edge: A.c1 (v = 1) and B.c0 (v = 0) start bit-identical.
    assert_eq!(edges_a.c1.knots().len(), edges_b.c0.knots().len());
    for index in 0..edges_a.c1.ctrl().len() {
        let left = edges_a.c1.ctrl().get(index).ok_or("A c1 ctrl")?;
        let right = edges_b.c0.ctrl().get(index).ok_or("B c0 ctrl")?;
        assert_point_bits(*left, *right, "initial shared edge");
    }
    let opts = opts_with(3e-3, 4, 12);
    let (surface_a, report_a) = fit_patch_refined(&grid_a, &edges_a, &spec, &opts)?;
    let (surface_b, report_b) = fit_patch_refined(&grid_b, &edges_b, &spec, &opts)?;
    assert!(report_a.iterations > 1);
    assert_eq!(
        report_a.iterations, report_b.iterations,
        "translated bumps refine equally"
    );
    let rows_a = surface_a.ctrl().rows();
    let cols_a = surface_a.ctrl().cols();
    let rows_b = surface_b.ctrl().rows();
    let cols_b = surface_b.ctrl().cols();
    assert_eq!(rows_a, rows_b);
    assert_eq!(cols_a, cols_b);
    for i in 0..rows_a {
        let a_shared = surface_a
            .ctrl()
            .get(i, cols_a - 1)
            .ok_or("A shared control")?;
        let b_shared = surface_b.ctrl().get(i, 0).ok_or("B shared control")?;
        assert_point_bits(a_shared, b_shared, &format!("shared row {i}"));
    }
    assert_eq!(surface_a.knots_u(), surface_b.knots_u());
    Ok(())
}

#[test]
fn estimator_reports_typed_field_and_resolution_errors() -> Result<(), Box<dyn Error>> {
    let plane_surface = flat_plane_surface()?;
    let plane = plane_field()?;
    let plane_spec = SurfaceSpec {
        field: &plane,
        level: 0.5,
        tol: 1e-10,
    };
    let nan = f64::NAN;

    assert!(matches!(
        estimate_patch_error(
            &plane_surface,
            &SurfaceSpec {
                field: &plane,
                level: nan,
                tol: 1e-10
            },
            (3, 3)
        ),
        Err(FitError::InvalidLevel { level }) if level.is_nan()
    ));
    for resolution in [(0, 3), (1, 4), (4, 1), (2001, 2001)] {
        assert!(matches!(
            estimate_patch_error(&plane_surface, &plane_spec, resolution),
            Err(FitError::InvalidEstimateResolution { nu, nv })
                if (nu, nv) == resolution
        ));
    }

    let missing = missing_param_field()?;
    let missing_spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-10,
    };
    assert!(matches!(
        estimate_patch_error(&plane_surface, &missing_spec, (2, 2)),
        Err(FitError::FieldEvaluation { sample: 0 })
    ));

    let not_finite = constant_field(nan)?;
    let not_finite_spec = SurfaceSpec {
        field: &not_finite,
        level: 0.0,
        tol: 1e-10,
    };
    assert!(matches!(
        estimate_patch_error(&plane_surface, &not_finite_spec, (2, 2)),
        Err(FitError::NonFiniteField { sample: 0 })
    ));

    let zero = constant_field(0.0)?;
    let zero_spec = SurfaceSpec {
        field: &zero,
        level: 0.0,
        tol: 1e-10,
    };
    assert!(matches!(
        estimate_patch_error(&plane_surface, &zero_spec, (2, 2)),
        Err(FitError::DegenerateGradient {
            sample: 0,
            gradient_norm
        }) if gradient_norm == 0.0
    ));

    let overflow = overflow_field()?;
    let overflow_spec = SurfaceSpec {
        field: &overflow,
        level: -1e308,
        tol: 1e-10,
    };
    let at_one = bilinear_surface([
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ])?;
    assert!(matches!(
        estimate_patch_error(&at_one, &overflow_spec, (2, 2)),
        Err(FitError::NonFiniteError { sample: 0 })
    ));
    Ok(())
}

#[test]
fn new_fit_error_variants_display_without_source() {
    let nan = f64::NAN;
    let cases = [
        FitError::InvalidLevel { level: nan },
        FitError::InvalidEstimateResolution { nu: 1, nv: 4 },
        FitError::FieldEvaluation { sample: 7 },
        FitError::NonFiniteField { sample: 8 },
        FitError::DegenerateGradient {
            sample: 9,
            gradient_norm: 0.0,
        },
        FitError::InitialControlPointsOverBudget { u: 4, v: 5, max: 3 },
    ];
    for error in &cases {
        assert_ne!(error.to_string(), "");
        assert!(std::error::Error::source(error).is_none());
    }
    assert!(
        FitError::InvalidEstimateResolution { nu: 1, nv: 4 }
            .to_string()
            .contains("resolution")
    );
    assert!(
        FitError::FieldEvaluation { sample: 7 }
            .to_string()
            .contains("sample 7")
    );
    assert!(
        FitError::DegenerateGradient {
            sample: 9,
            gradient_norm: 0.0
        }
        .to_string()
        .contains("gradient")
    );
    assert!(
        FitError::InitialControlPointsOverBudget { u: 4, v: 5, max: 3 }
            .to_string()
            .contains("budget")
    );
    assert!(
        std::error::Error::source(&FitError::Spline(SplineError::NonFiniteParameter)).is_some()
    );
}

#[test]
fn refinement_validates_in_order_and_reports_typed_failures() -> Result<(), Box<dyn Error>> {
    let field = plane_field()?;
    let zero = constant_field(0.0)?;
    let grid = plane_grid(5, 6, 0.0);
    let edges_45 = planar_edges_with(3, 4, 5, 0.0)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.5,
        tol: 1e-10,
    };
    let opts = opts_with(1e-3, 4, 4);

    let bad_grid = make_grid(1, 1, vec![[0.0; 3]]);
    let bad_level = SurfaceSpec {
        field: &field,
        level: f64::NAN,
        tol: 1e-10,
    };
    let bad_opts = FitOpts { degree: 0, ..opts };

    // 1. Options before grid, edges and level.
    assert!(matches!(
        fit_patch_refined(&bad_grid, &edges_45, &bad_level, &bad_opts),
        Err(FitError::UnsupportedDegree { degree: 0 })
    ));
    // 2. Grid before edges and level.
    assert!(matches!(
        fit_patch_refined(&bad_grid, &edges_45, &bad_level, &opts),
        Err(FitError::InvalidSampleGrid {
            nu: 1,
            nv: 1,
            len: 1
        })
    ));
    // 3. Edges before level: replace d0 with a degree-2 curve.
    let mut bad_edges = edges_45.clone();
    bad_edges.d0 = curve(2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &[[0.0; 3]; 3])?;
    assert!(matches!(
        fit_patch_refined(&grid, &bad_edges, &bad_level, &opts),
        Err(FitError::EdgeDegreeMismatch {
            edge: BoundaryCurve::D0,
            expected: 3,
            actual: 2
        })
    ));
    // 4. Level before initial over-budget edge check.
    assert!(matches!(
        fit_patch_refined(&grid, &edges_45, &bad_level, &opts),
        Err(FitError::InvalidLevel { level }) if level.is_nan()
    ));
    // 5. Initial control count over budget.
    assert!(matches!(
        fit_patch_refined(&grid, &edges_45, &spec, &opts),
        Err(FitError::InitialControlPointsOverBudget { u: 4, v: 5, max: 4 })
    ));

    // Candidate fit errors propagate (A11 validation inside the loop) and
    // estimator field errors propagate from the first dense sample.
    let good_edges = planar_edges(0.0)?;
    let grid44 = plane_grid(5, 5, 0.0);
    let good_opts = opts_with(1e-3, 4, 16);
    let zero_spec = SurfaceSpec {
        field: &zero,
        level: 0.5,
        tol: 1e-10,
    };
    assert!(matches!(
        fit_patch_refined(&grid44, &good_edges, &zero_spec, &good_opts),
        Err(FitError::DegenerateGradient {
            sample: 0,
            gradient_norm
        }) if gradient_norm == 0.0
    ));

    let mut shifted = good_edges.clone();
    shifted.d0 = curve(
        3,
        &clamped_uniform_knots(3, 4),
        &[
            [0.0, 0.0, 0.6],
            [0.0, 0.33, 0.5],
            [0.0, 0.66, 0.5],
            [0.0, 1.0, 0.5],
        ],
    )?;
    assert!(matches!(
        fit_patch_refined(&grid44, &shifted, &spec, &good_opts),
        Err(FitError::CornerMismatch { corner: 0, .. })
    ));
    Ok(())
}
