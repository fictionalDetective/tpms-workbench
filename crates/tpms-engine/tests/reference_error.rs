// SPDX-License-Identifier: Apache-2.0

//! P1-16 slow reference error checker and seeded property tests for N5 and the
//! guide 18.5 fit invariants. The brute-force checker is test-only and never
//! used by production code.

use std::error::Error;
use std::f64::consts::PI;

use tpms_field::{Arena, Axis, Field};
use tpms_fit::{
    BSplineCurve, BSplineSurface, ControlGrid, FitOpts, Parameterization, PatchEdges,
    PatchErrorEstimate, estimate_patch_error, eval_surface, fit_patch, fit_patch_refined,
    refine_patch_edges,
};
use tpms_trace::{SampleGrid, SurfaceSpec};

const REFERENCE_COARSE_INTERVALS: usize = 32;
const REFERENCE_ZOOM_INTERVALS: usize = 10;
const REFERENCE_ZOOM_LEVELS: usize = 7;
const AGREEMENT_MARGIN: f64 = 5e-3;
const ESTIMATOR_SEED: u64 = 0x5eed_1601;
const INVARIANT_SEED: u64 = 0x5eed_1602;
const FIT_SEED: u64 = 0x5eed_1603;

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

/// Seeded `SplitMix64` generator (no external dependency).
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        let high = u32::try_from(bits >> 21).unwrap_or(0);
        let low = u32::try_from(bits & 0x001f_ffff).unwrap_or(0);
        (f64::from(high) * 2_097_152.0 + f64::from(low)) / 9_007_199_254_740_992.0
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    fn index(&mut self, count: usize) -> usize {
        if count == 0 {
            return 0;
        }
        usize::try_from(self.next_u64() % u64::try_from(count).unwrap_or(1)).unwrap_or(0)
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

fn assert_knots_bit_equal(actual: &[f64], expected: &[f64], label: &str) {
    assert_eq!(actual.len(), expected.len(), "{label}: knot count");
    for (index, (a, b)) in actual.iter().zip(expected.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "{label}: knot {index}");
    }
}

fn plane_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = arena.var(Axis::Z);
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

/// `f(x, y, z) = z - 0.5 - amplitude * sin(pi*x) * sin(y_frequency*y)`.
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

