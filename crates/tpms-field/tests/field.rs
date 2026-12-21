// SPDX-License-Identifier: Apache-2.0

//! P1-06: minimal owned field view tests for projection.

use tpms_field::{Arena, Axis, EvalError, ExprError, Field, ParamId, Preset, ScalarEvaluator};

#[test]
fn field_evaluates_and_differentiates_gyroid_like_the_arena() {
    let mut arena = Arena::new();
    let root = Preset::Gyroid.build(&mut arena);
    let field = match Field::new(arena, root, Vec::new()) {
        Ok(field) => field,
        Err(error) => panic!("gyroid field should build: {error}"),
    };
    let point = [0.7, -1.3, 2.1];

    assert_eq!(field.root().index(), root.index());
    assert!(field.arena().node(field.root()).is_some());
    assert_eq!(field.params(), []);
    for gradient_root in field.gradient_roots() {
        assert!(field.arena().node(gradient_root).is_some());
    }

    let value = match field.eval(point) {
        Ok(value) => value,
        Err(error) => panic!("gyroid eval should succeed: {error}"),
    };
    let expected = point[0].sin() * point[1].cos()
        + point[1].sin() * point[2].cos()
        + point[2].sin() * point[0].cos();
    assert!((value - expected).abs() <= 1e-12);

    let gradient = match field.grad(point) {
        Ok(gradient) => gradient,
        Err(error) => panic!("gyroid grad should succeed: {error}"),
    };
    let origin_gradient = match field.grad([0.0, 0.0, 0.0]) {
        Ok(gradient) => gradient,
        Err(error) => panic!("gyroid grad at origin should succeed: {error}"),
    };
    for (actual, expected) in origin_gradient.into_iter().zip([1.0, 1.0, 1.0]) {
        assert!((actual - expected).abs() <= 1e-12);
    }

    let mut evaluator = ScalarEvaluator::new();
    for probe in [[0.0, 0.0, 0.0], point, [2.5, -0.2, 0.4]] {
        let reused_value = match field.eval_with(&mut evaluator, probe) {
            Ok(value) => value,
            Err(error) => panic!("reused eval should succeed: {error}"),
        };
        let fresh_value = match field.eval(probe) {
            Ok(value) => value,
            Err(error) => panic!("fresh eval should succeed: {error}"),
        };
        assert_eq!(reused_value.to_bits(), fresh_value.to_bits());

        let reused_gradient = match field.grad_with(&mut evaluator, probe) {
            Ok(gradient) => gradient,
            Err(error) => panic!("reused grad should succeed: {error}"),
        };
        let fresh_gradient = match field.grad(probe) {
            Ok(gradient) => gradient,
            Err(error) => panic!("fresh grad should succeed: {error}"),
        };
        for axis in 0..3 {
            assert_eq!(
                reused_gradient[axis].to_bits(),
                fresh_gradient[axis].to_bits()
            );
        }
    }

    assert_eq!(gradient.len(), 3);
}

#[test]
fn field_uses_parameters_and_reports_missing_values() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.add(x, parameter);
    let field = match Field::new(arena, root, vec![2.5]) {
        Ok(field) => field,
        Err(error) => panic!("parameterized field should build: {error}"),
    };
    assert_eq!(field.params(), &[2.5]);

    let value = match field.eval([1.0, 2.0, 3.0]) {
        Ok(value) => value,
        Err(error) => panic!("parameterized eval should succeed: {error}"),
    };
    assert!((value - 3.5).abs() <= 1e-15);
    let gradient = match field.grad([1.0, 2.0, 3.0]) {
        Ok(gradient) => gradient,
        Err(error) => panic!("parameterized grad should succeed: {error}"),
    };
    assert_eq!(gradient, [1.0, 0.0, 0.0]);

    let mut missing_arena = Arena::new();
    let x = missing_arena.var(Axis::X);
    let parameter = missing_arena.param(ParamId::new(0));
    let root = missing_arena.add(x, parameter);
    let missing = match Field::new(missing_arena, root, Vec::new()) {
        Ok(field) => field,
        Err(error) => panic!("field without values should still build: {error}"),
    };
    assert_eq!(
        missing.eval([1.0, 2.0, 3.0]),
        Err(EvalError::UnknownParam(ParamId::new(0)))
    );
    assert_eq!(
        missing.grad([1.0, 2.0, 3.0]),
        Err(EvalError::UnknownParam(ParamId::new(0)))
    );
}

#[test]
fn field_rejects_unknown_roots_and_minimum_power_exponents() {
    let mut donor = Arena::new();
    let _donor_x = donor.var(Axis::X);
    let foreign = donor.constant(1.0);
    assert_eq!(foreign.index(), 1);
    assert!(matches!(
        Field::new(Arena::new(), foreign, Vec::new()),
        Err(ExprError::UnknownExpr(id)) if id == foreign
    ));

    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.powi(x, i32::MIN);
    assert!(matches!(
        Field::new(arena, root, Vec::new()),
        Err(ExprError::ExponentOutOfRange(exponent)) if exponent == i32::MIN
    ));
}
