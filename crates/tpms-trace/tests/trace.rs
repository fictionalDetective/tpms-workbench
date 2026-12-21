// SPDX-License-Identifier: Apache-2.0

//! P1-07: planar section curve tracer tests.
//!
//! Analytical circles and lines verify seed scanning, predictor-corrector
//! tolerance, closed-loop closure within `eps`, rectangle exits and all three
//! plane axes. Preset sections verify real fields; error tests cover typed
//! validation and runtime failures without panics.

use std::error::Error;
use std::f64::consts::{FRAC_PI_2, PI};

use tpms_field::{Arena, Axis, EvalError, ExprError, ExprId, Field, ParamId, Preset};
use tpms_trace::{
    DEFAULT_TRACE_CLOSE_TOLERANCE, DEFAULT_TRACE_INITIAL_STEP, DEFAULT_TRACE_MAX_CORRECTIONS,
    DEFAULT_TRACE_MAX_STEP, DEFAULT_TRACE_MAX_STEPS, DEFAULT_TRACE_MAX_TURN,
    DEFAULT_TRACE_MIN_STEP, DEFAULT_TRACE_SEED_GRID, Plane, Polyline, Rect2, SurfaceSpec,
    TraceError, TraceOpts, trace_section,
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

fn circle_field(plane_axis: Axis) -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| {
        let (first_axis, second_axis) = match plane_axis {
            Axis::X => (Axis::Y, Axis::Z),
            Axis::Y => (Axis::X, Axis::Z),
            Axis::Z => (Axis::X, Axis::Y),
        };
        let first = arena.var(first_axis);
        let second = arena.var(second_axis);
        let first_squared = arena.powi(first, 2);
        let second_squared = arena.powi(second, 2);
        arena.add(first_squared, second_squared)
    })
}

fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

fn plane_point(plane: Plane, uv: [f64; 2]) -> [f64; 3] {
    let [u, v] = uv;
    match plane.axis {
        Axis::X => [plane.offset, u, v],
        Axis::Y => [u, plane.offset, v],
        Axis::Z => [u, v, plane.offset],
    }
}

fn plane_uv(plane: Plane, point: [f64; 3]) -> [f64; 2] {
    match plane.axis {
        Axis::X => [point[1], point[2]],
        Axis::Y => [point[0], point[2]],
        Axis::Z => [point[0], point[1]],
    }
}

fn in_plane_gradient(plane: Plane, gradient: [f64; 3]) -> [f64; 2] {
    let [gx, gy, gz] = gradient;
    match plane.axis {
        Axis::X => [gy, gz],
        Axis::Y => [gx, gz],
        Axis::Z => [gx, gy],
    }
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

fn first_point(polyline: &Polyline, label: &str) -> Result<[f64; 3], Box<dyn Error>> {
    polyline
        .points
        .first()
        .copied()
        .ok_or_else(|| format!("{label}: empty polyline").into())
}

fn last_point(polyline: &Polyline, label: &str) -> Result<[f64; 3], Box<dyn Error>> {
    polyline
        .points
        .last()
        .copied()
        .ok_or_else(|| format!("{label}: empty polyline").into())
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tolerance * scale,
        "{label}: actual {actual:?} expected {expected:?}"
    );
}

