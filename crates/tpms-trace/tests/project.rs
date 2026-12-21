// SPDX-License-Identifier: Apache-2.0

//! P1-06: Newton point projection tests, including the 10,000 random starts
//! acceptance run.

use std::error::Error;
use std::f64::consts::{FRAC_PI_2, PI};

use tpms_field::{Arena, Axis, EvalError, ExprError, Field, ParamId, Preset};
use tpms_trace::{
    DEFAULT_MAX_ITERATIONS, DEFAULT_MAX_STEP, DEFAULT_MIN_GRADIENT, ProjectError, ProjectOpts,
    Projected, SurfaceSpec, project,
};

fn field_for_preset(preset: Preset) -> Result<Field, ExprError> {
    let mut arena = Arena::new();
    let root = preset.build(&mut arena);
    Field::new(arena, root, Vec::new())
}

fn linear_field() -> Result<Field, ExprError> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    Field::new(arena, x, Vec::new())
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tolerance * scale,
        "{label}: actual {actual:?} expected {expected:?}"
    );
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        #[allow(clippy::cast_precision_loss)]
        let value = bits as f64;
        value / 9_007_199_254_740_992.0
    }

    fn point(&mut self, half_extent: f64) -> [f64; 3] {
        let mut point = [0.0; 3];
        for coordinate in &mut point {
            *coordinate = (self.unit() * 2.0 - 1.0) * half_extent;
        }
        point
    }
}

#[test]
fn linear_field_converges_in_one_step_and_starts_on_surface_need_none() -> Result<(), Box<dyn Error>>
{
    let field = linear_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 1.25,
        tol: 1e-12,
    };
    let opts = ProjectOpts::default();

    let projected = project(&spec, [0.0, 2.0, -3.0], &opts)?;
    assert_eq!(projected.iterations, 1);
    assert_close(projected.point[0], 1.25, 1e-15, "x");
    assert_eq!(projected.point[1], 2.0);
    assert_eq!(projected.point[2], -3.0);
    assert_eq!(projected.gradient_norm, 1.0);
    assert!(projected.residual <= 1e-15);
    assert!(projected.estimated_distance < spec.tol);

    let again = project(&spec, projected.point, &opts)?;
    assert_eq!(again.iterations, 0);
    assert_eq!(again.point[0].to_bits(), projected.point[0].to_bits());
    assert_eq!(again.residual, projected.residual);
    assert_eq!(again.estimated_distance, projected.estimated_distance);
    Ok(())
}

#[test]
fn preset_fields_converge_from_perturbed_surface_points() -> Result<(), Box<dyn Error>> {
    let cases = [
        (Preset::Gyroid, [0.0, 0.0, 0.0]),
        (Preset::SchwarzP, [FRAC_PI_2, FRAC_PI_2, FRAC_PI_2]),
        (Preset::SchwarzD, [0.0, 0.0, 0.0]),
        (Preset::Neovius, [FRAC_PI_2, FRAC_PI_2, FRAC_PI_2]),
    ];
    let opts = ProjectOpts::default();
    for (preset, anchor) in cases {
        let field = field_for_preset(preset)?;
        let spec = SurfaceSpec {
            field: &field,
            level: 0.0,
            tol: 1e-10,
        };
        let start = [anchor[0] + 0.06, anchor[1] - 0.04, anchor[2] + 0.05];
        let projected = project(&spec, start, &opts)?;
        assert!(
            projected.iterations <= opts.max_iterations,
            "{preset:?} used too many iterations"
        );
        assert!(projected.estimated_distance < spec.tol);
        assert!(
            projected
                .point
                .iter()
                .all(|coordinate| coordinate.is_finite())
        );

        let value = field.eval(projected.point)?;
        let gradient = field.grad(projected.point)?;
        let norm = gradient[0].hypot(gradient[1]).hypot(gradient[2]);
        let residual = (value - spec.level).abs();
        let distance = residual / norm;
        assert_close(projected.residual, residual, 1e-12, "residual");
        assert_close(projected.gradient_norm, norm, 1e-12, "gradient norm");
        assert_close(
            projected.estimated_distance,
            distance,
            1e-12,
            "estimated distance",
        );
        assert!(residual.is_finite());
        assert!(distance < spec.tol, "{preset:?} residual {distance:e}");
    }
    Ok(())
}

