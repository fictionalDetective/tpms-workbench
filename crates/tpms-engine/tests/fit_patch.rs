// SPDX-License-Identifier: Apache-2.0

//! P1-14 fixed-boundary surface-fit tests against independent oracles.
//!
//! Public `fit_patch` tests live here because constructing `SurfaceSpec`
//! requires `tpms_field::Field`; `tpms-fit` keeps only its allowed
//! `tpms-trace` dependency. Oracles use recursive Cox-de Boor basis values and
//! dense Gaussian-elimination normal solves independent of A1/A2/A9/A10/A11.

use std::error::Error;
use std::f64::consts::PI;

use tpms_field::{Arena, Field, Preset};
use tpms_fit::{
    BSplineCurve, BSplineSurface, ControlGrid, FitError, FitOpts, FitReport, Parameterization,
    PatchEdges, eval_surface, fit_patch,
};
use tpms_trace::{
    BoundaryCurve, Cell, LayoutOpts, SampleGrid, SplitOpts, SurfaceSpec, build_layout,
    sample_patch, split_layout,
};

const TAU: f64 = 2.0 * PI;

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn gyroid_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = Preset::Gyroid.build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn patch_spec(field: &Field) -> SurfaceSpec<'_> {
    SurfaceSpec {
        field,
        level: 0.0,
        tol: 1e-10,
    }
}

fn opts_with(degree: usize, tolerance: f64) -> FitOpts {
    FitOpts {
        degree,
        parameterization: Parameterization::ChordLength,
        tolerance,
        min_control_points: degree + 1,
        max_control_points: 64,
    }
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

fn known_control(i: usize, j: usize) -> [f64; 3] {
    let x = small_f64(i);
    let y = small_f64(j);
    [
        0.35 * x + 0.4 * (0.7 * x + 0.9 * y).sin(),
        0.25 * y + 0.3 * (0.5 * x - 0.8 * y).cos(),
        0.2 * (0.6 * x + 0.4 * y).sin() + 0.05 * x * y,
    ]
}

fn known_surface(degree: usize, n_u: usize, n_v: usize) -> Result<BSplineSurface, Box<dyn Error>> {
    let mut points = Vec::with_capacity(n_u * n_v);
    for i in 0..n_u {
        for j in 0..n_v {
            points.push(known_control(i, j));
        }
    }
    let grid = ControlGrid::new(n_u, n_v, points)?;
    let knots_u = clamped_uniform_knots(degree, n_u);
    let knots_v = clamped_uniform_knots(degree, n_v);
    Ok(BSplineSurface::new(degree, degree, knots_u, knots_v, grid)?)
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

fn sample_surface_grid(
    surface: &BSplineSurface,
    nu: usize,
    nv: usize,
) -> Result<SampleGrid, Box<dyn Error>> {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            points.push(eval_surface(surface, u, v)?);
        }
    }
    Ok(make_grid(nu, nv, points))
}

fn edges_from_surface(surface: &BSplineSurface) -> Result<PatchEdges, Box<dyn Error>> {
    let n_u = surface.ctrl().rows();
    let n_v = surface.ctrl().cols();
    let degree = surface.deg_u();
    let mut c0_ctrl = Vec::with_capacity(n_u);
    let mut c1_ctrl = Vec::with_capacity(n_u);
    let mut d0_ctrl = Vec::with_capacity(n_v);
    let mut d1_ctrl = Vec::with_capacity(n_v);
    for i in 0..n_u {
        c0_ctrl.push(surface.ctrl().get(i, 0).ok_or("missing c0 control")?);
        c1_ctrl.push(surface.ctrl().get(i, n_v - 1).ok_or("missing c1 control")?);
    }
    for j in 0..n_v {
        d0_ctrl.push(surface.ctrl().get(0, j).ok_or("missing d0 control")?);
        d1_ctrl.push(surface.ctrl().get(n_u - 1, j).ok_or("missing d1 control")?);
    }
    Ok(PatchEdges {
        c0: curve(degree, surface.knots_u(), &c0_ctrl)?,
        c1: curve(degree, surface.knots_u(), &c1_ctrl)?,
        d0: curve(surface.deg_v(), surface.knots_v(), &d0_ctrl)?,
        d1: curve(surface.deg_v(), surface.knots_v(), &d1_ctrl)?,
    })
}