fn assert_polyline_on_surface(
    polyline: &Polyline,
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    opts: &TraceOpts,
    label: &str,
) -> Result<(), Box<dyn Error>> {
    assert!(!polyline.points.is_empty(), "{label}: no points");
    assert_eq!(
        polyline.points.len(),
        polyline.arc_lengths.len(),
        "{label}: point/arc-length length mismatch"
    );
    let fixed = axis_index(plane.axis);
    for (index, point) in polyline.points.iter().enumerate() {
        assert!(
            point.iter().all(|coordinate| coordinate.is_finite()),
            "{label}: non-finite point {point:?} at {index}"
        );
        assert_eq!(
            point[fixed].to_bits(),
            plane.offset.to_bits(),
            "{label}: plane coordinate changed at point {index}"
        );
        let value = spec.field.eval(*point)?;
        assert!(value.is_finite(), "{label}: non-finite field at {index}");
        let gradient = in_plane_gradient(plane, spec.field.grad(*point)?);
        let gradient_norm = gradient[0].hypot(gradient[1]);
        assert!(
            gradient_norm.is_finite() && gradient_norm >= opts.min_gradient,
            "{label}: invalid in-plane gradient norm {gradient_norm:e} at {index}"
        );
        let estimated = (value - spec.level).abs() / gradient_norm;
        assert!(
            estimated < spec.tol,
            "{label}: point {index} estimated distance {estimated:e} >= tol {:e}",
            spec.tol
        );
    }
    let first_arc = polyline
        .arc_lengths
        .first()
        .copied()
        .ok_or_else(|| format!("{label}: empty arc lengths"))?;
    assert_eq!(first_arc, 0.0, "{label}: first arc length");
    for (index, window) in polyline.points.windows(2).enumerate() {
        let [from, to] = window else {
            continue;
        };
        let previous = polyline
            .arc_lengths
            .get(index)
            .copied()
            .ok_or_else(|| format!("{label}: missing arc length {index}"))?;
        let current = polyline
            .arc_lengths
            .get(index + 1)
            .copied()
            .ok_or_else(|| format!("{label}: missing arc length {}", index + 1))?;
        assert!(current.is_finite(), "{label}: non-finite arc length");
        let chord = distance3(*from, *to);
        assert_close(
            current - previous,
            chord,
            1e-12,
            &format!("{label}: arc increment {index}"),
        );
    }
    Ok(())
}

#[test]
fn lines_use_seed_scan_and_exit_at_rectangle_boundaries() -> Result<(), Box<dyn Error>> {
    let plane = Plane {
        axis: Axis::X,
        offset: 0.3,
    };
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };

    // f = Y with level 0.25: the seed grid includes an exact-zero column.
    let horizontal_field = field_from_root(|arena| arena.var(Axis::Y))?;
    let horizontal_spec = SurfaceSpec {
        field: &horizontal_field,
        level: 0.25,
        tol: 1e-12,
    };
    let horizontal_opts = TraceOpts {
        seed_grid: [8, 8],
        ..TraceOpts::default()
    };
    let horizontal = trace_section(&horizontal_spec, plane, rect, &horizontal_opts)?;
    assert_eq!(horizontal.len(), 1, "exact-zero grid seeds yield one line");
    let horizontal_line = horizontal.first().ok_or("missing horizontal polyline")?;
    assert!(!horizontal_line.closed);
    assert_polyline_on_surface(
        horizontal_line,
        &horizontal_spec,
        plane,
        &horizontal_opts,
        "horizontal line",
    )?;
    let start = first_point(horizontal_line, "horizontal line")?;
    let end = last_point(horizontal_line, "horizontal line")?;
    assert_close(start[1], 0.25, 1e-12, "horizontal u");
    assert_close(end[1], 0.25, 1e-12, "horizontal u");
    assert_close(start[2], -1.0, 1e-12, "horizontal start v");
    assert_close(end[2], 1.0, 1e-12, "horizontal end v");

    // f = Z with level -0.3: no grid line is zero, so seeds come from
    // bisecting sign-changing grid edges; the curve exits the two U sides.
    let vertical_field = field_from_root(|arena| arena.var(Axis::Z))?;
    let vertical_spec = SurfaceSpec {
        field: &vertical_field,
        level: -0.3,
        tol: 1e-12,
    };
    let vertical_opts = TraceOpts {
        seed_grid: [7, 7],
        ..TraceOpts::default()
    };
    let vertical = trace_section(&vertical_spec, plane, rect, &vertical_opts)?;
    assert_eq!(vertical.len(), 1, "bisected seeds yield one line");
    let vertical_line = vertical.first().ok_or("missing vertical polyline")?;
    assert!(!vertical_line.closed);
    assert_polyline_on_surface(
        vertical_line,
        &vertical_spec,
        plane,
        &vertical_opts,
        "vertical line",
    )?;
    let start = first_point(vertical_line, "vertical line")?;
    let end = last_point(vertical_line, "vertical line")?;
    assert_close(start[2], -0.3, 1e-12, "vertical v");
    assert_close(end[2], -0.3, 1e-12, "vertical v");
    assert_close(start[1].abs(), 1.0, 1e-12, "vertical start boundary");
    assert_close(end[1].abs(), 1.0, 1e-12, "vertical end boundary");
    assert_ne!(
        start[1].is_sign_positive(),
        end[1].is_sign_positive(),
        "line must join opposite rectangle sides"
    );
    Ok(())
}