fn greville(knots: &[f64], degree: usize, index: usize) -> f64 {
    let mut sum = 0.0_f64;
    for offset in 1..=degree {
        sum += knots.get(index + offset).copied().unwrap_or(0.0);
    }
    sum / small_f64(degree)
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
        let t = greville(&knots_u, degree, i);
        c0_ctrl.push([t, y0, 0.5]);
        c1_ctrl.push([t, y0 + 1.0, 0.5]);
    }
    let mut d0_ctrl = Vec::with_capacity(n_v);
    let mut d1_ctrl = Vec::with_capacity(n_v);
    for j in 0..n_v {
        let s = greville(&knots_v, degree, j);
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

fn bump_grid(nu: usize, nv: usize, amplitude: f64, y_frequency: f64, y0: f64) -> SampleGrid {
    let us = uniform_params(nu);
    let vs = uniform_params(nv);
    let mut points = Vec::with_capacity(nu * nv);
    for &u in &us {
        for &v in &vs {
            let y = y0 + v;
            let z = 0.5 + amplitude * (PI * u).sin() * (y_frequency * y).sin();
            points.push([u, y, z]);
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

/// Analytic parametric level sets used by the test-only brute-force checker.
#[derive(Clone, Copy)]
enum ReferenceLevelSet {
    Plane {
        level: f64,
        x: [f64; 2],
        y: [f64; 2],
    },
    Sphere {
        y: [f64; 2],
        z: [f64; 2],
    },
    Bump {
        amplitude: f64,
        y_frequency: f64,
        x: [f64; 2],
        y: [f64; 2],
    },
}

impl ReferenceLevelSet {
    fn point(self, s: f64, t: f64) -> [f64; 3] {
        match self {
            Self::Plane { level, x, y } => {
                let [x0, x1] = x;
                let [y0, y1] = y;
                [x0 + (x1 - x0) * s, y0 + (y1 - y0) * t, level]
            }
            Self::Sphere { y, z } => {
                let [y0, y1] = y;
                let [z0, z1] = z;
                let py = y0 + (y1 - y0) * s;
                let pz = z0 + (z1 - z0) * t;
                let px = (1.0 - py * py - pz * pz).sqrt();
                [px, py, pz]
            }
            Self::Bump {
                amplitude,
                y_frequency,
                x,
                y,
            } => {
                let [x0, x1] = x;
                let [y0, y1] = y;
                let px = x0 + (x1 - x0) * s;
                let py = y0 + (y1 - y0) * t;
                let pz = 0.5 + amplitude * (PI * px).sin() * (y_frequency * py).sin();
                [px, py, pz]
            }
        }
    }

    /// Brute-force nearest distance over the parametric domain: a fixed coarse
    /// grid scan followed by fixed finer scans in a shrinking parameter box.
    fn nearest_distance(self, point: [f64; 3]) -> f64 {
        let mut s_lo = 0.0_f64;
        let mut s_hi = 1.0_f64;
        let mut t_lo = 0.0_f64;
        let mut t_hi = 1.0_f64;
        let mut best_d2 = f64::INFINITY;
        for level in 0..=REFERENCE_ZOOM_LEVELS {
            let intervals = if level == 0 {
                REFERENCE_COARSE_INTERVALS
            } else {
                REFERENCE_ZOOM_INTERVALS
            };
            let step_s = (s_hi - s_lo) / small_f64(intervals);
            let step_t = (t_hi - t_lo) / small_f64(intervals);
            let mut level_s = s_lo;
            let mut level_t = t_lo;
            let mut level_d2 = f64::INFINITY;
            for i in 0..=intervals {
                let s = s_lo + step_s * small_f64(i);
                for j in 0..=intervals {
                    let t = t_lo + step_t * small_f64(j);
                    let q = self.point(s, t);
                    let dx = point[0] - q[0];
                    let dy = point[1] - q[1];
                    let dz = point[2] - q[2];
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 < level_d2 {
                        level_d2 = d2;
                        level_s = s;
                        level_t = t;
                    }
                }
            }
            best_d2 = level_d2;
            s_lo = (level_s - step_s).max(0.0);
            s_hi = (level_s + step_s).min(1.0);
            t_lo = (level_t - step_t).max(0.0);
            t_hi = (level_t + step_t).min(1.0);
        }
        best_d2.sqrt()
    }
}

/// Brute-force nearest-point distance report at the estimator's dense grid.
struct ReferenceReport {
    max_error: f64,
    mean_error: f64,
    samples: usize,
    worst_parameter: f64,
    worst_parameter_v: f64,
}

impl core::fmt::Debug for ReferenceReport {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("ReferenceReport")
            .field("max_error", &self.max_error)
            .field("mean_error", &self.mean_error)
            .field("samples", &self.samples)
            .field("worst_parameter", &self.worst_parameter)
            .field("worst_parameter_v", &self.worst_parameter_v)
            .finish()
    }
}

fn brute_force_report(
    surface: &BSplineSurface,
    reference: ReferenceLevelSet,
    resolution: (usize, usize),
) -> Result<ReferenceReport, Box<dyn Error>> {
    let (nu, nv) = resolution;
    if nu < 2 || nv < 2 {
        return Err("reference resolution must be at least 2 x 2".into());
    }
    let mut max_error = 0.0_f64;
    let mut sum = 0.0_f64;
    let mut worst_parameter = 0.0_f64;
    let mut worst_parameter_v = 0.0_f64;
    let mut samples = 0_usize;
    for i in 0..nu {
        let u = small_f64(i) / small_f64(nu - 1);
        for j in 0..nv {
            let v = small_f64(j) / small_f64(nv - 1);
            let point = eval_surface(surface, u, v)?;
            let distance = reference.nearest_distance(point);
            if distance > max_error {
                max_error = distance;
                worst_parameter = u;
                worst_parameter_v = v;
            }
            sum += distance;
            samples += 1;
        }
    }
    Ok(ReferenceReport {
        max_error,
        mean_error: sum / small_f64(samples),
        samples,
        worst_parameter,
        worst_parameter_v,
    })
}

fn assert_agreement(label: &str, estimate: &PatchErrorEstimate, reference: &ReferenceReport) {
    assert_eq!(estimate.samples, reference.samples, "{label}: sample count");
    let max_gap = (estimate.max_error - reference.max_error).abs();
    let mean_gap = (estimate.mean_error - reference.mean_error).abs();
    let underestimate = reference.max_error - estimate.max_error;
    println!(
        "{label}: estimator max={:.9e} mean={:.9e} worst=({:.4},{:.4}); brute max={:.9e} mean={:.9e} worst=({:.4},{:.4}); gaps max={:.9e} mean={:.9e}",
        estimate.max_error,
        estimate.mean_error,
        estimate.worst_parameter,
        estimate.worst_parameter_v,
        reference.max_error,
        reference.mean_error,
        reference.worst_parameter,
        reference.worst_parameter_v,
        max_gap,
        mean_gap
    );
    assert!(
        max_gap <= AGREEMENT_MARGIN,
        "{label}: max gap {max_gap:e} exceeds {AGREEMENT_MARGIN:e}"
    );
    assert!(
        mean_gap <= AGREEMENT_MARGIN,
        "{label}: mean gap {mean_gap:e} exceeds {AGREEMENT_MARGIN:e}"
    );
    assert!(
        underestimate <= AGREEMENT_MARGIN,
        "{label}: estimator below brute max by {underestimate:e} > {AGREEMENT_MARGIN:e}"
    );
}

#[test]
fn brute_force_reference_matches_analytic_distances_and_surface_points() {
    let plane = ReferenceLevelSet::Plane {
        level: 0.5,
        x: [-0.5, 1.5],
        y: [-0.5, 1.5],
    };
    let above = plane.nearest_distance([0.25, 0.75, 0.8]);
    assert!((above - 0.3).abs() <= 1e-5, "plane above distance {above}");
    let below = plane.nearest_distance([0.6, -0.2, 0.1]);
    assert!((below - 0.4).abs() <= 1e-5, "plane below distance {below}");

    let sphere = ReferenceLevelSet::Sphere {
        y: [-0.25, 0.25],
        z: [-0.25, 0.25],
    };
    let outer = [1.05_f64, 0.01, -0.02];
    let outer_norm = outer[0].hypot(outer[1]).hypot(outer[2]);
    let outer_distance = sphere.nearest_distance(outer);
    assert!(
        (outer_distance - (outer_norm - 1.0).abs()).abs() <= 1e-6,
        "sphere outer distance {outer_distance}"
    );
    let inner = [0.92_f64, -0.03, 0.04];
    let inner_norm = inner[0].hypot(inner[1]).hypot(inner[2]);
    let inner_distance = sphere.nearest_distance(inner);
    assert!(
        (inner_distance - (1.0 - inner_norm).abs()).abs() <= 1e-6,
        "sphere inner distance {inner_distance}"
    );

    let bump = ReferenceLevelSet::Bump {
        amplitude: 0.06,
        y_frequency: PI,
        x: [-0.25, 1.25],
        y: [-0.25, 1.25],
    };
    let on_surface = bump.point(0.35, 0.6);
    let on_distance = bump.nearest_distance(on_surface);
    assert!(
        on_distance <= 1e-5,
        "bump on-surface distance {on_distance} should be near zero"
    );
}

fn check_plane_case(label: &str, rng: &mut SplitMix64) -> Result<(), Box<dyn Error>> {
    let level = rng.range(0.2, 0.8);
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level,
        tol: 1e-10,
    };
    let controls = [
        [0.0, 0.0, level + rng.range(-0.07, 0.07)],
        [0.0, 1.0, level + rng.range(-0.07, 0.07)],
        [1.0, 0.0, level + rng.range(-0.07, 0.07)],
        [1.0, 1.0, level + rng.range(-0.07, 0.07)],
    ];
    let surface = bilinear_surface(controls)?;
    let resolution = (9, 9);
    let estimate = estimate_patch_error(&surface, &spec, resolution)?;
    let reference = ReferenceLevelSet::Plane {
        level,
        x: [-0.25, 1.25],
        y: [-0.25, 1.25],
    };
    let report = brute_force_report(&surface, reference, resolution)?;
    assert_agreement(label, &estimate, &report);
    let repeated = estimate_patch_error(&surface, &spec, resolution)?;
    assert_eq!(estimate.max_error.to_bits(), repeated.max_error.to_bits());
    assert_eq!(estimate.mean_error.to_bits(), repeated.mean_error.to_bits());
    Ok(())
}

fn sphere_point(radius: f64, y: f64, z: f64) -> Result<[f64; 3], Box<dyn Error>> {
    let x2 = radius * radius - y * y - z * z;
    if x2 <= 0.0 {
        return Err(format!("sphere patch x^2={x2} is not positive").into());
    }
    Ok([x2.sqrt(), y, z])
}

fn check_sphere_case(label: &str, rng: &mut SplitMix64) -> Result<(), Box<dyn Error>> {
    let field = sphere_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let radius = rng.range(1.03, 1.08);
    let center_y = rng.range(-0.03, 0.03);
    let center_z = rng.range(-0.03, 0.03);
    let half_y = rng.range(0.04, 0.07);
    let half_z = rng.range(0.04, 0.07);
    let (y0, y1) = (center_y - half_y, center_y + half_y);
    let (z0, z1) = (center_z - half_z, center_z + half_z);
    let controls = [
        sphere_point(radius, y0, z0)?,
        sphere_point(radius, y0, z1)?,
        sphere_point(radius, y1, z0)?,
        sphere_point(radius, y1, z1)?,
    ];
    let surface = bilinear_surface(controls)?;
    let resolution = (7, 5);
    let estimate = estimate_patch_error(&surface, &spec, resolution)?;
    let reference = ReferenceLevelSet::Sphere {
        y: [y0 - 0.05, y1 + 0.05],
        z: [z0 - 0.05, z1 + 0.05],
    };
    let report = brute_force_report(&surface, reference, resolution)?;
    assert_agreement(label, &estimate, &report);
    Ok(())
}

fn check_bump_case(label: &str, rng: &mut SplitMix64) -> Result<(), Box<dyn Error>> {
    let amplitude = rng.range(0.03, 0.08);
    let y_frequency = PI;
    let field = product_bump_field(amplitude, y_frequency)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let nu = 5_usize;
    let nv = 5_usize;
    let grid = bump_grid(nu, nv, amplitude, y_frequency, 0.0);
    let edges = planar_edges_with(3, 4, 4, 0.0)?;
    let opts = opts_with(1.0, 4, 12);
    let (surface, _) = fit_patch(&grid, &edges, &spec, &opts)?;
    let resolution = (4 * (nu - 1) + 1, 4 * (nv - 1) + 1);
    let estimate = estimate_patch_error(&surface, &spec, resolution)?;
    let reference = ReferenceLevelSet::Bump {
        amplitude,
        y_frequency,
        x: [-0.25, 1.25],
        y: [-0.25, 1.25],
    };
    let report = brute_force_report(&surface, reference, resolution)?;
    assert_agreement(label, &estimate, &report);
    Ok(())
}

#[test]
fn seeded_estimator_agrees_with_brute_force_within_stated_margin() -> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(ESTIMATOR_SEED);
    for case in 0..2 {
        let label = format!("plane[{case}] seed={ESTIMATOR_SEED:#x}");
        check_plane_case(&label, &mut rng)?;
    }
    for case in 0..2 {
        let label = format!("sphere[{case}] seed={ESTIMATOR_SEED:#x}");
        check_sphere_case(&label, &mut rng)?;
    }
    for case in 0..2 {
        let label = format!("bump[{case}] seed={ESTIMATOR_SEED:#x}");
        check_bump_case(&label, &mut rng)?;
    }
    Ok(())
}

fn assert_edges_copied(surface: &BSplineSurface, edges: &PatchEdges) -> Result<(), Box<dyn Error>> {
    let n_u = edges.c0.ctrl().len();
    let n_v = edges.d0.ctrl().len();
    assert_eq!(surface.ctrl().rows(), n_u);
    assert_eq!(surface.ctrl().cols(), n_v);
    assert_knots_bit_equal(surface.knots_u(), edges.c0.knots(), "u knots");
    assert_knots_bit_equal(surface.knots_v(), edges.d0.knots(), "v knots");
    for (i, expected) in edges.c0.ctrl().iter().enumerate() {
        let actual = surface.ctrl().get(i, 0).ok_or("c0 control")?;
        assert_point_bits(actual, *expected, "c0");
    }
    for (i, expected) in edges.c1.ctrl().iter().enumerate() {
        let actual = surface.ctrl().get(i, n_v - 1).ok_or("c1 control")?;
        assert_point_bits(actual, *expected, "c1");
    }
    for (j, expected) in edges.d0.ctrl().iter().enumerate() {
        let actual = surface.ctrl().get(0, j).ok_or("d0 control")?;
        assert_point_bits(actual, *expected, "d0");
    }
    for (j, expected) in edges.d1.ctrl().iter().enumerate() {
        let actual = surface.ctrl().get(n_u - 1, j).ok_or("d1 control")?;
        assert_point_bits(actual, *expected, "d1");
    }
    Ok(())
}

fn assert_grid_corners_interpolated(
    surface: &BSplineSurface,
    grid: &SampleGrid,
) -> Result<(), Box<dyn Error>> {
    let last_i = grid.nu.checked_sub(1).ok_or("grid nu")?;
    let last_j = grid.nv.checked_sub(1).ok_or("grid nv")?;
    let corners = [
        (0.0, 0.0, 0_usize, 0_usize),
        (1.0, 0.0, last_i, 0),
        (0.0, 1.0, 0, last_j),
        (1.0, 1.0, last_i, last_j),
    ];
    for (u, v, i, j) in corners {
        let index = i
            .checked_mul(grid.nv)
            .and_then(|base| base.checked_add(j))
            .ok_or("corner index")?;
        let expected = *grid.points.get(index).ok_or("corner point")?;
        let actual = eval_surface(surface, u, v)?;
        assert_point_bits(actual, expected, "corner");
    }
    Ok(())
}

fn refine_edges_steps(edges: &PatchEdges, iterations: usize) -> Result<PatchEdges, Box<dyn Error>> {
    let mut current = edges.clone();
    for _ in 1..iterations {
        current = refine_patch_edges(&current)?;
    }
    Ok(current)
}

fn check_adjacent_case(case: usize, rng: &mut SplitMix64) -> Result<(), Box<dyn Error>> {
    let amplitude = rng.range(0.03, 0.08);
    let side = 13_usize;
    let field = product_bump_field(amplitude, 2.0 * PI)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let grid_a = bump_grid(side, side, amplitude, 2.0 * PI, 0.0);
    let grid_b = bump_grid(side, side, amplitude, 2.0 * PI, 1.0);
    let edges_a = planar_edges_with(3, 4, 4, 0.0)?;
    let edges_b = planar_edges_with(3, 4, 4, 1.0)?;
    let opts = opts_with(3e-3, 4, 12);
    let (surface_a, report_a) = fit_patch_refined(&grid_a, &edges_a, &spec, &opts)?;
    let (surface_b, report_b) = fit_patch_refined(&grid_b, &edges_b, &spec, &opts)?;
    let label = format!("adjacent[{case}] seed={INVARIANT_SEED:#x} amplitude={amplitude}");
    assert_eq!(
        report_a.iterations, report_b.iterations,
        "{label}: translated bumps refine equally"
    );
    let expected_a = refine_edges_steps(&edges_a, report_a.iterations)?;
    let expected_b = refine_edges_steps(&edges_b, report_b.iterations)?;
    assert_edges_copied(&surface_a, &expected_a)?;
    assert_edges_copied(&surface_b, &expected_b)?;
    assert_grid_corners_interpolated(&surface_a, &grid_a)?;
    assert_grid_corners_interpolated(&surface_b, &grid_b)?;
    assert_knots_bit_equal(surface_a.knots_u(), surface_b.knots_u(), &label);
    let rows = surface_a.ctrl().rows();
    assert_eq!(rows, surface_b.ctrl().rows(), "{label}: rows");
    for i in 0..rows {
        let cols_a = surface_a.ctrl().cols();
        let shared_a = surface_a
            .ctrl()
            .get(i, cols_a - 1)
            .ok_or("shared a control")?;
        let shared_b = surface_b.ctrl().get(i, 0).ok_or("shared b control")?;
        assert_point_bits(shared_a, shared_b, &format!("{label}: shared row {i}"));
    }
    Ok(())
}

#[test]
fn seeded_adjacent_refined_patches_keep_shared_edges_and_exact_corners()
-> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(INVARIANT_SEED);
    for case in 0..3 {
        check_adjacent_case(case, &mut rng)?;
    }
    Ok(())
}