fn point_bits_equal(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn assert_point_bits(actual: [f64; 3], expected: [f64; 3], label: &str) {
    assert!(
        point_bits_equal(actual, expected),
        "{label}: expected {expected:?}, got {actual:?}"
    );
}

fn assert_edges_copied(surface: &BSplineSurface, edges: &PatchEdges) {
    let n_u = edges.c0.ctrl().len();
    let n_v = edges.d0.ctrl().len();
    assert_eq!(surface.ctrl().rows(), n_u, "surface control rows");
    assert_eq!(surface.ctrl().cols(), n_v, "surface control cols");
    assert_eq!(surface.deg_u(), edges.c0.degree(), "surface u degree");
    assert_eq!(surface.deg_v(), edges.d0.degree(), "surface v degree");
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

fn assert_surfaces_bits_equal(left: &BSplineSurface, right: &BSplineSurface) {
    assert_eq!(left.deg_u(), right.deg_u());
    assert_eq!(left.deg_v(), right.deg_v());
    assert_eq!(left.ctrl().rows(), right.ctrl().rows());
    assert_eq!(left.ctrl().cols(), right.ctrl().cols());
    let lp = left.ctrl().points();
    let rp = right.ctrl().points();
    assert_eq!(lp.len(), rp.len());
    for (index, (&a, &b)) in lp.iter().zip(rp.iter()).enumerate() {
        assert_point_bits(a, b, &format!("control {index}"));
    }
    for (index, (&a, &b)) in left
        .knots_u()
        .iter()
        .zip(right.knots_u().iter())
        .enumerate()
    {
        assert_eq!(a.to_bits(), b.to_bits(), "u knot {index}");
    }
    for (index, (&a, &b)) in left
        .knots_v()
        .iter()
        .zip(right.knots_v().iter())
        .enumerate()
    {
        assert_eq!(a.to_bits(), b.to_bits(), "v knot {index}");
    }
}

fn boundary_only_surface(
    edges: &PatchEdges,
    degree: usize,
) -> Result<BSplineSurface, Box<dyn Error>> {
    let n_u = edges.c0.ctrl().len();
    let n_v = edges.d0.ctrl().len();
    let mut points = vec![[0.0; 3]; n_u * n_v];
    for (i, &point) in edges.c0.ctrl().iter().enumerate() {
        points[i * n_v] = point;
    }
    for (i, &point) in edges.c1.ctrl().iter().enumerate() {
        points[i * n_v + (n_v - 1)] = point;
    }
    for (j, &point) in edges.d0.ctrl().iter().enumerate() {
        points[j] = point;
    }
    for (j, &point) in edges.d1.ctrl().iter().enumerate() {
        points[(n_u - 1) * n_v + j] = point;
    }
    let grid = ControlGrid::new(n_u, n_v, points)?;
    Ok(BSplineSurface::new(
        degree,
        degree,
        edges.c0.knots().to_vec(),
        edges.d0.knots().to_vec(),
        grid,
    )?)
}

fn force_grid_corners(grid: &mut SampleGrid, edges: &PatchEdges) -> Result<(), Box<dyn Error>> {
    let last_i = grid.nu.checked_sub(1).ok_or("empty grid nu")?;
    let last_j = grid.nv.checked_sub(1).ok_or("empty grid nv")?;
    let c0_first = *edges.c0.ctrl().first().ok_or("empty c0")?;
    let c0_last = *edges.c0.ctrl().last().ok_or("empty c0")?;
    let c1_first = *edges.c1.ctrl().first().ok_or("empty c1")?;
    let c1_last = *edges.c1.ctrl().last().ok_or("empty c1")?;
    let slots = [
        (grid.index(0, 0), c0_first),
        (grid.index(last_i, 0), c0_last),
        (grid.index(0, last_j), c1_first),
        (grid.index(last_i, last_j), c1_last),
    ];
    for (index, point) in slots {
        let index = index.ok_or("grid corner index")?;
        let slot = grid.points.get_mut(index).ok_or("grid corner slot")?;
        *slot = point;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Independent reference oracle: recursive Cox-de Boor basis, dense normal
// systems solved by Gaussian elimination with partial pivoting.
// ---------------------------------------------------------------------------

fn oracle_basis(i: usize, p: usize, u: f64, knots: &[f64], n_ctrl: usize) -> f64 {
    if i >= n_ctrl {
        return 0.0;
    }
    if p == 0 {
        if i + 1 == n_ctrl && u >= knots[n_ctrl] {
            return 1.0;
        }
        if knots[i] <= u && u < knots[i + 1] {
            return 1.0;
        }
        return 0.0;
    }
    let mut sum = 0.0;
    let d1 = knots[i + p] - knots[i];
    if d1 != 0.0 {
        sum += (u - knots[i]) / d1 * oracle_basis(i, p - 1, u, knots, n_ctrl);
    }
    let d2 = knots[i + p + 1] - knots[i + 1];
    if d2 != 0.0 {
        sum += (knots[i + p + 1] - u) / d2 * oracle_basis(i + 1, p - 1, u, knots, n_ctrl);
    }
    sum
}

fn oracle_table(params: &[f64], n_ctrl: usize, p: usize, knots: &[f64]) -> Vec<Vec<f64>> {
    params
        .iter()
        .map(|&u| {
            (0..n_ctrl)
                .map(|i| oracle_basis(i, p, u, knots, n_ctrl))
                .collect()
        })
        .collect()
}

fn dense_solve(matrix: &[Vec<f64>], rhs: &mut [f64]) -> Result<(), Box<dyn Error>> {
    let n = matrix.len();
    if rhs.len() != n {
        return Err("dense reference right-hand side length mismatch".into());
    }
    let mut a = matrix.to_vec();
    for col in 0..n {
        let mut pivot = col;
        for row in (col + 1)..n {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col] == 0.0 || !a[pivot][col].is_finite() {
            return Err("singular dense reference system".into());
        }
        if pivot != col {
            a.swap(col, pivot);
            rhs.swap(col, pivot);
        }
        let diag = a[col][col];
        for row in (col + 1)..n {
            let factor = a[row][col] / diag;
            if factor == 0.0 {
                continue;
            }
            for k in col..n {
                a[row][k] -= factor * a[col][k];
            }
            rhs[row] -= factor * rhs[col];
        }
    }
    for row in (0..n).rev() {
        let mut sum = rhs[row];
        for k in (row + 1)..n {
            sum -= a[row][k] * rhs[k];
        }
        rhs[row] = sum / a[row][row];
    }
    Ok(())
}

fn reference_controls(
    grid: &SampleGrid,
    edges: &PatchEdges,
    degree: usize,
) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    let n_u = edges.c0.ctrl().len();
    let n_v = edges.d0.ctrl().len();
    let mut ctrl = vec![[0.0; 3]; n_u * n_v];
    for (i, &point) in edges.c0.ctrl().iter().enumerate() {
        ctrl[i * n_v] = point;
    }
    for (i, &point) in edges.c1.ctrl().iter().enumerate() {
        ctrl[i * n_v + (n_v - 1)] = point;
    }
    for (j, &point) in edges.d0.ctrl().iter().enumerate() {
        ctrl[j] = point;
    }
    for (j, &point) in edges.d1.ctrl().iter().enumerate() {
        ctrl[(n_u - 1) * n_v + j] = point;
    }
    let bu = oracle_table(&uniform_params(grid.nu), n_u, degree, edges.c0.knots());
    let bv = oracle_table(&uniform_params(grid.nv), n_v, degree, edges.d0.knots());
    let mut residual = vec![[0.0; 3]; grid.nu * grid.nv];
    for i in 0..grid.nu {
        for j in 0..grid.nv {
            let mut fixed = [0.0; 3];
            for a in 0..n_u {
                for b in 0..n_v {
                    if a != 0 && a != n_u - 1 && b != 0 && b != n_v - 1 {
                        continue;
                    }
                    let weight = bu[i][a] * bv[j][b];
                    let point = ctrl[a * n_v + b];
                    for c in 0..3 {
                        fixed[c] += weight * point[c];
                    }
                }
            }
            let sample = grid.point(i, j).ok_or("grid point missing")?;
            residual[i * grid.nv + j] = [
                sample[0] - fixed[0],
                sample[1] - fixed[1],
                sample[2] - fixed[2],
            ];
        }
    }
    let mu = n_u - 2;
    let mv = n_v - 2;
    if mu == 0 || mv == 0 {
        return Ok(ctrl);
    }
    let mut gram_u = vec![vec![0.0; mu]; mu];
    for (a, gram_row) in gram_u.iter_mut().enumerate() {
        for (b, slot) in gram_row.iter_mut().enumerate() {
            let mut sum = 0.0;
            for row in &bu {
                sum += row[a + 1] * row[b + 1];
            }
            *slot = sum;
        }
    }
    let mut gram_v = vec![vec![0.0; mv]; mv];
    for (a, gram_row) in gram_v.iter_mut().enumerate() {
        for (b, slot) in gram_row.iter_mut().enumerate() {
            let mut sum = 0.0;
            for row in &bv {
                sum += row[a + 1] * row[b + 1];
            }
            *slot = sum;
        }
    }
    for coordinate in 0..3 {
        let mut rhs = vec![vec![0.0; mv]; mu];
        for a in 0..mu {
            for b in 0..mv {
                let mut sum = 0.0;
                for i in 0..grid.nu {
                    for j in 0..grid.nv {
                        sum += bu[i][a + 1] * bv[j][b + 1] * residual[i * grid.nv + j][coordinate];
                    }
                }
                rhs[a][b] = sum;
            }
        }
        let mut intermediate = vec![vec![0.0; mv]; mu];
        for b in 0..mv {
            let mut column: Vec<f64> = (0..mu).map(|a| rhs[a][b]).collect();
            dense_solve(&gram_u, &mut column)?;
            for a in 0..mu {
                intermediate[a][b] = column[a];
            }
        }
        for a in 0..mu {
            let mut row = intermediate[a].clone();
            dense_solve(&gram_v, &mut row)?;
            for b in 0..mv {
                ctrl[(a + 1) * n_v + (b + 1)][coordinate] = row[b];
            }
        }
    }
    Ok(ctrl)
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

fn reference_report(
    grid: &SampleGrid,
    ctrl: &[[f64; 3]],
    degree: usize,
    knots_u: &[f64],
    knots_v: &[f64],
) -> Result<(FitReport, f64), Box<dyn Error>> {
    let n_u = knots_u.len() - degree - 1;
    let n_v = knots_v.len() - degree - 1;
    let bu = oracle_table(&uniform_params(grid.nu), n_u, degree, knots_u);
    let bv = oracle_table(&uniform_params(grid.nv), n_v, degree, knots_v);
    let us = uniform_params(grid.nu);
    let vs = uniform_params(grid.nv);
    let mut max_error = 0.0;
    let mut second_error = 0.0;
    let mut sum = 0.0;
    let mut worst_u = 0.0;
    let mut worst_v = 0.0;
    for i in 0..grid.nu {
        for j in 0..grid.nv {
            let mut fitted = [0.0; 3];
            for a in 0..n_u {
                for b in 0..n_v {
                    let weight = bu[i][a] * bv[j][b];
                    let point = ctrl[a * n_v + b];
                    for c in 0..3 {
                        fitted[c] += weight * point[c];
                    }
                }
            }
            let sample = grid.point(i, j).ok_or("grid point missing")?;
            let error = distance3(fitted, sample);
            if error > max_error {
                second_error = max_error;
                max_error = error;
                worst_u = us[i];
                worst_v = vs[j];
            } else if error > second_error {
                second_error = error;
            }
            sum += error;
        }
    }
    Ok((
        FitReport {
            max_error,
            mean_error: sum / small_f64(grid.nu * grid.nv),
            control_points: n_u * n_v,
            iterations: 1,
            worst_parameter: worst_u,
            worst_parameter_v: worst_v,
        },
        max_error - second_error,
    ))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn known_surface_recovery_degrees_one_to_five() -> Result<(), Box<dyn Error>> {
    let field = gyroid_field()?;
    let spec = patch_spec(&field);
    for degree in 1..=5 {
        let n_u = degree + 3;
        let n_v = degree + 4;
        let surface = known_surface(degree, n_u, n_v)?;
        let edges = edges_from_surface(&surface)?;
        let grid = sample_surface_grid(&surface, 17, 19)?;
        let opts = opts_with(degree, 1e-9);
        let (fitted, report) = fit_patch(&grid, &edges, &spec, &opts)?;
        assert_edges_copied(&fitted, &edges);
        assert_eq!(report.control_points, n_u * n_v);
        assert_eq!(report.iterations, 1);
        assert!(
            report.max_error <= opts.tolerance,
            "degree {degree}: max error {} above tolerance",
            report.max_error
        );
        let known = surface.ctrl().points();
        let got = fitted.ctrl().points();
        for i in 1..(n_u - 1) {
            for j in 1..(n_v - 1) {
                let index = i * n_v + j;
                for coordinate in 0..3 {
                    let error = (got[index][coordinate] - known[index][coordinate]).abs();
                    assert!(
                        error <= 1e-10,
                        "degree {degree} interior ({i},{j}) coordinate {coordinate}: {error:e}"
                    );
                }
            }
        }
        let reference = reference_controls(&grid, &edges, degree)?;
        for (index, (&actual, &expected)) in got.iter().zip(reference.iter()).enumerate() {
            for coordinate in 0..3 {
                let error = (actual[coordinate] - expected[coordinate]).abs();
                assert!(
                    error <= 1e-10,
                    "degree {degree} reference control {index} coord {coordinate}: {error:e}"
                );
            }
        }
        let (expected_report, max_gap) = reference_report(
            &grid,
            &reference,
            degree,
            edges.c0.knots(),
            edges.d0.knots(),
        )?;
        assert!(
            (report.max_error - expected_report.max_error).abs() <= 1e-10,
            "degree {degree}: max error {} vs reference {}",
            report.max_error,
            expected_report.max_error
        );
        assert!(
            (report.mean_error - expected_report.mean_error).abs() <= 1e-10,
            "degree {degree}: mean error {} vs reference {}",
            report.mean_error,
            expected_report.mean_error
        );
        if max_gap > 1e-12 {
            assert!(
                (report.worst_parameter - expected_report.worst_parameter).abs() <= 1e-12,
                "degree {degree}: worst u {} vs reference {}",
                report.worst_parameter,
                expected_report.worst_parameter
            );
            assert!(
                (report.worst_parameter_v - expected_report.worst_parameter_v).abs() <= 1e-12,
                "degree {degree}: worst v {} vs reference {}",
                report.worst_parameter_v,
                expected_report.worst_parameter_v
            );
        }
        let (again, again_report) = fit_patch(&grid, &edges, &spec, &opts)?;
        assert_surfaces_bits_equal(&fitted, &again);
        assert_eq!(
            report, again_report,
            "degree {degree}: deterministic report"
        );
    }
    Ok(())
}

#[test]
fn non_exact_target_matches_dense_reference_oracle() -> Result<(), Box<dyn Error>> {
    let field = gyroid_field()?;
    let spec = patch_spec(&field);
    let mut compared_worst = false;
    for degree in 1..=5 {
        let n_u = degree + 3;
        let n_v = degree + 4;
        let template = known_surface(degree, n_u, n_v)?;
        let edges = edges_from_surface(&template)?;
        let fixed = boundary_only_surface(&edges, degree)?;
        let nu = 14;
        let nv = 16;
        let us = uniform_params(nu);
        let vs = uniform_params(nv);
        let mut points = Vec::with_capacity(nu * nv);
        for &u in &us {
            for &v in &vs {
                let mut point = eval_surface(&fixed, u, v)?;
                let bump =
                    4.0 * u * (1.0 - u) * v * (1.0 - v) * (0.6 + 0.4 * u) * (0.55 + 0.45 * v);
                point[0] += 0.37 * bump;
                point[1] -= 0.23 * bump;
                point[2] += 0.31 * bump * (PI * u).sin();
                points.push(point);
            }
        }
        let mut grid = make_grid(nu, nv, points);
        force_grid_corners(&mut grid, &edges)?;
        let opts = opts_with(degree, 10.0);
        let (fitted, report) = fit_patch(&grid, &edges, &spec, &opts)?;
        assert_edges_copied(&fitted, &edges);
        assert!(
            report.max_error > 1e-6,
            "degree {degree}: non-exact target should have positive error"
        );
        let reference = reference_controls(&grid, &edges, degree)?;
        let got = fitted.ctrl().points();
        for (index, (&actual, &expected)) in got.iter().zip(reference.iter()).enumerate() {
            for coordinate in 0..3 {
                let error = (actual[coordinate] - expected[coordinate]).abs();
                assert!(
                    error <= 1e-10,
                    "degree {degree} reference control {index} coord {coordinate}: {error:e}"
                );
            }
        }
        let (expected_report, max_gap) = reference_report(
            &grid,
            &reference,
            degree,
            edges.c0.knots(),
            edges.d0.knots(),
        )?;
        assert!(
            (report.max_error - expected_report.max_error).abs() <= 1e-10,
            "degree {degree}: max error {} vs reference {}",
            report.max_error,
            expected_report.max_error
        );
        assert!(
            (report.mean_error - expected_report.mean_error).abs() <= 1e-10,
            "degree {degree}: mean error {} vs reference {}",
            report.mean_error,
            expected_report.mean_error
        );
        if max_gap > 1e-12 {
            compared_worst = true;
            assert!(
                (report.worst_parameter - expected_report.worst_parameter).abs() <= 1e-12,
                "degree {degree}: worst u {} vs reference {}",
                report.worst_parameter,
                expected_report.worst_parameter
            );
            assert!(
                (report.worst_parameter_v - expected_report.worst_parameter_v).abs() <= 1e-12,
                "degree {degree}: worst v {} vs reference {}",
                report.worst_parameter_v,
                expected_report.worst_parameter_v
            );
        }
        assert_eq!(report.control_points, n_u * n_v);
        assert_eq!(report.iterations, 1);
    }
    assert!(
        compared_worst,
        "at least one non-exact degree must have a unique worst sample to compare"
    );
    Ok(())
}

type BilinearFixture = (PatchEdges, Vec<[f64; 3]>);

fn bilinear_fixture(corner00: [f64; 3]) -> Result<BilinearFixture, Box<dyn Error>> {
    let p00 = corner00;
    let p10 = [1.0, 0.0, 0.0];
    let p01 = [0.0, 1.0, 0.0];
    let p11 = [1.0, 1.0, 0.0];
    let knots = clamped_uniform_knots(1, 2);
    let edges = PatchEdges {
        c0: curve(1, &knots, &[p00, p10])?,
        c1: curve(1, &knots, &[p01, p11])?,
        d0: curve(1, &knots, &[p00, p01])?,
        d1: curve(1, &knots, &[p10, p11])?,
    };
    Ok((edges, vec![p00, p10, p01, p11]))
}

#[test]
fn degree_one_two_by_two_copies_boundary_bits_with_no_interior_solve() -> Result<(), Box<dyn Error>>
{
    let field = gyroid_field()?;
    let spec = patch_spec(&field);
    let p00 = [-0.0, 0.0, 0.0];
    let (edges, corners) = bilinear_fixture(p00)?;
    let nu = 5;
    let nv = 4;
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            let mut point = [0.0; 3];
            for coordinate in 0..3 {
                let a = corners[0][coordinate] * (1.0 - u) * (1.0 - v);
                let b = corners[1][coordinate] * u * (1.0 - v);
                let c = corners[2][coordinate] * (1.0 - u) * v;
                let d = corners[3][coordinate] * u * v;
                point[coordinate] = a + b + c + d;
            }
            points.push(point);
        }
    }
    let mut grid = make_grid(nu, nv, points);
    force_grid_corners(&mut grid, &edges)?;
    let opts = opts_with(1, 1e-9);
    let (fitted, report) = fit_patch(&grid, &edges, &spec, &opts)?;
    assert_edges_copied(&fitted, &edges);
    let points = fitted.ctrl().points();
    assert_eq!(points.len(), 4, "2x2 control net");
    assert_eq!(
        points[0][0].to_bits(),
        (-0.0_f64).to_bits(),
        "negative zero boundary bit preserved"
    );
    assert_eq!(report.control_points, 4);
    assert_eq!(report.iterations, 1);
    assert_eq!(report.worst_parameter_v, 0.0);
    assert!(
        report.max_error <= 1e-12,
        "bilinear surface reproduces bilinear grid: {}",
        report.max_error
    );
    Ok(())
}

#[test]
fn report_tracks_first_worst_2d_location_and_tolerance_contract() -> Result<(), Box<dyn Error>> {
    let field = gyroid_field()?;
    let spec = patch_spec(&field);
    let (edges, corners) = bilinear_fixture([0.0, 0.0, 0.0])?;
    let nu = 5;
    let nv = 4;
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            let mut point = [0.0; 3];
            for coordinate in 0..3 {
                point[coordinate] = corners[0][coordinate] * (1.0 - u) * (1.0 - v)
                    + corners[1][coordinate] * u * (1.0 - v)
                    + corners[2][coordinate] * (1.0 - u) * v
                    + corners[3][coordinate] * u * v;
            }
            points.push(point);
        }
    }
    let offset_index = 2 * nv + 1;
    let offset = [0.25, -0.1, 0.05];
    let slot = points.get_mut(offset_index).ok_or("offset slot")?;
    for coordinate in 0..3 {
        slot[coordinate] += offset[coordinate];
    }
    let grid = make_grid(nu, nv, points);
    let loose = opts_with(1, 1.0);
    let (_, report) = fit_patch(&grid, &edges, &spec, &loose)?;
    let expected_max = offset[0].hypot(offset[1]).hypot(offset[2]);
    assert!(
        (report.max_error - expected_max).abs() <= 1e-12,
        "max error {} vs {expected_max}",
        report.max_error
    );
    assert!(
        (report.mean_error - expected_max / 20.0).abs() <= 1e-12,
        "mean error {}",
        report.mean_error
    );
    assert_eq!(report.worst_parameter, 2.0 / 4.0);
    assert_eq!(report.worst_parameter_v, 1.0 / 3.0);
    assert_eq!(report.control_points, 4);
    assert_eq!(report.iterations, 1);
    let tight = opts_with(1, 1e-12);
    match fit_patch(&grid, &edges, &spec, &tight) {
        Err(FitError::ToleranceNotMet {
            report: tight_report,
        }) => {
            assert_eq!(tight_report, report, "achieved report survives rejection");
            assert!(tight_report.max_error > tight.tolerance);
        }
        other => return Err(format!("expected ToleranceNotMet, got {other:?}").into()),
    }
    Ok(())
}

fn vertical_controls(s: f64, n_v: usize) -> Vec<[f64; 3]> {
    let vs = uniform_params(n_v);
    vs.into_iter().map(|v| analytic_patch(s, v)).collect()
}

fn horizontal_controls(t: f64, s_start: f64, s_end: f64, n_u: usize) -> Vec<[f64; 3]> {
    let us = uniform_params(n_u);
    us.into_iter()
        .map(|u| analytic_patch(s_start + (s_end - s_start) * u, t))
        .collect()
}

fn analytic_patch(s: f64, t: f64) -> [f64; 3] {
    let a = PI * s;
    let b = PI * t;
    [
        0.5 + s + 0.1 * (2.0 * a).sin() * b.cos(),
        0.25 + 0.8 * t + 0.08 * a.sin(),
        0.15 * (a * b).sin() + 0.05 * s * t,
    ]
}

#[test]
fn watertight_neighbours_share_bit_identical_edge_controls() -> Result<(), Box<dyn Error>> {
    let field = gyroid_field()?;
    let spec = patch_spec(&field);
    let degree = 3;
    let n_u = 6;
    let n_v = 7;
    let knots_u = clamped_uniform_knots(degree, n_u);
    let knots_v = clamped_uniform_knots(degree, n_v);
    let left_v = vertical_controls(0.0, n_v);
    let mid_v = vertical_controls(0.5, n_v);
    let right_v = vertical_controls(1.0, n_v);

    let mut bottom_left = horizontal_controls(0.0, 0.0, 0.5, n_u);
    let mut top_left = horizontal_controls(1.0, 0.0, 0.5, n_u);
    let mut bottom_right = horizontal_controls(0.0, 0.5, 1.0, n_u);
    let mut top_right = horizontal_controls(1.0, 0.5, 1.0, n_u);
    set_endpoints(&mut bottom_left, left_v[0], mid_v[0])?;
    set_endpoints(&mut top_left, left_v[n_v - 1], mid_v[n_v - 1])?;
    set_endpoints(&mut bottom_right, mid_v[0], right_v[0])?;
    set_endpoints(&mut top_right, mid_v[n_v - 1], right_v[n_v - 1])?;

    let left_edges = PatchEdges {
        c0: curve(degree, &knots_u, &bottom_left)?,
        c1: curve(degree, &knots_u, &top_left)?,
        d0: curve(degree, &knots_v, &left_v)?,
        d1: curve(degree, &knots_v, &mid_v)?,
    };
    let right_edges = PatchEdges {
        c0: curve(degree, &knots_u, &bottom_right)?,
        c1: curve(degree, &knots_u, &top_right)?,
        d0: left_edges.d1.clone(),
        d1: curve(degree, &knots_v, &right_v)?,
    };

    let mut grid_left = analytic_grid(0.0, 0.5, 13, 11);
    let mut grid_right = analytic_grid(0.5, 1.0, 13, 11);
    force_grid_corners(&mut grid_left, &left_edges)?;
    force_grid_corners(&mut grid_right, &right_edges)?;
    let opts = opts_with(degree, 0.2);
    let (left_surface, left_report) = fit_patch(&grid_left, &left_edges, &spec, &opts)?;
    let (right_surface, right_report) = fit_patch(&grid_right, &right_edges, &spec, &opts)?;
    assert_edges_copied(&left_surface, &left_edges);
    assert_edges_copied(&right_surface, &right_edges);

    let ctrl_cols = left_edges.d0.ctrl().len();
    let ctrl_rows = left_edges.c0.ctrl().len();
    let left_points = left_surface.ctrl().points();
    let right_points = right_surface.ctrl().points();
    for j in 0..ctrl_cols {
        let left_index = (ctrl_rows - 1) * ctrl_cols + j;
        let right_index = j;
        assert_point_bits(
            left_points[left_index],
            right_points[right_index],
            "shared watertight edge control",
        );
        assert_point_bits(
            left_points[left_index],
            left_edges.d1.ctrl()[j],
            "left shared edge curve control",
        );
        assert_point_bits(
            right_points[right_index],
            right_edges.d0.ctrl()[j],
            "right shared edge curve control",
        );
    }
    assert_eq!(left_report.control_points, ctrl_rows * ctrl_cols);
    assert_eq!(right_report.control_points, ctrl_rows * ctrl_cols);
    Ok(())
}

fn set_endpoints(
    ctrl: &mut [[f64; 3]],
    first: [f64; 3],
    last: [f64; 3],
) -> Result<(), Box<dyn Error>> {
    *ctrl.first_mut().ok_or("missing first control")? = first;
    *ctrl.last_mut().ok_or("missing last control")? = last;
    Ok(())
}

fn analytic_grid(s_start: f64, s_end: f64, nu: usize, nv: usize) -> SampleGrid {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            points.push(analytic_patch(s_start + (s_end - s_start) * u, v));
        }
    }
    make_grid(nu, nv, points)
}