#[test]
fn closed_circles_close_within_eps_on_every_plane_axis() -> Result<(), Box<dyn Error>> {
    let radius = 0.75;
    let circumference = 2.0 * PI * radius;
    // A unit cell mapped to phase coordinates has eps = 2*pi*1e-3.
    let eps = 2.0 * PI * 1e-3;
    let rect = Rect2 {
        min: [-1.5, -1.5],
        max: [1.5, 1.5],
    };
    let cases = [(Axis::X, 0.37), (Axis::Y, -0.4), (Axis::Z, 0.2)];
    for (axis, offset) in cases {
        let field = circle_field(axis)?;
        let spec = SurfaceSpec {
            field: &field,
            level: radius * radius,
            tol: 1e-11,
        };
        let opts = TraceOpts {
            seed_grid: [18, 18],
            close_tolerance: eps,
            ..TraceOpts::default()
        };
        let plane = Plane { axis, offset };
        let label = format!("circle on {axis:?}");
        let polylines = trace_section(&spec, plane, rect, &opts)?;
        assert_eq!(polylines.len(), 1, "{label}: expected one loop");
        let circle = polylines.first().ok_or("missing circle polyline")?;
        assert!(circle.closed, "{label}: not closed");
        assert!(
            circle.points.len() > 16,
            "{label}: too few points for a circle"
        );
        assert_polyline_on_surface(circle, &spec, plane, &opts, &label)?;
        let first = first_point(circle, &label)?;
        let last = last_point(circle, &label)?;
        assert_eq!(
            first, last,
            "{label}: closed loop snaps exactly to its seed"
        );
        assert!(
            distance3(first, last) <= eps,
            "{label}: closure distance exceeds eps"
        );
        for (index, point) in circle.points.iter().enumerate() {
            let [u, v] = plane_uv(plane, *point);
            let radial = u.hypot(v);
            assert_close(
                radial,
                radius,
                1e-8,
                &format!("{label}: radius at point {index}"),
            );
        }
        assert!(
            (circle.total_length() - circumference).abs() <= 1e-3 * circumference,
            "{label}: chord length {:?} differs from circumference {circumference:?}",
            circle.total_length()
        );
        let repeated = trace_section(&spec, plane, rect, &opts)?;
        assert_eq!(repeated, polylines, "{label}: trace must be deterministic");
    }
    Ok(())
}

#[test]
fn preset_sections_satisfy_tolerance() -> Result<(), Box<dyn Error>> {
    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-PI, -PI],
        max: [PI, PI],
    };
    let eps = 2.0 * PI * 1e-3;
    for preset in Preset::ALL {
        let field = field_for_preset(preset)?;
        let spec = SurfaceSpec {
            field: &field,
            level: 0.25,
            tol: 1e-10,
        };
        let opts = TraceOpts {
            close_tolerance: eps,
            ..TraceOpts::default()
        };
        let label = format!("{preset:?} section");
        let polylines = trace_section(&spec, plane, rect, &opts)?;
        assert!(
            !polylines.is_empty(),
            "{label}: expected at least one section curve"
        );
        for (index, polyline) in polylines.iter().enumerate() {
            let curve_label = format!("{label} curve {index}");
            assert_polyline_on_surface(polyline, &spec, plane, &opts, &curve_label)?;
            if polyline.closed {
                let first = first_point(polyline, &curve_label)?;
                let last = last_point(polyline, &curve_label)?;
                assert!(
                    distance3(first, last) <= eps,
                    "{curve_label}: closed curve exceeds eps"
                );
            }
        }
    }
    Ok(())
}

fn assert_invalid_options(
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    opts: &TraceOpts,
    label: &str,
) {
    match trace_section(spec, plane, rect, opts) {
        Err(TraceError::InvalidOptions) => {}
        other => panic!("{label}: expected InvalidOptions, got {other:?}"),
    }
}

fn assert_option_case(
    spec: &SurfaceSpec<'_>,
    plane: Plane,
    rect: Rect2,
    label: &str,
    mutate: impl FnOnce(&mut TraceOpts),
) {
    let mut opts = TraceOpts::default();
    mutate(&mut opts);
    assert_invalid_options(spec, plane, rect, &opts, label);
}

fn missing_parameter_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.add(x, parameter);
    Ok(Field::new(arena, root, Vec::new())?)
}

