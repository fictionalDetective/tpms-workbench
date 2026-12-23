// SPDX-License-Identifier: Apache-2.0

//! P1-13: Coons-Newton patch sampling and fold-detection tests.
//!
//! Exact plane and sphere patches are the reference oracles for boundary
//! exactness, interior projection and signed area. The gyroid test cell pins
//! the acceptance result: 48 quads at 17x17 with no folds, orientation -1,
//! minimum quality near the P1-00 prototype value, total area near 3.091830 and
//! interior projection residuals below tolerance. A twisted planar patch is
//! the negative control proving fold detection is not vacuous. Validation
//! before field work, typed failures, error formatting, defaults, accessors
//! and determinism cover the remaining contract.

use std::error::Error;
use std::f64::consts::TAU;
use std::sync::Arc;

use tpms_field::{Arena, Axis, EvalError, ExprError, ExprId, Field, ParamId, Preset};
use tpms_trace::{
    BoundaryCurve, Cell, DEFAULT_PATCH_RESOLUTION, LayoutOpts, PatchError, Polyline, ProjectError,
    QuadFace, SampleGrid, SplitOpts, SurfaceSpec, build_layout, sample_patch, split_layout,
};

fn field_from_root(build: impl FnOnce(&mut Arena) -> ExprId) -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let root = build(&mut arena);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn field_for_preset(preset: Preset) -> Result<Field, ExprError> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Field::new(arena, root, Vec::new())
}

/// Field `f = z`, whose level set `0` is the plane `z = 0`.
fn plane_field() -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| arena.var(Axis::Z))
}

/// Field `f = x^2 + y^2 + z^2 - 1`, the unit sphere.
fn sphere_field() -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| {
        let x = arena.var(Axis::X);
        let y = arena.var(Axis::Y);
        let z = arena.var(Axis::Z);
        let xx = arena.mul(x, x);
        let yy = arena.mul(y, y);
        let zz = arena.mul(z, z);
        let sum_xy = arena.add(xx, yy);
        let radius = arena.add(sum_xy, zz);
        let one = arena.constant(1.0);
        let negative = arena.neg(one);
        arena.add(radius, negative)
    })
}

/// Field `f = z^2`, with a zero gradient on the plane `z = 0`.
fn z_squared_field() -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| {
        let z = arena.var(Axis::Z);
        arena.mul(z, z)
    })
}

/// Field `f = z^3`, whose gradient overflows at large finite `z`.
fn z_cubed_field() -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| {
        let z = arena.var(Axis::Z);
        let zz = arena.mul(z, z);
        arena.mul(z, zz)
    })
}

/// Field `f = x - 1e308`, whose level set `0` is the plane `x = 1e308`.
fn huge_plane_field() -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| {
        let x = arena.var(Axis::X);
        let offset = arena.constant(-1e308);
        arena.add(x, offset)
    })
}

/// Field `f = param_0 * x` with the parameter value omitted; reading the
/// gradient or field reports [`EvalError::UnknownParam`].
fn missing_parameter_gradient_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.mul(parameter, x);
    Ok(Field::new(arena, root, Vec::new())?)
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

fn polyline_from_points(points: &[[f64; 3]]) -> Result<Polyline, Box<dyn Error>> {
    if points.len() < 2 {
        return Err("polyline needs at least two points".into());
    }
    let mut arc_lengths = Vec::with_capacity(points.len());
    let mut total = 0.0_f64;
    arc_lengths.push(0.0);
    for pair in points.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        total += distance3(*from, *to);
        arc_lengths.push(total);
    }
    Ok(Polyline {
        points: points.to_vec(),
        arc_lengths,
        closed: false,
    })
}

fn polyline_with_lengths(points: &[[f64; 3]], arc_lengths: &[f64]) -> Polyline {
    Polyline {
        points: points.to_vec(),
        arc_lengths: arc_lengths.to_vec(),
        closed: false,
    }
}

fn quad_from_curves(
    face: usize,
    side: usize,
    corners: [[f64; 3]; 4],
    c0: &[[f64; 3]],
    c1: &[[f64; 3]],
    d0: &[[f64; 3]],
    d1: &[[f64; 3]],
) -> Result<QuadFace, Box<dyn Error>> {
    Ok(QuadFace {
        face,
        side,
        corners,
        c0: Arc::new(polyline_from_points(c0)?),
        c1: Arc::new(polyline_from_points(c1)?),
        d0: Arc::new(polyline_from_points(d0)?),
        d1: Arc::new(polyline_from_points(d1)?),
    })
}