#[test]
fn gyroid_test_cell_quads_fit_with_exact_boundaries() -> Result<(), Box<dyn Error>> {
    let field = gyroid_field()?;
    let spec = patch_spec(&field);
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let layout = build_layout(&spec, cell, &LayoutOpts::default())?;
    let split = split_layout(&spec, &layout, &SplitOpts::default())?;
    assert_eq!(split.quads.len(), 48, "gyroid quads");
    let degree = 3;
    let resolution = (9, 9);
    let mut max_error = 0.0_f64;
    let mut worst_location = 0.0_f64;
    let mut worst_location_v = 0.0_f64;
    for quad in &split.quads {
        let grid = sample_patch(&spec, quad, resolution)?;
        let edges = edges_from_grid(&grid, degree)?;
        let opts = opts_with(degree, 0.25);
        let (fitted, report) = fit_patch(&grid, &edges, &spec, &opts)?;
        assert_edges_copied(&fitted, &edges);
        assert_eq!(report.control_points, grid.nu * grid.nv);
        assert_eq!(report.iterations, 1);
        assert!(report.max_error <= opts.tolerance);
        if report.max_error > max_error {
            max_error = report.max_error;
            worst_location = report.worst_parameter;
            worst_location_v = report.worst_parameter_v;
        }
    }
    println!(
        "gyroid 48 quads 9x9 fixed-boundary fit: max_error={max_error:.6e} at (u,v)=({worst_location:.6},{worst_location_v:.6})"
    );
    assert!((0.0..=1.0).contains(&worst_location));
    assert!((0.0..=1.0).contains(&worst_location_v));
    Ok(())
}