#[test]
fn parameterized_field_uses_stored_parameter_values() -> Result<(), Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.add(x, parameter);
    let field = Field::new(arena, root, vec![2.0])?;
    let spec = SurfaceSpec {
        field: &field,
        level: 3.0,
        tol: 1e-12,
    };
    let projected = project(&spec, [0.0, 0.0, 0.0], &ProjectOpts::default())?;
    assert_eq!(projected.iterations, 1);
    assert_close(projected.point[0], 1.0, 1e-15, "x");
    assert_eq!(projected.point[1], 0.0);
    assert_eq!(projected.point[2], 0.0);
    assert_eq!(projected.gradient_norm, 1.0);
    Ok(())
}

#[test]
fn gradient_below_minimum_is_reported() -> Result<(), Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let xx = arena.powi(x, 2);
    let yy = arena.powi(y, 2);
    let zz = arena.powi(z, 2);
    let sum_yz = arena.add(yy, zz);
    let root = arena.add(xx, sum_yz);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: 1.0,
        tol: 1e-12,
    };
    let result = project(&spec, [0.0, 0.0, 0.0], &ProjectOpts::default());
    assert!(matches!(
        result,
        Err(ProjectError::GradientTooSmall {
            iteration: 0,
            point: [0.0, 0.0, 0.0],
            gradient_norm: 0.0,
        })
    ));

    let field = linear_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-12,
    };
    let equal = ProjectOpts {
        min_gradient: 1.0,
        max_step: 10.0,
        ..ProjectOpts::default()
    };
    let projected = project(&spec, [1.0, 0.0, 0.0], &equal)?;
    assert_eq!(projected.iterations, 1);

    let just_above = ProjectOpts {
        min_gradient: 1.0 + 1e-9,
        ..equal
    };
    let result = project(&spec, [1.0, 0.0, 0.0], &just_above);
    assert!(matches!(
        result,
        Err(ProjectError::GradientTooSmall {
            iteration: 0,
            gradient_norm: 1.0,
            ..
        })
    ));
    Ok(())
}

#[test]
fn oversized_steps_return_runaway() -> Result<(), Box<dyn Error>> {
    let field = linear_field()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-12,
    };
    let opts = ProjectOpts::default();
    assert_eq!(opts.max_iterations, DEFAULT_MAX_ITERATIONS);
    assert_eq!(opts.min_gradient, DEFAULT_MIN_GRADIENT);
    assert_eq!(opts.max_step, DEFAULT_MAX_STEP);

    let result = project(&spec, [100.0, 0.0, 0.0], &opts);
    assert!(matches!(
        result,
        Err(ProjectError::Runaway {
            iteration: 0,
            point: [100.0, 0.0, 0.0],
            step_length,
            max_step,
        }) if (step_length - 100.0).abs() <= 1e-12
            && (max_step - DEFAULT_MAX_STEP).abs() <= 1e-15
    ));

    let bounded = ProjectOpts {
        max_step: 0.5,
        ..opts
    };
    let projected = project(&spec, [0.5, 0.0, 0.0], &bounded)?;
    assert_eq!(projected.iterations, 1);
    let result = project(&spec, [0.6, 0.0, 0.0], &bounded);
    assert!(matches!(
        result,
        Err(ProjectError::Runaway {
            iteration: 0,
            step_length,
            ..
        }) if (step_length - 0.6).abs() <= 1e-12
    ));
    Ok(())
}