#[test]
fn surface_and_plane_configuration_is_validated_before_evaluation() -> Result<(), Box<dyn Error>> {
    let field = missing_parameter_field()?;
    let valid_spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-6,
    };
    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };
    let valid_opts = TraceOpts::default();

    for level in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let spec = SurfaceSpec {
            level,
            ..valid_spec
        };
        assert!(matches!(
            trace_section(&spec, plane, rect, &valid_opts),
            Err(TraceError::InvalidLevel)
        ));
    }
    for tol in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let spec = SurfaceSpec { tol, ..valid_spec };
        assert!(matches!(
            trace_section(&spec, plane, rect, &valid_opts),
            Err(TraceError::InvalidTolerance)
        ));
    }
    for offset in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad_plane = Plane {
            axis: Axis::X,
            offset,
        };
        assert!(matches!(
            trace_section(&valid_spec, bad_plane, rect, &valid_opts),
            Err(TraceError::InvalidPlaneOffset { offset: rejected })
                if rejected.is_nan() == offset.is_nan()
        ));
    }

    let error = trace_section(&valid_spec, plane, rect, &valid_opts)
        .err()
        .ok_or("valid configuration should fail on the missing parameter")?;
    assert!(
        matches!(
            error,
            TraceError::Eval(EvalError::UnknownParam(id)) if id.index() == 0
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        error.source().is_some(),
        "Eval error must expose its source"
    );
    Ok(())
}

#[test]
fn rectangle_and_option_configuration_is_validated_before_evaluation() -> Result<(), Box<dyn Error>>
{
    let field = missing_parameter_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-6,
    };
    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let opts = TraceOpts::default();
    let bad_rects = [
        Rect2 {
            min: [f64::NAN, -1.0],
            max: [1.0, 1.0],
        },
        Rect2 {
            min: [-1.0, -1.0],
            max: [f64::INFINITY, 1.0],
        },
        Rect2 {
            min: [1.0, -1.0],
            max: [1.0, 1.0],
        },
        Rect2 {
            min: [2.0, -1.0],
            max: [1.0, 1.0],
        },
        Rect2 {
            min: [-1.0, 1.0],
            max: [1.0, 1.0],
        },
        Rect2 {
            min: [-1.0, 2.0],
            max: [1.0, 1.0],
        },
    ];
    for bad_rect in bad_rects {
        assert!(matches!(
            trace_section(&spec, plane, bad_rect, &opts),
            Err(TraceError::InvalidRect)
        ));
    }
    let bad_opts = TraceOpts {
        seed_grid: [0, 24],
        ..opts
    };
    assert!(matches!(
        trace_section(
            &spec,
            plane,
            Rect2 {
                min: [-1.0, -1.0],
                max: [1.0, 1.0],
            },
            &bad_opts
        ),
        Err(TraceError::InvalidOptions)
    ));
    Ok(())
}

#[test]
fn every_invalid_option_is_rejected() -> Result<(), Box<dyn Error>> {
    let field = field_from_root(|arena| arena.var(Axis::Y))?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.25,
        tol: 1e-10,
    };
    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };
    let base = TraceOpts::default();

    assert_option_case(&spec, plane, rect, "zero seed grid u", |o| {
        o.seed_grid = [0, 24];
    });
    assert_option_case(&spec, plane, rect, "zero seed grid v", |o| {
        o.seed_grid = [24, 0];
    });
    assert_option_case(&spec, plane, rect, "seed grid u too large", |o| {
        o.seed_grid = [1025, 24];
    });
    assert_option_case(&spec, plane, rect, "seed grid v too large", |o| {
        o.seed_grid = [24, 1025];
    });
    assert_option_case(&spec, plane, rect, "zero initial step", |o| {
        o.initial_step = 0.0;
    });
    assert_option_case(&spec, plane, rect, "negative initial step", |o| {
        o.initial_step = -0.1;
    });
    assert_option_case(&spec, plane, rect, "non-finite initial step", |o| {
        o.initial_step = f64::NAN;
    });
    assert_option_case(&spec, plane, rect, "initial step below min", |o| {
        o.initial_step = 0.5 * base.min_step;
    });
    assert_option_case(&spec, plane, rect, "initial step above max", |o| {
        o.initial_step = 2.0 * base.max_step;
    });
    assert_option_case(&spec, plane, rect, "zero min step", |o| {
        o.min_step = 0.0;
    });
    assert_option_case(&spec, plane, rect, "negative min step", |o| {
        o.min_step = -1.0;
    });
    assert_option_case(&spec, plane, rect, "non-finite min step", |o| {
        o.min_step = f64::INFINITY;
    });
    assert_option_case(&spec, plane, rect, "min step above max", |o| {
        o.min_step = 2.0 * base.max_step;
    });
    assert_option_case(&spec, plane, rect, "zero max step", |o| {
        o.max_step = 0.0;
    });
    assert_option_case(&spec, plane, rect, "negative max step", |o| {
        o.max_step = -1.0;
    });
    assert_option_case(&spec, plane, rect, "non-finite max step", |o| {
        o.max_step = f64::NAN;
    });
    assert_option_case(&spec, plane, rect, "zero max steps", |o| {
        o.max_steps = 0;
    });
    assert_option_case(&spec, plane, rect, "zero max corrections", |o| {
        o.max_corrections = 0;
    });
    Ok(())
}