fn edges_from_grid(grid: &SampleGrid, degree: usize) -> Result<PatchEdges, Box<dyn Error>> {
    let knots_u = clamped_uniform_knots(degree, grid.nu);
    let knots_v = clamped_uniform_knots(degree, grid.nv);
    let mut c0 = Vec::with_capacity(grid.nu);
    let mut c1 = Vec::with_capacity(grid.nu);
    for i in 0..grid.nu {
        c0.push(grid.point(i, 0).ok_or("grid c0 point")?);
        c1.push(grid.point(i, grid.nv - 1).ok_or("grid c1 point")?);
    }
    let mut d0 = Vec::with_capacity(grid.nv);
    let mut d1 = Vec::with_capacity(grid.nv);
    for j in 0..grid.nv {
        d0.push(grid.point(0, j).ok_or("grid d0 point")?);
        d1.push(grid.point(grid.nu - 1, j).ok_or("grid d1 point")?);
    }
    Ok(PatchEdges {
        c0: curve(degree, &knots_u, &c0)?,
        c1: curve(degree, &knots_u, &c1)?,
        d0: curve(degree, &knots_v, &d0)?,
        d1: curve(degree, &knots_v, &d1)?,
    })
}

// ---------------------------------------------------------------------------
// Validation order, typed failures and diagnostics
// ---------------------------------------------------------------------------