/// Unit square on `z = 0` with corners `P00=(0,0,0)`, `P10=(1,0,0)`,
/// `P01=(0,1,0)` and `P11=(1,1,0)`.
fn unit_plane_quad() -> Result<QuadFace, Box<dyn Error>> {
    let corners = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    quad_from_curves(
        0,
        0,
        corners,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        &[[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        &[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
    )
}

fn sphere_point(theta: f64, phi: f64) -> [f64; 3] {
    let sin_theta = theta.sin();
    [sin_theta * phi.cos(), sin_theta * phi.sin(), theta.cos()]
}

/// Independent arc-length resampling used as the boundary oracle.
fn independent_resample(
    polyline: &Polyline,
    count: usize,
) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    let denominator = count.checked_sub(1).ok_or("resample needs count >= 2")?;
    let denominator_u32 = u32::try_from(denominator)?;
    let points = &polyline.points;
    let lengths = &polyline.arc_lengths;
    let total = *lengths.last().ok_or("missing total arc length")?;
    let first = *points.first().ok_or("missing first point")?;
    let last = *points.last().ok_or("missing last point")?;
    let mut output = Vec::with_capacity(count);
    for index in 0..count {
        let numerator_u32 = u32::try_from(index)?;
        let fraction = f64::from(numerator_u32) / f64::from(denominator_u32);
        let value = if fraction <= 0.0 {
            first
        } else if fraction >= 1.0 {
            last
        } else {
            let target = fraction * total;
            let upper_index = lengths.partition_point(|&length| length < target);
            if upper_index == 0 {
                first
            } else {
                let upper_length = *lengths.get(upper_index).ok_or("missing upper length")?;
                let lower_index = upper_index.checked_sub(1).ok_or("missing lower index")?;
                let lower_length = *lengths.get(lower_index).ok_or("missing lower length")?;
                let lower_point = *points.get(lower_index).ok_or("missing lower point")?;
                let upper_point = *points.get(upper_index).ok_or("missing upper point")?;
                let span = upper_length - lower_length;
                if !span.is_finite() || span <= 0.0 {
                    lower_point
                } else {
                    let weight = ((target - lower_length) / span).clamp(0.0, 1.0);
                    [
                        (1.0 - weight) * lower_point[0] + weight * upper_point[0],
                        (1.0 - weight) * lower_point[1] + weight * upper_point[1],
                        (1.0 - weight) * lower_point[2] + weight * upper_point[2],
                    ]
                }
            }
        };
        output.push(value);
    }
    Ok(output)
}

fn grid_point(grid: &SampleGrid, i: usize, j: usize) -> Result<[f64; 3], Box<dyn Error>> {
    grid.point(i, j).ok_or_else(|| {
        format!(
            "missing grid point ({i}, {j}) in {}x{} grid",
            grid.nu, grid.nv
        )
        .into()
    })
}

fn assert_same_bits(actual: [f64; 3], expected: [f64; 3], context: &str) {
    for axis in 0..3 {
        let Some(&a) = actual.get(axis) else {
            panic!("{context}: missing actual coordinate {axis}");
        };
        let Some(&e) = expected.get(axis) else {
            panic!("{context}: missing expected coordinate {axis}");
        };
        assert_eq!(
            a.to_bits(),
            e.to_bits(),
            "{context}: coordinate {axis} bits differ ({a:?} vs {e:?})"
        );
    }
}

/// Checks every boundary sample and corner against an independent arc-length
/// resampling of the quad's curves, including the sign of zero.
fn assert_boundaries_exact(grid: &SampleGrid, quad: &QuadFace) -> Result<(), Box<dyn Error>> {
    assert_eq!(grid.point(0, 0), Some(quad.corners[0]));
    let nu = grid.nu;
    let nv = grid.nv;
    let c0 = independent_resample(&quad.c0, nu)?;
    let c1 = independent_resample(&quad.c1, nu)?;
    let d0 = independent_resample(&quad.d0, nv)?;
    let d1 = independent_resample(&quad.d1, nv)?;
    let last_u = nu.checked_sub(1).ok_or("missing last u index")?;
    let last_v = nv.checked_sub(1).ok_or("missing last v index")?;
    assert_same_bits(
        grid_point(grid, 0, 0)?,
        quad.corners[0],
        "corner 0 at (0, 0)",
    );
    assert_same_bits(
        grid_point(grid, last_u, 0)?,
        quad.corners[1],
        "corner 1 at (nu-1, 0)",
    );
    assert_same_bits(
        grid_point(grid, 0, last_v)?,
        quad.corners[2],
        "corner 2 at (0, nv-1)",
    );
    assert_same_bits(
        grid_point(grid, last_u, last_v)?,
        quad.corners[3],
        "corner 3 at (nu-1, nv-1)",
    );
    for i in 0..nu {
        let expected_bottom = *c0.get(i).ok_or("missing c0 sample")?;
        let expected_top = *c1.get(i).ok_or("missing c1 sample")?;
        assert_same_bits(
            grid_point(grid, i, 0)?,
            expected_bottom,
            &format!("c0 sample {i}"),
        );
        assert_same_bits(
            grid_point(grid, i, last_v)?,
            expected_top,
            &format!("c1 sample {i}"),
        );
    }
    for j in 0..nv {
        let expected_left = *d0.get(j).ok_or("missing d0 sample")?;
        let expected_right = *d1.get(j).ok_or("missing d1 sample")?;
        assert_same_bits(
            grid_point(grid, 0, j)?,
            expected_left,
            &format!("d0 sample {j}"),
        );
        assert_same_bits(
            grid_point(grid, last_u, j)?,
            expected_right,
            &format!("d1 sample {j}"),
        );
    }
    Ok(())
}

fn assert_grid_finite(grid: &SampleGrid) {
    assert_eq!(grid.points.len(), grid.nu * grid.nv, "grid point count");
    assert_eq!(grid.len(), grid.points.len(), "grid len");
    assert!(!grid.is_empty(), "grid must not be empty");
    for (index, point) in grid.points.iter().enumerate() {
        assert!(
            point.iter().all(|coordinate| coordinate.is_finite()),
            "grid point {index} is non-finite: {point:?}"
        );
    }
    assert!(
        grid.min_quality.is_finite(),
        "minimum quality must be finite"
    );
    assert!(
        grid.max_projection_residual.is_finite(),
        "maximum residual must be finite"
    );
    assert!(grid.area.is_finite(), "area must be finite");
}

#[test]
fn plane_oracle_has_exact_boundary_and_unit_quality() -> Result<(), Box<dyn Error>> {
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let quad = unit_plane_quad()?;
    let grid = sample_patch(&spec, &quad, (5, 4))?;
    assert_eq!(grid.nu, 5);
    assert_eq!(grid.nv, 4);
    assert_eq!(grid.points.len(), 20);
    assert_grid_finite(&grid);
    assert_boundaries_exact(&grid, &quad)?;

    assert_eq!(grid.index(0, 0), Some(0));
    assert_eq!(grid.index(4, 3), Some(19));
    assert_eq!(grid.index(5, 0), None);
    assert_eq!(grid.index(0, 4), None);
    assert_eq!(grid.point(5, 0), None);
    assert_eq!(grid.point(0, 4), None);

    let last_u = 4_usize;
    let last_v = 3_usize;
    let u_denominator = f64::from(u32::try_from(last_u)?);
    let v_denominator = f64::from(u32::try_from(last_v)?);
    for i in 0..grid.nu {
        let u = f64::from(u32::try_from(i)?) / u_denominator;
        for j in 0..grid.nv {
            let v = f64::from(u32::try_from(j)?) / v_denominator;
            let point = grid_point(&grid, i, j)?;
            assert!(
                (point[0] - u).abs() <= 1e-14
                    && (point[1] - v).abs() <= 1e-14
                    && point[2].abs() <= 1e-14,
                "plane sample ({i}, {j}) is {point:?}, expected ({u}, {v}, 0)"
            );
        }
    }
    assert!(
        (grid.min_quality - 1.0).abs() <= 1e-12,
        "plane minimum quality {} should be 1",
        grid.min_quality
    );
    assert_eq!(grid.min_quality_cell, (0, 0));
    assert_eq!(grid.orientation.to_bits(), 1.0_f64.to_bits());
    assert!(
        (grid.area - 1.0).abs() <= 1e-12,
        "plane area {} should be 1",
        grid.area
    );
    assert_eq!(
        grid.max_projection_residual.to_bits(),
        0.0_f64.to_bits(),
        "exact plane guesses need no Newton update"
    );

    let coarse = sample_patch(&spec, &quad, (2, 2))?;
    assert_eq!(coarse.nu, 2);
    assert_eq!(coarse.nv, 2);
    assert_eq!(coarse.points.len(), 4);
    assert_boundaries_exact(&coarse, &quad)?;
    assert_eq!(coarse.max_projection_residual.to_bits(), 0.0_f64.to_bits());
    assert!((coarse.area - 1.0).abs() <= 1e-12);
    assert!((coarse.min_quality - 1.0).abs() <= 1e-12);

    let repeat = sample_patch(&spec, &quad, (5, 4))?;
    assert_eq!(grid, repeat, "plane sampling must be deterministic");
    Ok(())
}

#[test]
fn sphere_oracle_projects_interior_and_preserves_boundaries() -> Result<(), Box<dyn Error>> {
    let field = sphere_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let theta_values = [
        0.5_f64, 0.5625, 0.625, 0.6875, 0.75, 0.8125, 0.875, 0.9375, 1.0,
    ];
    let phi_values = [
        0.25_f64, 0.3125, 0.375, 0.4375, 0.5, 0.5625, 0.625, 0.6875, 0.75,
    ];
    let theta0 = 0.5_f64;
    let theta1 = 1.0_f64;
    let phi0 = 0.25_f64;
    let phi1 = 0.75_f64;
    let corners = [
        sphere_point(theta0, phi0),
        sphere_point(theta1, phi0),
        sphere_point(theta0, phi1),
        sphere_point(theta1, phi1),
    ];
    let c0: Vec<[f64; 3]> = theta_values
        .iter()
        .map(|&theta| sphere_point(theta, phi0))
        .collect();
    let c1: Vec<[f64; 3]> = theta_values
        .iter()
        .map(|&theta| sphere_point(theta, phi1))
        .collect();
    let d0: Vec<[f64; 3]> = phi_values
        .iter()
        .map(|&phi| sphere_point(theta0, phi))
        .collect();
    let d1: Vec<[f64; 3]> = phi_values
        .iter()
        .map(|&phi| sphere_point(theta1, phi))
        .collect();
    let quad = quad_from_curves(0, 0, corners, &c0, &c1, &d0, &d1)?;

    let grid = sample_patch(&spec, &quad, (9, 9))?;
    assert_grid_finite(&grid);
    assert_boundaries_exact(&grid, &quad)?;
    assert!(
        grid.max_projection_residual < spec.tol,
        "sphere residual {} must be below tolerance {}",
        grid.max_projection_residual,
        spec.tol
    );
    for i in 0..grid.nu {
        for j in 0..grid.nv {
            let point = grid_point(&grid, i, j)?;
            let radius = point[0].hypot(point[1]).hypot(point[2]);
            assert!(
                (radius - 1.0).abs() <= 1e-9,
                "sphere sample ({i}, {j}) radius {radius} deviates from 1"
            );
        }
    }
    assert!(
        grid.min_quality > 0.5 && grid.min_quality <= 1.0,
        "sphere minimum quality {} should be in (0.5, 1]",
        grid.min_quality
    );
    assert!(
        grid.min_quality_cell.0 < grid.nu - 1 && grid.min_quality_cell.1 < grid.nv - 1,
        "sphere minimum-quality cell {:?} must be in bounds",
        grid.min_quality_cell
    );
    assert_eq!(grid.orientation.to_bits(), 1.0_f64.to_bits());
    let expected_area = (theta0.cos() - theta1.cos()) * (phi1 - phi0);
    assert!(
        (grid.area - expected_area).abs() < 5e-3,
        "sphere sampled area {} should approach analytic {}",
        grid.area,
        expected_area
    );
    Ok(())
}

fn gyroid_setup() -> Result<(Field, tpms_trace::SplitLayout), Box<dyn Error>> {
    let field = field_for_preset(Preset::Gyroid)?;
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let layout = build_layout(&spec, cell, &LayoutOpts::default())?;
    let split = split_layout(&spec, &layout, &SplitOpts::default())?;
    Ok((field, split))
}

#[test]
fn gyroid_test_cell_has_no_folds() -> Result<(), Box<dyn Error>> {
    let (field, split) = gyroid_setup()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    assert_eq!(split.quads.len(), 48, "gyroid quads");
    let mut total_area = 0.0_f64;
    let mut min_quality = f64::INFINITY;
    let mut min_quality_place = (0_usize, 0_usize, (0_usize, 0_usize));
    let mut max_residual = 0.0_f64;
    for quad in &split.quads {
        let grid = sample_patch(&spec, quad, DEFAULT_PATCH_RESOLUTION)?;
        assert_grid_finite(&grid);
        assert_eq!(grid.nu, 17, "quad default nu");
        assert_eq!(grid.nv, 17, "quad default nv");
        assert_eq!(grid.points.len(), 289, "quad sample count");
        assert_eq!(
            grid.orientation.to_bits(),
            (-1.0_f64).to_bits(),
            "quad face {} side {} orientation",
            quad.face,
            quad.side
        );
        assert_boundaries_exact(&grid, quad)?;
        total_area += grid.area;
        if grid.min_quality < min_quality {
            min_quality = grid.min_quality;
            min_quality_place = (quad.face, quad.side, grid.min_quality_cell);
        }
        max_residual = max_residual.max(grid.max_projection_residual);
    }
    assert!(
        min_quality > 0.85 && min_quality < 0.87,
        "gyroid minimum quality {min_quality} should reproduce the P1-00 prototype value near 0.8552"
    );
    let normalized_area = total_area / (TAU * TAU);
    assert!(
        (normalized_area - 3.091_830).abs() < 2e-4,
        "gyroid normalized area {normalized_area} (phase area {total_area}) should reproduce the P1-00 prototype value 3.091830"
    );
    assert!(
        max_residual < spec.tol,
        "gyroid max projection residual {max_residual} must be below tolerance {}",
        spec.tol
    );
    println!(
        "gyroid 48 quads 17x17: min_quality={min_quality:.6} at face/side/cell={min_quality_place:?}, \
         total_area={total_area:.6} normalized={normalized_area:.6}, max_residual={max_residual:.3e}"
    );

    let first = sample_patch(&spec, &split.quads[0], DEFAULT_PATCH_RESOLUTION)?;
    let repeat = sample_patch(&spec, &split.quads[0], DEFAULT_PATCH_RESOLUTION)?;
    assert_eq!(first, repeat, "gyroid quad sampling must be deterministic");
    Ok(())
}

#[test]
fn twisted_quad_is_rejected_as_a_fold() -> Result<(), Box<dyn Error>> {
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let corners = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    // The left boundary bulges far to the right, so the Coons blend folds
    // near the lower boundary while the total patch orientation flips to -1.
    let quad = quad_from_curves(
        0,
        0,
        corners,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        &[[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        &[[0.0, 0.0, 0.0], [3.0, 0.5, 0.0], [0.0, 1.0, 0.0]],
        &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
    )?;
    match sample_patch(&spec, &quad, DEFAULT_PATCH_RESOLUTION) {
        Err(PatchError::Fold {
            face,
            side,
            cell,
            signed_area,
            quality,
        }) => {
            assert_eq!((face, side), (0, 0));
            assert!(
                cell.0 < 16 && cell.1 < 16,
                "folded cell {cell:?} must be in bounds"
            );
            assert!(
                signed_area.is_finite() && quality.is_finite(),
                "fold diagnostics must be finite: {signed_area}, {quality}"
            );
            assert!(
                signed_area <= 0.0 || quality <= 0.0,
                "fold must report a non-positive signed area or quality"
            );
        }
        other => panic!("expected PatchError::Fold for twisted quad, got {other:?}"),
    }
    Ok(())
}

#[test]
fn symmetric_bow_tie_and_collapsed_edge_are_degenerate() -> Result<(), Box<dyn Error>> {
    let field = plane_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };

    let bow_tie_corners = [
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let bow_tie = quad_from_curves(
        3,
        2,
        bow_tie_corners,
        &[[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
        &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        &[[1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
    )?;
    assert_eq!(
        sample_patch(&spec, &bow_tie, (2, 2)),
        Err(PatchError::DegeneratePatch { face: 3, side: 2 })
    );

    // The stored arc lengths are strictly increasing even though the first
    // segment repeats its start point; its u endpoint at fraction 0.5 equals
    // the corner, collapsing the first cell edge.
    let collapsed = QuadFace {
        face: 1,
        side: 4,
        corners: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ],
        c0: Arc::new(polyline_with_lengths(
            &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            &[0.0, 1.0, 2.0],
        )),
        c1: Arc::new(polyline_from_points(&[[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]])?),
        d0: Arc::new(polyline_from_points(&[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0]])?),
        d1: Arc::new(polyline_from_points(&[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]])?),
    };
    match sample_patch(&spec, &collapsed, (3, 3)) {
        Err(PatchError::DegenerateCell { face, side, cell }) => {
            assert_eq!((face, side), (1, 4));
            assert_eq!(cell, (0, 0));
        }
        other => panic!("expected DegenerateCell for collapsed edge, got {other:?}"),
    }
    Ok(())
}

#[test]
fn invalid_surface_resolution_and_quad_fail_before_evaluation() -> Result<(), Box<dyn Error>> {
    let missing = missing_parameter_gradient_field()?;
    let spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-6,
    };
    let quad = unit_plane_quad()?;

    for level in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec { level, ..spec };
        assert_eq!(
            sample_patch(&bad, &quad, (3, 3)),
            Err(PatchError::InvalidLevel),
            "level {level}"
        );
    }
    for tol in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec { tol, ..spec };
        assert_eq!(
            sample_patch(&bad, &quad, (3, 3)),
            Err(PatchError::InvalidTolerance),
            "tolerance {tol}"
        );
    }
    for res in [
        (0, 3),
        (1, 3),
        (3, 0),
        (3, 1),
        (1_000_001, 2),
        (2, 1_000_001),
        (1000, 1001),
        (usize::MAX, 2),
    ] {
        assert_eq!(
            sample_patch(&spec, &quad, res),
            Err(PatchError::InvalidResolution {
                nu: res.0,
                nv: res.1
            }),
            "resolution {res:?}"
        );
    }

    let mut bad_quad = quad.clone();
    bad_quad.face = 5;
    bad_quad.side = 6;
    bad_quad.corners[2][1] = f64::NAN;
    assert_eq!(
        sample_patch(&spec, &bad_quad, (3, 3)),
        Err(PatchError::InvalidQuad { face: 5, side: 6 })
    );

    // A bad level beats bad tolerance, resolution and curves; bad tolerance
    // beats bad resolution; resolution beats bad curves.
    let mut bad_curves = quad.clone();
    bad_curves.face = 2;
    bad_curves.side = 7;
    bad_curves.c0 = Arc::new(polyline_with_lengths(&[[0.0, 0.0, 0.0]], &[0.0]));
    let both_bad = SurfaceSpec {
        level: f64::NAN,
        tol: -1.0,
        ..spec
    };
    assert_eq!(
        sample_patch(&both_bad, &bad_curves, (1, 1)),
        Err(PatchError::InvalidLevel)
    );
    let bad_tol = SurfaceSpec {
        tol: f64::NAN,
        ..spec
    };
    assert_eq!(
        sample_patch(&bad_tol, &bad_curves, (1, 1)),
        Err(PatchError::InvalidTolerance)
    );
    assert_eq!(
        sample_patch(&spec, &bad_curves, (1, 1)),
        Err(PatchError::InvalidResolution { nu: 1, nv: 1 })
    );
    Ok(())
}

fn malformed_curve_copy(quad: &QuadFace, which: BoundaryCurve) -> QuadFace {
    let mut bad = quad.clone();
    bad.face = 2;
    bad.side = 7;
    match which {
        BoundaryCurve::C0 => {
            bad.c0 = Arc::new(Polyline {
                points: vec![[f64::NAN, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                arc_lengths: vec![0.0, 1.0, 2.0],
                closed: false,
            });
        }
        BoundaryCurve::C1 => {
            bad.c1 = Arc::new(Polyline {
                points: vec![[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
                arc_lengths: vec![0.0],
                closed: false,
            });
        }
        BoundaryCurve::D0 => {
            bad.d0 = Arc::new(polyline_with_lengths(
                &[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                &[1.0, 2.0],
            ));
        }
        BoundaryCurve::D1 => {
            bad.d1 = Arc::new(polyline_with_lengths(
                &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
                &[0.0, 0.0],
            ));
        }
    }
    bad
}

#[test]
fn malformed_boundary_curves_fail_before_endpoint_checks() -> Result<(), Box<dyn Error>> {
    let missing = missing_parameter_gradient_field()?;
    let spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-6,
    };
    let quad = unit_plane_quad()?;
    for curve in [
        BoundaryCurve::C0,
        BoundaryCurve::C1,
        BoundaryCurve::D0,
        BoundaryCurve::D1,
    ] {
        let bad = malformed_curve_copy(&quad, curve);
        assert_eq!(
            sample_patch(&spec, &bad, (3, 3)),
            Err(PatchError::InvalidBoundary {
                face: 2,
                side: 7,
                curve
            }),
            "malformed {curve:?}"
        );
    }

    // A malformed later curve wins over an earlier endpoint mismatch.
    let mut both = quad.clone();
    both.face = 2;
    both.side = 7;
    let mut c0_mismatch = (*both.c0).clone();
    if let Some(start) = c0_mismatch.points.first_mut() {
        start[0] = 1.0;
    }
    both.c0 = Arc::new(c0_mismatch);
    both.d1 = Arc::new(polyline_with_lengths(
        &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
        &[0.0, 0.0],
    ));
    assert_eq!(
        sample_patch(&spec, &both, (3, 3)),
        Err(PatchError::InvalidBoundary {
            face: 2,
            side: 7,
            curve: BoundaryCurve::D1
        })
    );
    Ok(())
}

type CurveMutation = (BoundaryCurve, usize, fn(&mut QuadFace));

fn assert_corner_mismatch(
    spec: &SurfaceSpec<'_>,
    quad: &QuadFace,
    curve: BoundaryCurve,
    corner: usize,
) {
    match sample_patch(spec, quad, (3, 3)) {
        Err(PatchError::CornerMismatch {
            face,
            side,
            curve: actual_curve,
            corner: actual_corner,
            expected,
            actual,
        }) => {
            assert_eq!((face, side), (2, 7));
            assert_eq!((actual_curve, actual_corner), (curve, corner));
            assert!(actual.iter().all(|coordinate| coordinate.is_finite()));
            let _ = expected;
        }
        other => panic!("expected {curve:?} corner {corner} mismatch, got {other:?}"),
    }
}

#[test]
fn curve_endpoints_must_match_corners_bitwise() -> Result<(), Box<dyn Error>> {
    let missing = missing_parameter_gradient_field()?;
    let spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-6,
    };
    let quad = unit_plane_quad()?;

    let mut mismatch = quad.clone();
    mismatch.face = 2;
    mismatch.side = 7;
    let mut c0_bits = (*mismatch.c0).clone();
    if let Some(start) = c0_bits.points.first_mut() {
        start[0] = -0.0;
    }
    mismatch.c0 = Arc::new(c0_bits);
    match sample_patch(&spec, &mismatch, (3, 3)) {
        Err(PatchError::CornerMismatch {
            face,
            side,
            curve,
            corner,
            expected,
            actual,
        }) => {
            assert_eq!((face, side, curve, corner), (2, 7, BoundaryCurve::C0, 0));
            assert_eq!(expected, [0.0, 0.0, 0.0]);
            assert_eq!(actual[0].to_bits(), (-0.0_f64).to_bits());
            assert_eq!(actual[1].to_bits(), 0.0_f64.to_bits());
        }
        other => panic!("expected bitwise C0 corner mismatch, got {other:?}"),
    }

    let cases: [CurveMutation; 8] = [
        (BoundaryCurve::C0, 0, |q| {
            let mut curve = (*q.c0).clone();
            if let Some(point) = curve.points.first_mut() {
                point[0] += 0.25;
            }
            q.c0 = Arc::new(curve);
        }),
        (BoundaryCurve::C0, 1, |q| {
            let mut curve = (*q.c0).clone();
            if let Some(point) = curve.points.last_mut() {
                point[0] += 0.25;
            }
            q.c0 = Arc::new(curve);
        }),
        (BoundaryCurve::C1, 2, |q| {
            let mut curve = (*q.c1).clone();
            if let Some(point) = curve.points.first_mut() {
                point[1] += 0.25;
            }
            q.c1 = Arc::new(curve);
        }),
        (BoundaryCurve::C1, 3, |q| {
            let mut curve = (*q.c1).clone();
            if let Some(point) = curve.points.last_mut() {
                point[0] += 0.25;
            }
            q.c1 = Arc::new(curve);
        }),
        (BoundaryCurve::D0, 0, |q| {
            let mut curve = (*q.d0).clone();
            if let Some(point) = curve.points.first_mut() {
                point[0] += 0.25;
            }
            q.d0 = Arc::new(curve);
        }),
        (BoundaryCurve::D0, 2, |q| {
            let mut curve = (*q.d0).clone();
            if let Some(point) = curve.points.last_mut() {
                point[1] += 0.25;
            }
            q.d0 = Arc::new(curve);
        }),
        (BoundaryCurve::D1, 1, |q| {
            let mut curve = (*q.d1).clone();
            if let Some(point) = curve.points.first_mut() {
                point[0] += 0.25;
            }
            q.d1 = Arc::new(curve);
        }),
        (BoundaryCurve::D1, 3, |q| {
            let mut curve = (*q.d1).clone();
            if let Some(point) = curve.points.last_mut() {
                point[1] += 0.25;
            }
            q.d1 = Arc::new(curve);
        }),
    ];
    for (curve, corner, mutate) in cases {
        let mut bad = quad.clone();
        bad.face = 2;
        bad.side = 7;
        mutate(&mut bad);
        assert_corner_mismatch(&spec, &bad, curve, corner);
    }
    Ok(())
}

#[test]
fn typed_field_and_projection_failures() -> Result<(), Box<dyn Error>> {
    let missing = missing_parameter_gradient_field()?;
    let spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-6,
    };
    let quad = unit_plane_quad()?;

    match sample_patch(&spec, &quad, (3, 3)) {
        Err(PatchError::Projection {
            face,
            side,
            sample,
            source,
        }) => {
            assert_eq!((face, side, sample), (0, 0, (1, 1)));
            assert!(matches!(
                source,
                ProjectError::Eval(EvalError::UnknownParam(id)) if id.index() == 0
            ));
        }
        other => panic!("expected Projection at sample (1, 1), got {other:?}"),
    }

    match sample_patch(&spec, &quad, (2, 2)) {
        Err(PatchError::Eval(EvalError::UnknownParam(id))) => {
            assert_eq!(id.index(), 0);
        }
        other => panic!("expected Eval UnknownParam for normals, got {other:?}"),
    }
    Ok(())
}

#[test]
fn nonfinite_and_gradient_failures() -> Result<(), Box<dyn Error>> {
    let quad = unit_plane_quad()?;
    let squared = z_squared_field()?;
    let singular_spec = SurfaceSpec {
        field: &squared,
        level: 0.0,
        tol: 1e-6,
    };
    match sample_patch(&singular_spec, &quad, (2, 2)) {
        Err(PatchError::GradientTooSmall {
            face,
            side,
            point,
            gradient_norm,
        }) => {
            assert_eq!((face, side), (0, 0));
            assert_eq!(point, [0.0, 0.0, 0.0]);
            assert_eq!(gradient_norm.to_bits(), 0.0_f64.to_bits());
        }
        other => panic!("expected GradientTooSmall, got {other:?}"),
    }

    let cubed = z_cubed_field()?;
    let cubed_spec = SurfaceSpec {
        field: &cubed,
        level: 0.0,
        tol: 1e-6,
    };
    let huge_z = 1e200_f64;
    let huge_quad = quad_from_curves(
        1,
        2,
        [
            [0.0, 0.0, huge_z],
            [1.0, 0.0, huge_z],
            [0.0, 1.0, huge_z],
            [1.0, 1.0, huge_z],
        ],
        &[[0.0, 0.0, huge_z], [1.0, 0.0, huge_z]],
        &[[0.0, 1.0, huge_z], [1.0, 1.0, huge_z]],
        &[[0.0, 0.0, huge_z], [0.0, 1.0, huge_z]],
        &[[1.0, 0.0, huge_z], [1.0, 1.0, huge_z]],
    )?;
    match sample_patch(&cubed_spec, &huge_quad, (2, 2)) {
        Err(PatchError::NonFiniteNormal {
            face,
            side,
            point,
            gradient,
        }) => {
            assert_eq!((face, side), (1, 2));
            assert_eq!(point[2].to_bits(), huge_z.to_bits());
            assert!(!gradient[2].is_finite(), "gradient {gradient:?}");
        }
        other => panic!("expected NonFiniteNormal, got {other:?}"),
    }

    let huge_plane = huge_plane_field()?;
    let huge_spec = SurfaceSpec {
        field: &huge_plane,
        level: 0.0,
        tol: 1e-6,
    };
    let big = 1e308_f64;
    let huge_patch = quad_from_curves(
        4,
        1,
        [
            [big, 0.0, 0.0],
            [big, 1.0, 0.0],
            [big, 0.0, 1.0],
            [big, 1.0, 1.0],
        ],
        &[[big, 0.0, 0.0], [big, 1.0, 0.0]],
        &[[big, 0.0, 1.0], [big, 1.0, 1.0]],
        &[[big, 0.0, 0.0], [big, 0.0, 1.0]],
        &[[big, 1.0, 0.0], [big, 1.0, 1.0]],
    )?;
    match sample_patch(&huge_spec, &huge_patch, (3, 3)) {
        Err(PatchError::NonFinitePoint {
            face,
            side,
            sample,
            point,
        }) => {
            assert_eq!((face, side, sample), (4, 1, (1, 1)));
            assert!(
                !point.iter().all(|coordinate| coordinate.is_finite()),
                "non-finite blend reported {point:?}"
            );
        }
        other => panic!("expected NonFinitePoint from overflowing Coons blend, got {other:?}"),
    }
    Ok(())
}

#[test]
fn patch_error_display_and_sources_are_stable() {
    let errors = [
        PatchError::InvalidLevel,
        PatchError::InvalidTolerance,
        PatchError::InvalidResolution { nu: 1, nv: 2 },
        PatchError::InvalidQuad { face: 0, side: 0 },
        PatchError::InvalidBoundary {
            face: 0,
            side: 1,
            curve: BoundaryCurve::C0,
        },
        PatchError::CornerMismatch {
            face: 2,
            side: 3,
            curve: BoundaryCurve::D1,
            corner: 3,
            expected: [0.0; 3],
            actual: [1.0; 3],
        },
        PatchError::Eval(EvalError::UnknownParam(ParamId::new(0))),
        PatchError::NonFinitePoint {
            face: 0,
            side: 0,
            sample: (1, 2),
            point: [f64::INFINITY, 0.0, 0.0],
        },
        PatchError::NonFiniteNormal {
            face: 0,
            side: 0,
            point: [0.0; 3],
            gradient: [f64::INFINITY, 0.0, 0.0],
        },
        PatchError::GradientTooSmall {
            face: 0,
            side: 0,
            point: [0.0; 3],
            gradient_norm: 0.0,
        },
        PatchError::Projection {
            face: 0,
            side: 0,
            sample: (1, 1),
            source: ProjectError::InvalidLevel,
        },
        PatchError::DegeneratePatch { face: 0, side: 0 },
        PatchError::DegenerateCell {
            face: 0,
            side: 0,
            cell: (0, 0),
        },
        PatchError::Fold {
            face: 0,
            side: 0,
            cell: (0, 0),
            signed_area: -1.0,
            quality: -0.5,
        },
    ];
    for (index, error) in errors.iter().enumerate() {
        let message = error.to_string();
        assert!(!message.is_empty(), "patch error {index} has empty Display");
        let expected_source = matches!(error, PatchError::Eval(_) | PatchError::Projection { .. });
        assert_eq!(
            error.source().is_some(),
            expected_source,
            "patch error {index}: source presence"
        );
    }
    let fold = errors.last().map_or_default(ToString::to_string);
    assert!(
        fold.contains("cell (0, 0)") && fold.contains("folded"),
        "unexpected Fold display: {fold}"
    );
}

#[test]
fn boundary_error_labels_name_curves() {
    for (index, name) in ["c0", "c1", "d0", "d1"].iter().enumerate() {
        let curve = match index {
            0 => BoundaryCurve::C0,
            1 => BoundaryCurve::C1,
            2 => BoundaryCurve::D0,
            _ => BoundaryCurve::D1,
        };
        let invalid = PatchError::InvalidBoundary {
            face: 2,
            side: 3,
            curve,
        };
        assert!(
            invalid.to_string().contains(name),
            "InvalidBoundary label {index}: {name}"
        );
        let error = PatchError::CornerMismatch {
            face: 2,
            side: 3,
            curve,
            corner: 1,
            expected: [0.0; 3],
            actual: [1.0; 3],
        };
        let message = error.to_string();
        assert!(
            message.contains("face 2") && message.contains("side 3") && message.contains(name),
            "unexpected {name} CornerMismatch display: {message}"
        );
    }
}

#[test]
fn sample_defaults_are_stable() {
    assert_eq!(DEFAULT_PATCH_RESOLUTION, (17, 17));
    assert_eq!(BoundaryCurve::C0, BoundaryCurve::C0);
    assert_ne!(BoundaryCurve::C0, BoundaryCurve::D1);
}