fn check_fit_invariant_case(case: usize, rng: &mut SplitMix64) -> Result<(), Box<dyn Error>> {
    let degree = 1 + rng.index(5);
    let min_ctrl = degree + 1;
    let n_u = min_ctrl + rng.index(3);
    let n_v = min_ctrl + rng.index(3);
    let nu = n_u + 2;
    let nv = n_v + 2;
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.5,
        tol: 1e-10,
    };
    let grid = plane_grid(nu, nv, 0.0);
    let edges = planar_edges_with(degree, n_u, n_v, 0.0)?;
    let mut opts = opts_with(1.0, degree + 1, n_u.max(n_v) + 2);
    opts.degree = degree;
    let (surface, report) = fit_patch(&grid, &edges, &spec, &opts)?;
    let label = format!("fit[{case}] seed={FIT_SEED:#x} degree={degree} nu={nu} nv={nv}");
    assert_eq!(
        report.control_points,
        n_u * n_v,
        "{label}: control point report"
    );
    assert!(
        report.max_error <= 1e-10,
        "{label}: exact planar fit max error {:e}",
        report.max_error
    );
    assert_edges_copied(&surface, &edges)?;
    assert_grid_corners_interpolated(&surface, &grid)?;
    Ok(())
}

#[test]
fn seeded_planar_fits_copy_boundaries_and_interpolate_corners_across_degrees()
-> Result<(), Box<dyn Error>> {
    let mut rng = SplitMix64::new(FIT_SEED);
    for case in 0..12 {
        check_fit_invariant_case(case, &mut rng)?;
    }
    Ok(())
}