#[test]
fn every_invalid_tolerance_option_is_rejected() -> Result<(), Box<dyn Error>> {
    let field = field_from_root(|arena| arena.var(Axis::Y))?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.25,
        tol: 1e-10,
    };
    let plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };

    assert_option_case(&spec, plane, rect, "zero min gradient", |o| {
        o.min_gradient = 0.0;
    });
    assert_option_case(&spec, plane, rect, "negative min gradient", |o| {
        o.min_gradient = -1.0;
    });
    assert_option_case(&spec, plane, rect, "non-finite min gradient", |o| {
        o.min_gradient = f64::NAN;
    });
    assert_option_case(&spec, plane, rect, "zero close tolerance", |o| {
        o.close_tolerance = 0.0;
    });
    assert_option_case(&spec, plane, rect, "negative close tolerance", |o| {
        o.close_tolerance = -1.0;
    });
    assert_option_case(&spec, plane, rect, "non-finite close tolerance", |o| {
        o.close_tolerance = f64::INFINITY;
    });
    assert_option_case(&spec, plane, rect, "zero max turn", |o| {
        o.max_turn = 0.0;
    });
    assert_option_case(&spec, plane, rect, "negative max turn", |o| {
        o.max_turn = -0.1;
    });
    assert_option_case(&spec, plane, rect, "non-finite max turn", |o| {
        o.max_turn = f64::NAN;
    });
    assert_option_case(&spec, plane, rect, "max turn at half pi", |o| {
        o.max_turn = FRAC_PI_2;
    });
    assert_option_case(&spec, plane, rect, "max turn above half pi", |o| {
        o.max_turn = FRAC_PI_2 + 0.1;
    });
    Ok(())
}

#[test]
fn gradient_correction_step_and_step_limit_failures_are_typed() -> Result<(), Box<dyn Error>> {
    let plane = Plane {
        axis: Axis::Y,
        offset: 0.0,
    };
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };

    // In-plane gradient norm 1e-9 is below the default minimum 1e-6.
    let flat_field = field_from_root(|arena| {
        let x = arena.var(Axis::X);
        let scale = arena.constant(1e-9);
        arena.mul(scale, x)
    })?;
    let flat_spec = SurfaceSpec {
        field: &flat_field,
        level: 0.0,
        tol: 1e-10,
    };
    let flat_opts = TraceOpts {
        seed_grid: [3, 3],
        ..TraceOpts::default()
    };
    match trace_section(&flat_spec, plane, rect, &flat_opts) {
        Err(TraceError::GradientTooSmall { gradient_norm, .. }) => {
            assert_close(gradient_norm, 1e-9, 1e-12, "gradient norm");
        }
        other => panic!("expected GradientTooSmall, got {other:?}"),
    }

    // A tolerance below f64 resolution cannot be met by Newton corrections.
    let sqrt_field = field_from_root(|arena| {
        let x = arena.var(Axis::X);
        arena.powi(x, 2)
    })?;
    let impossible_spec = SurfaceSpec {
        field: &sqrt_field,
        level: 2.0,
        tol: 1e-30,
    };
    let impossible_rect = Rect2 {
        min: [-2.0, -2.0],
        max: [2.0, 2.0],
    };
    let impossible_opts = TraceOpts {
        seed_grid: [4, 4],
        ..TraceOpts::default()
    };
    match trace_section(&impossible_spec, plane, impossible_rect, &impossible_opts) {
        Err(TraceError::CorrectionFailed { iterations, .. }) => {
            assert_eq!(iterations, DEFAULT_TRACE_MAX_CORRECTIONS);
        }
        other => panic!("expected CorrectionFailed, got {other:?}"),
    }

    let circle_plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    let circle_rect = Rect2 {
        min: [-1.5, -1.5],
        max: [1.5, 1.5],
    };
    let circle = circle_field(Axis::X)?;
    let circle_spec = SurfaceSpec {
        field: &circle,
        level: 0.75 * 0.75,
        tol: 1e-10,
    };

    // A fixed 0.1 step turns far more than the allowed tiny turn budget.
    let turn_opts = TraceOpts {
        seed_grid: [8, 8],
        initial_step: 0.1,
        min_step: 0.1,
        max_step: 0.1,
        max_turn: 1e-9,
        ..TraceOpts::default()
    };
    assert!(matches!(
        trace_section(&circle_spec, circle_plane, circle_rect, &turn_opts),
        Err(TraceError::StepFailed { .. })
    ));

    // One predictor step is not enough to close the circle or exit the rect.
    let one_step_opts = TraceOpts {
        seed_grid: [8, 8],
        max_steps: 1,
        ..TraceOpts::default()
    };
    match trace_section(&circle_spec, circle_plane, circle_rect, &one_step_opts) {
        Err(TraceError::MaxStepsExceeded { steps, .. }) => assert_eq!(steps, 1),
        other => panic!("expected MaxStepsExceeded, got {other:?}"),
    }
    Ok(())
}