fn replace_edge(edges: &PatchEdges, which: BoundaryCurve, replacement: BSplineCurve) -> PatchEdges {
    let mut next = edges.clone();
    match which {
        BoundaryCurve::C0 => next.c0 = replacement,
        BoundaryCurve::C1 => next.c1 = replacement,
        BoundaryCurve::D0 => next.d0 = replacement,
        BoundaryCurve::D1 => next.d1 = replacement,
    }
    next
}

fn base_fixture() -> Result<(Field, SampleGrid, PatchEdges), Box<dyn Error>> {
    let field = gyroid_field()?;
    let surface = known_surface(2, 5, 4)?;
    let edges = edges_from_surface(&surface)?;
    let grid = sample_surface_grid(&surface, 7, 6)?;
    Ok((field, grid, edges))
}

#[test]
fn invalid_options_are_rejected_before_grid_or_edges() -> Result<(), Box<dyn Error>> {
    let (field, mut grid, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let bad_grid = make_grid(1, 1, vec![[0.0; 3]]);
    let slot = grid.points.first_mut().ok_or("first grid point")?;
    *slot = [f64::NAN, 0.0, 0.0];

    let cases = [
        (
            FitOpts {
                degree: 0,
                ..opts_with(2, 1e-3)
            },
            FitError::UnsupportedDegree { degree: 0 },
        ),
        (
            FitOpts {
                degree: 6,
                ..opts_with(2, 1e-3)
            },
            FitError::UnsupportedDegree { degree: 6 },
        ),
        (
            FitOpts {
                tolerance: 0.0,
                ..opts_with(2, 1e-3)
            },
            FitError::InvalidTolerance { tolerance: 0.0 },
        ),
        (
            FitOpts {
                tolerance: f64::INFINITY,
                ..opts_with(2, 1e-3)
            },
            FitError::InvalidTolerance {
                tolerance: f64::INFINITY,
            },
        ),
        (
            FitOpts {
                min_control_points: 1,
                ..opts_with(2, 1e-3)
            },
            FitError::InvalidControlPointBounds { min: 1, max: 64 },
        ),
        (
            FitOpts {
                min_control_points: 5,
                max_control_points: 4,
                ..opts_with(2, 1e-3)
            },
            FitError::InvalidControlPointBounds { min: 5, max: 4 },
        ),
    ];
    for (opts, expected) in cases {
        assert_eq!(
            fit_patch(&bad_grid, &edges, &spec, &opts),
            Err(expected.clone()),
            "option validation before grid"
        );
        assert_eq!(
            fit_patch(&grid, &edges, &spec, &opts),
            Err(expected),
            "option validation before non-finite points"
        );
    }
    let nan_opts = FitOpts {
        tolerance: f64::NAN,
        ..opts_with(2, 1e-3)
    };
    match fit_patch(&bad_grid, &edges, &spec, &nan_opts) {
        Err(FitError::InvalidTolerance { tolerance }) => {
            assert!(tolerance.is_nan(), "NaN tolerance preserved");
        }
        other => return Err(format!("expected InvalidTolerance(NaN), got {other:?}").into()),
    }
    Ok(())
}

#[test]
fn invalid_grid_and_non_finite_points_are_typed_before_edges() -> Result<(), Box<dyn Error>> {
    let (field, grid, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let opts = opts_with(2, 1e-3);
    let wrong_c0 = curve(
        1,
        &clamped_uniform_knots(1, edges.c0.ctrl().len()),
        edges.c0.ctrl(),
    )?;
    let wrong_edges = replace_edge(&edges, BoundaryCurve::C0, wrong_c0);

    let bad_grids = [
        make_grid(1, 4, vec![[0.0; 3]; 4]),
        make_grid(4, 1, vec![[0.0; 3]; 4]),
        make_grid(3, 3, vec![[0.0; 3]; 8]),
        make_grid(usize::MAX, 2, Vec::new()),
    ];
    let expected_grids = [
        FitError::InvalidSampleGrid {
            nu: 1,
            nv: 4,
            len: 4,
        },
        FitError::InvalidSampleGrid {
            nu: 4,
            nv: 1,
            len: 4,
        },
        FitError::InvalidSampleGrid {
            nu: 3,
            nv: 3,
            len: 8,
        },
        FitError::InvalidSampleGrid {
            nu: usize::MAX,
            nv: 2,
            len: 0,
        },
    ];
    for (bad, expected) in bad_grids.into_iter().zip(expected_grids) {
        assert_eq!(
            fit_patch(&bad, &wrong_edges, &spec, &opts),
            Err(expected),
            "grid validation precedes edge validation"
        );
    }

    let mut nan_grid = grid.clone();
    let slot = nan_grid.points.get_mut(3).ok_or("nan slot")?;
    *slot = [f64::NAN, 0.0, 0.0];
    assert_eq!(
        fit_patch(&nan_grid, &wrong_edges, &spec, &opts),
        Err(FitError::NonFinitePoint { index: 3 }),
        "non-finite point precedes edge validation"
    );
    let mut inf_grid = grid.clone();
    let slot = inf_grid.points.first_mut().ok_or("inf slot")?;
    *slot = [f64::INFINITY, 0.0, 0.0];
    assert_eq!(
        fit_patch(&inf_grid, &wrong_edges, &spec, &opts),
        Err(FitError::NonFinitePoint { index: 0 })
    );
    Ok(())
}

#[test]
fn edge_degree_control_count_and_knot_mismatches_are_typed() -> Result<(), Box<dyn Error>> {
    let (field, grid, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let opts = opts_with(2, 1e-3);

    for edge in [
        BoundaryCurve::C0,
        BoundaryCurve::C1,
        BoundaryCurve::D0,
        BoundaryCurve::D1,
    ] {
        let source = match edge {
            BoundaryCurve::C0 => &edges.c0,
            BoundaryCurve::C1 => &edges.c1,
            BoundaryCurve::D0 => &edges.d0,
            BoundaryCurve::D1 => &edges.d1,
        };
        let replacement = curve(
            1,
            &clamped_uniform_knots(1, source.ctrl().len()),
            source.ctrl(),
        )?;
        let mutated = replace_edge(&edges, edge, replacement);
        assert_eq!(
            fit_patch(&grid, &mutated, &spec, &opts),
            Err(FitError::EdgeDegreeMismatch {
                edge,
                expected: 2,
                actual: 1,
            })
        );
    }
    let c0_bad = curve(
        1,
        &clamped_uniform_knots(1, edges.c0.ctrl().len()),
        edges.c0.ctrl(),
    )?;
    let c1_bad = curve(
        1,
        &clamped_uniform_knots(1, edges.c1.ctrl().len()),
        edges.c1.ctrl(),
    )?;
    let mut both_bad = replace_edge(&edges, BoundaryCurve::C0, c0_bad);
    both_bad.c1 = c1_bad;
    assert_eq!(
        fit_patch(&grid, &both_bad, &spec, &opts),
        Err(FitError::EdgeDegreeMismatch {
            edge: BoundaryCurve::C0,
            expected: 2,
            actual: 1,
        }),
        "degree validation scans c0, c1, d0, d1 in order"
    );

    let c1_short = curve(2, &clamped_uniform_knots(2, 4), &edges.c1.ctrl()[..4])?;
    let c1_mutated = replace_edge(&edges, BoundaryCurve::C1, c1_short);
    assert_eq!(
        fit_patch(&grid, &c1_mutated, &spec, &opts),
        Err(FitError::EdgeControlCountMismatch {
            edge: BoundaryCurve::C1,
            expected: 5,
            actual: 4,
        })
    );
    let d1_short = curve(2, &clamped_uniform_knots(2, 3), &edges.d1.ctrl()[..3])?;
    let d1_mutated = replace_edge(&edges, BoundaryCurve::D1, d1_short.clone());
    assert_eq!(
        fit_patch(&grid, &d1_mutated, &spec, &opts),
        Err(FitError::EdgeControlCountMismatch {
            edge: BoundaryCurve::D1,
            expected: 4,
            actual: 3,
        })
    );
    let mut both_counts = c1_mutated;
    both_counts.d1 = d1_short;
    assert_eq!(
        fit_patch(&grid, &both_counts, &spec, &opts),
        Err(FitError::EdgeControlCountMismatch {
            edge: BoundaryCurve::C1,
            expected: 5,
            actual: 4,
        }),
        "control-count validation scans the u pair before the v pair"
    );
    Ok(())
}

#[test]
fn edge_knot_mismatches_are_typed() -> Result<(), Box<dyn Error>> {
    let (field, grid, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let opts = opts_with(2, 1e-3);

    let mut c1_knots = edges.c1.knots().to_vec();
    let knot_slot = c1_knots.get_mut(3).ok_or("c1 knot slot")?;
    *knot_slot = 0.4;
    let c1_knot_bad = curve(2, &c1_knots, edges.c1.ctrl())?;
    assert_eq!(
        fit_patch(
            &grid,
            &replace_edge(&edges, BoundaryCurve::C1, c1_knot_bad),
            &spec,
            &opts,
        ),
        Err(FitError::EdgeKnotMismatch {
            edge: BoundaryCurve::C1,
            index: 3,
        })
    );
    let mut d1_knots = edges.d1.knots().to_vec();
    let knot_slot = d1_knots.get_mut(3).ok_or("d1 knot slot")?;
    *knot_slot = 0.55;
    let d1_knot_bad = curve(2, &d1_knots, edges.d1.ctrl())?;
    assert_eq!(
        fit_patch(
            &grid,
            &replace_edge(&edges, BoundaryCurve::D1, d1_knot_bad),
            &spec,
            &opts,
        ),
        Err(FitError::EdgeKnotMismatch {
            edge: BoundaryCurve::D1,
            index: 3,
        })
    );

    let mut negative_zero_knots = edges.c0.knots().to_vec();
    let first = negative_zero_knots.first_mut().ok_or("first knot")?;
    *first = -0.0;
    let c0_neg_zero = curve(2, &negative_zero_knots, edges.c0.ctrl())?;
    let c0_neg_edges = replace_edge(&edges, BoundaryCurve::C0, c0_neg_zero.clone());
    assert_eq!(
        fit_patch(&grid, &c0_neg_edges, &spec, &opts),
        Err(FitError::EdgeKnotMismatch {
            edge: BoundaryCurve::C1,
            index: 0,
        }),
        "knot pair equality is bitwise: -0.0 vs 0.0 differs"
    );
    let c1_neg_zero = curve(2, &negative_zero_knots, edges.c1.ctrl())?;
    let mut both_neg_zero = c0_neg_edges;
    both_neg_zero.c1 = c1_neg_zero;
    assert_eq!(
        fit_patch(&grid, &both_neg_zero, &spec, &opts),
        Err(FitError::EdgeNotClamped {
            edge: BoundaryCurve::C0,
        }),
        "clamping requires exact +0.0 knot bits"
    );
    Ok(())
}

#[test]
fn non_clamped_edge_pairs_are_typed() -> Result<(), Box<dyn Error>> {
    let (field, grid, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let opts = opts_with(2, 1e-3);

    let u_unclamped = vec![0.0, 0.0, 0.0, 0.3, 0.7, 0.9, 1.0, 1.0];
    let c0 = curve(2, &u_unclamped, edges.c0.ctrl())?;
    let c1 = curve(2, &u_unclamped, edges.c1.ctrl())?;
    let mut u_edges = replace_edge(&edges, BoundaryCurve::C0, c0);
    u_edges.c1 = c1;
    assert_eq!(
        fit_patch(&grid, &u_edges, &spec, &opts),
        Err(FitError::EdgeNotClamped {
            edge: BoundaryCurve::C0,
        })
    );

    let v_unclamped = vec![0.0, 0.0, 0.1, 0.4, 0.7, 1.0, 1.0];
    let d0 = curve(2, &v_unclamped, edges.d0.ctrl())?;
    let d1 = curve(2, &v_unclamped, edges.d1.ctrl())?;
    let mut v_edges = replace_edge(&edges, BoundaryCurve::D0, d0);
    v_edges.d1 = d1;
    assert_eq!(
        fit_patch(&grid, &v_edges, &spec, &opts),
        Err(FitError::EdgeNotClamped {
            edge: BoundaryCurve::D0,
        })
    );
    Ok(())
}

#[test]
fn corner_mismatches_report_all_four_corners_and_bitwise_zero() -> Result<(), Box<dyn Error>> {
    let (field, grid, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let opts = opts_with(2, 1e-3);
    let last_i = grid.nu - 1;
    let last_j = grid.nv - 1;
    let corners = [
        (0_usize, 0_usize, edges.c0.ctrl()[0]),
        (last_i, 0, *edges.c0.ctrl().last().ok_or("c0 last")?),
        (0, last_j, edges.c1.ctrl()[0]),
        (last_i, last_j, *edges.c1.ctrl().last().ok_or("c1 last")?),
    ];
    for (corner, (i, j, actual)) in corners.into_iter().enumerate() {
        let mut altered = grid.clone();
        let index = altered.index(i, j).ok_or("corner index")?;
        let slot = altered.points.get_mut(index).ok_or("corner slot")?;
        slot[0] += 0.125;
        let expected = *slot;
        assert_eq!(
            fit_patch(&altered, &edges, &spec, &opts),
            Err(FitError::CornerMismatch {
                corner,
                expected,
                actual,
            })
        );
    }

    let grid_p00 = grid.point(0, 0).ok_or("grid p00 point")?;
    let mut d0_ctrl = edges.d0.ctrl().to_vec();
    let first = d0_ctrl.first_mut().ok_or("d0 first")?;
    first[0] += 0.25;
    let altered_actual = *first;
    let d0_changed = curve(2, edges.d0.knots(), &d0_ctrl)?;
    let edges_d0 = replace_edge(&edges, BoundaryCurve::D0, d0_changed);
    assert_eq!(
        fit_patch(&grid, &edges_d0, &spec, &opts),
        Err(FitError::CornerMismatch {
            corner: 0,
            expected: grid_p00,
            actual: altered_actual,
        }),
        "corner validates both incident endpoints"
    );

    let (base_edges, _) = bilinear_fixture([0.0, 0.0, 0.0])?;
    let knots = clamped_uniform_knots(1, 2);
    let neg_p00 = [-0.0, 0.0, 0.0];
    let p10 = [1.0, 0.0, 0.0];
    let p01 = [0.0, 1.0, 0.0];
    let c0 = curve(1, &knots, &[neg_p00, p10])?;
    let d0 = curve(1, &knots, &[neg_p00, p01])?;
    let bit_edges = PatchEdges {
        c0,
        c1: base_edges.c1.clone(),
        d0,
        d1: base_edges.d1.clone(),
    };
    let grid2 = make_grid(2, 2, vec![[0.0, 0.0, 0.0], p01, p10, [1.0, 1.0, 0.0]]);
    let bit_opts = opts_with(1, 1.0);
    match fit_patch(&grid2, &bit_edges, &spec, &bit_opts) {
        Err(FitError::CornerMismatch {
            corner,
            expected,
            actual,
        }) => {
            assert_eq!(corner, 0);
            assert_eq!(expected[0].to_bits(), 0.0_f64.to_bits());
            assert_eq!(actual[0].to_bits(), (-0.0_f64).to_bits());
        }
        other => return Err(format!("expected bitwise CornerMismatch, got {other:?}").into()),
    }
    Ok(())
}

#[test]
fn singular_fixed_basis_grid_triggers_a10_guard() -> Result<(), Box<dyn Error>> {
    let (field, _, edges) = base_fixture()?;
    let spec = patch_spec(&field);
    let p00 = edges.c0.ctrl()[0];
    let p10 = *edges.c0.ctrl().last().ok_or("c0 last")?;
    let p01 = edges.c1.ctrl()[0];
    let p11 = *edges.c1.ctrl().last().ok_or("c1 last")?;
    let grid = make_grid(2, 2, vec![p00, p01, p10, p11]);
    let opts = opts_with(2, 10.0);
    assert_eq!(
        fit_patch(&grid, &edges, &spec, &opts),
        Err(FitError::NotPositiveDefinite { index: 0 })
    );
    Ok(())
}

#[test]
fn new_fit_error_variants_format_and_have_no_source() {
    let report = FitReport {
        max_error: 1.0,
        mean_error: 0.5,
        control_points: 4,
        iterations: 1,
        worst_parameter: 0.25,
        worst_parameter_v: 0.5,
    };
    let cases = [
        (
            FitError::InvalidSampleGrid {
                nu: 1,
                nv: 2,
                len: 3,
            },
            "1x2",
        ),
        (
            FitError::EdgeDegreeMismatch {
                edge: BoundaryCurve::C1,
                expected: 3,
                actual: 2,
            },
            "C1",
        ),
        (
            FitError::EdgeControlCountMismatch {
                edge: BoundaryCurve::D1,
                expected: 5,
                actual: 4,
            },
            "D1",
        ),
        (
            FitError::EdgeKnotMismatch {
                edge: BoundaryCurve::D0,
                index: 5,
            },
            "knot 5",
        ),
        (
            FitError::EdgeNotClamped {
                edge: BoundaryCurve::C0,
            },
            "C0",
        ),
        (
            FitError::CornerMismatch {
                corner: 2,
                expected: [0.0; 3],
                actual: [1.0; 3],
            },
            "corner 2",
        ),
        (FitError::NonFiniteError { sample: 7 }, "sample 7"),
        (FitError::ToleranceNotMet { report }, "tolerance"),
    ];
    for (error, needle) in cases {
        let text = error.to_string();
        assert!(text.contains(needle), "display {text:?} missing {needle:?}");
        assert!(
            error.source().is_none(),
            "new variant {text:?} has a source"
        );
    }
}