#[test]
fn iteration_limit_is_reported() -> Result<(), Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.powi(x, 2);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: 1.0,
        tol: 1e-12,
    };
    let one_step = ProjectOpts {
        max_iterations: 1,
        ..ProjectOpts::default()
    };
    let result = project(&spec, [2.0, 0.0, 0.0], &one_step);
    assert!(matches!(
        result,
        Err(ProjectError::MaxIterations {
            iterations: 1,
            point,
            estimated_distance,
        }) if (point[0] - 1.25).abs() <= 1e-12
            && point[1] == 0.0
            && point[2] == 0.0
            && (estimated_distance - 0.225).abs() <= 1e-12
    ));

    let projected = project(&spec, [2.0, 0.0, 0.0], &ProjectOpts::default())?;
    assert!(projected.iterations > 1);
    assert!(projected.iterations <= DEFAULT_MAX_ITERATIONS);
    assert_close(projected.point[0], 1.0, 1e-10, "sqrt root");
    assert!(projected.estimated_distance < spec.tol);
    Ok(())
}

#[test]
fn invalid_configuration_and_start_are_rejected() -> Result<(), Box<dyn Error>> {
    let field = linear_field()?;
    let valid_spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-12,
    };
    let opts = ProjectOpts::default();

    for level in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let spec = SurfaceSpec {
            level,
            ..valid_spec
        };
        assert!(matches!(
            project(&spec, [0.0; 3], &opts),
            Err(ProjectError::InvalidLevel)
        ));
    }
    for tol in [0.0, -1e-3, f64::NAN, f64::INFINITY] {
        let spec = SurfaceSpec { tol, ..valid_spec };
        assert!(matches!(
            project(&spec, [0.0; 3], &opts),
            Err(ProjectError::InvalidTolerance)
        ));
    }
    let bad_iterations = ProjectOpts {
        max_iterations: 0,
        ..opts
    };
    assert!(matches!(
        project(&valid_spec, [0.0; 3], &bad_iterations),
        Err(ProjectError::InvalidMaxIterations)
    ));
    for min_gradient in [0.0, -1e-6, f64::NAN, f64::INFINITY] {
        let bad = ProjectOpts {
            min_gradient,
            ..opts
        };
        assert!(matches!(
            project(&valid_spec, [0.0; 3], &bad),
            Err(ProjectError::InvalidMinGradient)
        ));
    }
    for max_step in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let bad = ProjectOpts { max_step, ..opts };
        assert!(matches!(
            project(&valid_spec, [0.0; 3], &bad),
            Err(ProjectError::InvalidMaxStep)
        ));
    }
    for start in [
        [f64::NAN, 0.0, 0.0],
        [0.0, f64::INFINITY, 0.0],
        [0.0, 0.0, f64::NEG_INFINITY],
    ] {
        let result = project(&valid_spec, start, &opts);
        assert!(matches!(
            result,
            Err(ProjectError::InvalidStart { point })
                if point.into_iter().zip(start).all(|(actual, expected)| {
                    actual.to_bits() == expected.to_bits()
                })
        ));
    }
    Ok(())
}

#[test]
fn non_finite_values_and_evaluation_errors_fail_cleanly() -> Result<(), Box<dyn Error>> {
    // Field value overflows to infinity.
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.exp(x);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-12,
    };
    let result = project(&spec, [1000.0, 0.0, 0.0], &ProjectOpts::default());
    assert!(matches!(
        result,
        Err(ProjectError::NonFiniteField {
            iteration: 0,
            value,
        }) if value.is_infinite()
    ));

    // Finite field value and level whose difference overflows.
    let mut arena = Arena::new();
    let root = arena.constant(f64::MAX);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: -f64::MAX,
        tol: 1e-12,
    };
    let result = project(&spec, [0.0; 3], &ProjectOpts::default());
    assert!(matches!(
        result,
        Err(ProjectError::NonFiniteResidual {
            iteration: 0,
            residual,
        }) if residual.is_infinite()
    ));

    // Finite value but an infinite gradient component.
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.powi(x, 308);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-12,
    };
    let result = project(&spec, [10.0, 0.0, 0.0], &ProjectOpts::default());
    assert!(matches!(
        result,
        Err(ProjectError::NonFiniteGradient {
            iteration: 0,
            gradient: [gx, 0.0, 0.0],
        }) if gx.is_infinite()
    ));

    // Finite inputs whose Newton update overflows.
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let neg_x = arena.neg(x);
    let root = arena.add(neg_x, y);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: -f64::MAX,
        tol: 1e-12,
    };
    let opts = ProjectOpts {
        max_step: f64::MAX,
        ..ProjectOpts::default()
    };
    let start = [f64::MAX, f64::MAX, 0.0];
    let result = project(&spec, start, &opts);
    assert!(matches!(
        result,
        Err(ProjectError::NonFiniteIterate {
            iteration: 0,
            point,
        }) if point[0].is_infinite() && point[1].is_finite() && point[2] == 0.0
    ));

    // Missing parameter values surface as evaluation errors.
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.add(x, parameter);
    let field = Field::new(arena, root, Vec::new())?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-12,
    };
    assert!(matches!(
        project(&spec, [0.0; 3], &ProjectOpts::default()),
        Err(ProjectError::Eval(EvalError::UnknownParam(id))) if id == ParamId::new(0)
    ));
    Ok(())
}