#[test]
fn non_finite_section_values_and_points_fail_cleanly() -> Result<(), Box<dyn Error>> {
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };
    let opts = TraceOpts::default();

    // exp(1000) overflows to +inf, so the field value is rejected first.
    let exp_field = field_from_root(|arena| {
        let x = arena.var(Axis::X);
        arena.exp(x)
    })?;
    let exp_spec = SurfaceSpec {
        field: &exp_field,
        level: 0.0,
        tol: 1e-6,
    };
    let exp_plane = Plane {
        axis: Axis::X,
        offset: 1000.0,
    };
    match trace_section(&exp_spec, exp_plane, rect, &opts) {
        Err(TraceError::NonFiniteField { value, .. }) => assert!(value.is_infinite()),
        other => panic!("expected NonFiniteField, got {other:?}"),
    }

    // 1e308 - (-1e308) overflows even though both operands are finite.
    let huge_field = field_from_root(|arena| arena.constant(1e308))?;
    let huge_spec = SurfaceSpec {
        field: &huge_field,
        level: -1e308,
        tol: 1e-6,
    };
    let x_plane = Plane {
        axis: Axis::X,
        offset: 0.0,
    };
    match trace_section(&huge_spec, x_plane, rect, &opts) {
        Err(TraceError::NonFiniteResidual { residual, .. }) => assert!(residual.is_infinite()),
        other => panic!("expected NonFiniteResidual, got {other:?}"),
    }

    // 1e308*x^100 is finite near x=0.99, but its derivative overflows.
    let steep_field = field_from_root(|arena| {
        let x = arena.var(Axis::X);
        let x_power = arena.powi(x, 100);
        let scale = arena.constant(1e308);
        arena.mul(scale, x_power)
    })?;
    let steep_spec = SurfaceSpec {
        field: &steep_field,
        level: 4e307,
        tol: 1e-10,
    };
    let steep_plane = Plane {
        axis: Axis::Y,
        offset: 0.0,
    };
    let steep_rect = Rect2 {
        min: [0.985, 0.0],
        max: [0.995, 0.01],
    };
    let steep_opts = TraceOpts {
        seed_grid: [1, 1],
        ..TraceOpts::default()
    };
    match trace_section(&steep_spec, steep_plane, steep_rect, &steep_opts) {
        Err(TraceError::NonFiniteGradient { .. }) => {}
        other => panic!("expected NonFiniteGradient, got {other:?}"),
    }

    // A huge but finite predictor overflows the plane coordinate.
    let line_field = field_from_root(|arena| arena.var(Axis::X))?;
    let huge_point_spec = SurfaceSpec {
        field: &line_field,
        level: 1.2e308,
        tol: 1e308,
    };
    let huge_plane = Plane {
        axis: Axis::Y,
        offset: 0.0,
    };
    let huge_rect = Rect2 {
        min: [1e308, 1e308],
        max: [1.5e308, 1.1e308],
    };
    let huge_step_opts = TraceOpts {
        seed_grid: [1, 1],
        initial_step: 1e308,
        min_step: 1e308,
        max_step: 1e308,
        ..TraceOpts::default()
    };
    match trace_section(&huge_point_spec, huge_plane, huge_rect, &huge_step_opts) {
        Err(TraceError::NonFinitePoint { point }) => {
            assert!(point.iter().any(|coordinate| !coordinate.is_finite()));
        }
        other => panic!("expected NonFinitePoint, got {other:?}"),
    }
    Ok(())
}

#[test]
fn every_error_display_is_non_empty_and_only_eval_has_a_source() {
    let eval_error = EvalError::UnknownParam(ParamId::new(0));
    let errors = vec![
        TraceError::Eval(eval_error),
        TraceError::InvalidLevel,
        TraceError::InvalidTolerance,
        TraceError::InvalidPlaneOffset { offset: f64::NAN },
        TraceError::InvalidRect,
        TraceError::InvalidOptions,
        TraceError::NonFiniteField {
            point: [0.0, 0.0, 0.0],
            value: f64::INFINITY,
        },
        TraceError::NonFiniteResidual {
            point: [0.0, 0.0, 0.0],
            residual: f64::NAN,
        },
        TraceError::NonFiniteGradient {
            point: [0.0, 0.0, 0.0],
            gradient: [f64::NAN, 0.0, 0.0],
        },
        TraceError::NonFinitePoint {
            point: [f64::INFINITY, 0.0, 0.0],
        },
        TraceError::GradientTooSmall {
            point: [0.0, 0.0, 0.0],
            gradient_norm: 1e-12,
        },
        TraceError::CorrectionFailed {
            point: [0.0, 0.0, 0.0],
            iterations: 30,
            estimated_distance: 1e-3,
        },
        TraceError::StepFailed {
            point: [0.0, 0.0, 0.0],
            step: 1e-4,
        },
        TraceError::MaxStepsExceeded {
            point: [0.0, 0.0, 0.0],
            steps: 10,
        },
    ];
    for (index, error) in errors.iter().enumerate() {
        assert!(
            !error.to_string().is_empty(),
            "error {index} has empty Display"
        );
        if index == 0 {
            let source = error.source();
            assert!(
                matches!(source, Some(inner) if inner.to_string() == eval_error.to_string()),
                "Eval error source mismatch: {source:?}"
            );
        } else {
            assert!(
                error.source().is_none(),
                "error {index} unexpectedly has a source"
            );
        }
    }
}

#[test]
fn defaults_and_polyline_helpers_are_stable() {
    let opts = TraceOpts::default();
    assert_eq!(opts.seed_grid, DEFAULT_TRACE_SEED_GRID);
    assert_eq!(opts.initial_step, DEFAULT_TRACE_INITIAL_STEP);
    assert_eq!(opts.min_step, DEFAULT_TRACE_MIN_STEP);
    assert_eq!(opts.max_step, DEFAULT_TRACE_MAX_STEP);
    assert_eq!(opts.max_steps, DEFAULT_TRACE_MAX_STEPS);
    assert_eq!(opts.max_corrections, DEFAULT_TRACE_MAX_CORRECTIONS);
    assert_eq!(opts.close_tolerance, DEFAULT_TRACE_CLOSE_TOLERANCE);
    assert_eq!(opts.max_turn, DEFAULT_TRACE_MAX_TURN);
    assert_eq!(opts.seed_grid, [24, 24]);
    assert_eq!(opts.max_steps, 100_000);

    let empty = Polyline {
        points: Vec::new(),
        arc_lengths: Vec::new(),
        closed: false,
    };
    assert_eq!(empty.total_length(), 0.0);

    let segment = Polyline {
        points: vec![[0.0, 0.0, 0.0], [3.0, 4.0, 0.0]],
        arc_lengths: vec![0.0, 5.0],
        closed: false,
    };
    assert_eq!(segment.total_length(), 5.0);

    let plane = Plane {
        axis: Axis::Y,
        offset: 0.5,
    };
    let rect = Rect2 {
        min: [-1.0, -1.0],
        max: [1.0, 1.0],
    };
    let uv = [0.25, -0.75];
    assert_eq!(plane_point(plane, uv), [0.25, 0.5, -0.75]);
    assert_eq!(plane_uv(plane, [0.25, 0.5, -0.75]), uv);
    assert_eq!(rect.min, [-1.0, -1.0]);
}