#[test]
fn every_error_display_is_non_empty_and_eval_error_has_source() {
    let errors = [
        ProjectError::Eval(EvalError::UnknownParam(ParamId::new(0))),
        ProjectError::InvalidLevel,
        ProjectError::InvalidTolerance,
        ProjectError::InvalidMaxIterations,
        ProjectError::InvalidMinGradient,
        ProjectError::InvalidMaxStep,
        ProjectError::InvalidStart {
            point: [f64::NAN, 0.0, 0.0],
        },
        ProjectError::NonFiniteField {
            iteration: 2,
            value: f64::NAN,
        },
        ProjectError::NonFiniteResidual {
            iteration: 1,
            residual: f64::INFINITY,
        },
        ProjectError::NonFiniteGradient {
            iteration: 0,
            gradient: [f64::NAN, 0.0, 0.0],
        },
        ProjectError::GradientTooSmall {
            iteration: 0,
            point: [0.0; 3],
            gradient_norm: 0.0,
        },
        ProjectError::Runaway {
            iteration: 0,
            point: [100.0, 0.0, 0.0],
            step_length: 100.0,
            max_step: 1.0,
        },
        ProjectError::NonFiniteIterate {
            iteration: 3,
            point: [f64::INFINITY, 0.0, 0.0],
        },
        ProjectError::MaxIterations {
            iterations: 30,
            point: [1.0, 2.0, 3.0],
            estimated_distance: 0.1,
        },
    ];
    for error in &errors {
        assert!(!error.to_string().is_empty(), "{error:?}");
    }
    assert!(errors[0].source().is_some());
    assert!(errors[1].source().is_none());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RandomOutcome {
    Converged,
    GradientSmall,
    Runaway,
    MaxIterations,
    NonFinite,
}

fn classify_random_start(
    preset: Preset,
    level: f64,
    start: [f64; 3],
    spec: &SurfaceSpec<'_>,
    opts: &ProjectOpts,
) -> Result<RandomOutcome, Box<dyn Error>> {
    match project(spec, start, opts) {
        Ok(projected) => {
            assert!(
                projected
                    .point
                    .iter()
                    .all(|coordinate| coordinate.is_finite())
            );
            assert!(projected.iterations <= opts.max_iterations);
            assert!(projected.residual.is_finite() && projected.residual >= 0.0);
            assert!(projected.gradient_norm >= opts.min_gradient);
            assert!(projected.estimated_distance < spec.tol);
            let value = spec.field.eval(projected.point)?;
            let gradient = spec.field.grad(projected.point)?;
            let [gx, gy, gz] = gradient;
            let norm = gx.hypot(gy).hypot(gz);
            let residual = (value - level).abs();
            assert!(residual.is_finite());
            assert!(norm.is_finite() && norm >= opts.min_gradient);
            let distance = residual / norm;
            assert!(
                distance < spec.tol,
                "{preset:?} level {level} start {start:?} ended at distance {distance:e}"
            );
            assert_close(
                projected.estimated_distance,
                distance,
                1e-12,
                "random start estimated distance",
            );
            Ok(RandomOutcome::Converged)
        }
        Err(error) => match &error {
            ProjectError::GradientTooSmall {
                iteration,
                gradient_norm,
                ..
            } => {
                assert!(*iteration <= opts.max_iterations);
                assert!(*gradient_norm < opts.min_gradient);
                Ok(RandomOutcome::GradientSmall)
            }
            ProjectError::Runaway {
                iteration,
                step_length,
                max_step,
                ..
            } => {
                assert!(*iteration <= opts.max_iterations);
                assert!(*step_length > *max_step);
                Ok(RandomOutcome::Runaway)
            }
            ProjectError::MaxIterations {
                iterations,
                estimated_distance,
                ..
            } => {
                assert_eq!(*iterations, opts.max_iterations);
                assert!(*estimated_distance >= spec.tol);
                Ok(RandomOutcome::MaxIterations)
            }
            ProjectError::NonFiniteField { .. }
            | ProjectError::NonFiniteResidual { .. }
            | ProjectError::NonFiniteGradient { .. }
            | ProjectError::NonFiniteIterate { .. } => Ok(RandomOutcome::NonFinite),
            ProjectError::Eval(_)
            | ProjectError::InvalidLevel
            | ProjectError::InvalidTolerance
            | ProjectError::InvalidMaxIterations
            | ProjectError::InvalidMinGradient
            | ProjectError::InvalidMaxStep
            | ProjectError::InvalidStart { .. } => Err(format!(
                "valid random start {start:?} on {preset:?} level {level} returned \
                 non-runtime error {error:?}"
            )
            .into()),
        },
    }
}

#[test]
fn ten_thousand_random_starts_converge_or_fail_cleanly() -> Result<(), Box<dyn Error>> {
    let fields = [
        field_for_preset(Preset::Gyroid)?,
        field_for_preset(Preset::SchwarzP)?,
        field_for_preset(Preset::SchwarzD)?,
        field_for_preset(Preset::Neovius)?,
    ];
    let presets = [
        Preset::Gyroid,
        Preset::SchwarzP,
        Preset::SchwarzD,
        Preset::Neovius,
    ];
    let levels = [0.0, 0.25, -0.25];
    let opts = ProjectOpts::default();
    let mut rng = SplitMix64::new(0x5eed_0006);
    let (mut converged, mut gradient_small, mut runaway) = (0usize, 0usize, 0usize);
    let (mut max_iterations, mut non_finite) = (0usize, 0usize);

    for index in 0..10_000 {
        let slot = index % fields.len();
        let level = levels[(index / fields.len()) % levels.len()];
        let (Some(field), Some(preset)) = (fields.get(slot), presets.get(slot)) else {
            panic!("slot {slot} must be in range");
        };
        assert!(field.eval([0.0, 0.0, 0.0])?.is_finite());
        let spec = SurfaceSpec {
            field,
            level,
            tol: 1e-10,
        };
        let start = rng.point(PI);
        match classify_random_start(*preset, level, start, &spec, &opts)? {
            RandomOutcome::Converged => converged += 1,
            RandomOutcome::GradientSmall => gradient_small += 1,
            RandomOutcome::Runaway => runaway += 1,
            RandomOutcome::MaxIterations => max_iterations += 1,
            RandomOutcome::NonFinite => non_finite += 1,
        }
    }

    let failures = gradient_small + runaway + max_iterations + non_finite;
    assert_eq!(converged + failures, 10_000);
    assert!(converged > 0);
    assert!(failures > 0);
    println!(
        "random starts: converged={converged} gradient_small={gradient_small} \
         runaway={runaway} max_iterations={max_iterations} non_finite={non_finite}"
    );
    Ok(())
}

#[test]
fn projected_type_is_copy_and_debug() {
    let projected = Projected {
        point: [1.0, 2.0, 3.0],
        iterations: 4,
        residual: 0.0,
        gradient_norm: 1.0,
        estimated_distance: 0.0,
    };
    let copied = projected;
    assert_eq!(projected, copied);
    assert!(format!("{copied:?}").contains("Projected"));
}
