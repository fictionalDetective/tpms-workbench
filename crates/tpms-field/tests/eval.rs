// SPDX-License-Identifier: Apache-2.0

//! P1-01: scalar and batched evaluator tests.

use tpms_field::{Arena, Axis, BatchedEvaluator, EvalError, ExprId, ParamId, ScalarEvaluator};

fn build_gyroid(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let sin_x = arena.sin(x);
    let cos_y = arena.cos(y);
    let term_x = arena.mul(sin_x, cos_y);
    let sin_y = arena.sin(y);
    let cos_z = arena.cos(z);
    let term_y = arena.mul(sin_y, cos_z);
    let sin_z = arena.sin(z);
    let cos_x = arena.cos(x);
    let term_z = arena.mul(sin_z, cos_x);
    let sum_xy = arena.add(term_x, term_y);
    arena.add(sum_xy, term_z)
}

fn gyroid_reference(p: [f64; 3]) -> f64 {
    p[0].sin() * p[1].cos() + p[1].sin() * p[2].cos() + p[2].sin() * p[0].cos()
}

fn assert_close(actual: f64, expected: f64) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= 1e-12 * scale,
        "actual {actual:?} expected {expected:?}"
    );
}

struct Lcg(u32);

impl Lcg {
    fn next_unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 8) / f64::from(1_u32 << 24)
    }

    fn next_point(&mut self, span: f64) -> [f64; 3] {
        [
            (self.next_unit() * 2.0 - 1.0) * span,
            (self.next_unit() * 2.0 - 1.0) * span,
            (self.next_unit() * 2.0 - 1.0) * span,
        ]
    }
}

#[test]
fn gyroid_scalar_values_match_direct_formula() {
    let mut arena = Arena::new();
    let root = build_gyroid(&mut arena);
    let mut evaluator = ScalarEvaluator::new();

    let pi = std::f64::consts::PI;
    let special = [
        ([0.0, 0.0, 0.0], 0.0),
        ([pi / 2.0, 0.0, 0.0], 1.0),
        ([pi / 2.0, pi / 2.0, 0.0], 1.0),
        ([pi / 2.0, pi / 2.0, pi / 2.0], 0.0),
        ([pi, 0.0, pi / 2.0], -1.0),
    ];
    for (point, expected) in special {
        let got = evaluator.eval(&arena, root, point, &[]).unwrap_or(f64::NAN);
        assert_close(got, expected);
    }

    let mut rng = Lcg(0x5eed_0001);
    for _ in 0..200 {
        let point = rng.next_point(8.0);
        let got = evaluator.eval(&arena, root, point, &[]).unwrap_or(f64::NAN);
        let expected = gyroid_reference(point);
        assert_close(got, expected);
    }
}

#[test]
fn arithmetic_operators_match_f64_semantics() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let mut ev = ScalarEvaluator::new();
    let point = [3.0, 4.0, 5.0];

    let neg = arena.neg(x);
    assert_close(ev.eval(&arena, neg, point, &[]).unwrap_or(f64::NAN), -3.0);

    let square = arena.powi(x, 2);
    assert_close(ev.eval(&arena, square, point, &[]).unwrap_or(f64::NAN), 9.0);
    let cube = arena.powi(x, 3);
    assert_close(ev.eval(&arena, cube, point, &[]).unwrap_or(f64::NAN), 27.0);
    let zero_power = arena.powi(x, 0);
    assert_close(
        ev.eval(&arena, zero_power, point, &[]).unwrap_or(f64::NAN),
        1.0,
    );
    let inverse_square = arena.powi(x, -2);
    assert_close(
        ev.eval(&arena, inverse_square, point, &[])
            .unwrap_or(f64::NAN),
        1.0 / 9.0,
    );

    let product = arena.mul(x, y);
    assert_close(
        ev.eval(&arena, product, point, &[]).unwrap_or(f64::NAN),
        12.0,
    );
    let sum = arena.add(product, z);
    assert_close(ev.eval(&arena, sum, point, &[]).unwrap_or(f64::NAN), 17.0);
    let neg_product = arena.neg(product);
    let cancel = arena.add(square, neg_product);
    let nested = arena.neg(cancel);
    assert_close(ev.eval(&arena, nested, point, &[]).unwrap_or(f64::NAN), 3.0);
}

#[test]
fn transcendental_and_comparison_operators_match_f64_semantics() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let mut ev = ScalarEvaluator::new();
    let point: [f64; 3] = [-1.25, 2.5, 0.0];

    let sin_x = arena.sin(x);
    let cos_x = arena.cos(x);
    let exp_x = arena.exp(x);
    let abs_x = arena.abs(x);
    let abs_y = arena.abs(y);
    let min_xy = arena.min(x, y);
    let max_xy = arena.max(x, y);
    for (root, expected) in [
        (sin_x, point[0].sin()),
        (cos_x, point[0].cos()),
        (exp_x, point[0].exp()),
        (abs_x, point[0].abs()),
        (abs_y, point[1].abs()),
        (min_xy, point[0].min(point[1])),
        (max_xy, point[0].max(point[1])),
    ] {
        let got = ev.eval(&arena, root, point, &[]).unwrap_or(f64::NAN);
        assert_close(got, expected);
    }
    let negative = arena.neg(x);
    let abs_negative = arena.abs(negative);
    assert_close(
        ev.eval(&arena, abs_negative, point, &[])
            .unwrap_or(f64::NAN),
        1.25,
    );
}

#[test]
fn sign_returns_zero_at_zero_and_pm_one_elsewhere() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.sign(x);
    let mut ev = ScalarEvaluator::new();
    for (value, expected) in [
        (-2.5, -1.0),
        (-0.0, 0.0),
        (0.0, 0.0),
        (0.25, 1.0),
        (3.0, 1.0),
    ] {
        let got = ev
            .eval(&arena, root, [value, 0.0, 0.0], &[])
            .unwrap_or(f64::NAN);
        assert_close(got, expected);
    }
    let nan = ev
        .eval(&arena, root, [f64::NAN, 0.0, 0.0], &[])
        .unwrap_or(f64::NAN);
    assert!(nan.is_nan());
}

#[test]
fn parameters_are_read_from_the_supplied_table() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let p0 = arena.param(ParamId::new(0));
    let p1 = arena.param(ParamId::new(1));
    let p0_x = arena.mul(p0, x);
    let root = arena.add(p0_x, p1);
    let mut ev = ScalarEvaluator::new();

    let got = ev
        .eval(&arena, root, [4.0, 0.0, 0.0], &[2.0, -3.0])
        .unwrap_or(f64::NAN);
    assert_close(got, 5.0);
    let got_extra = ev
        .eval(&arena, root, [4.0, 0.0, 0.0], &[2.0, -3.0, 99.0])
        .unwrap_or(f64::NAN);
    assert_close(got_extra, 5.0);

    assert_eq!(
        ev.eval(&arena, root, [4.0, 0.0, 0.0], &[2.0]),
        Err(EvalError::UnknownParam(ParamId::new(1)))
    );
    assert_eq!(
        ev.eval(&arena, root, [4.0, 0.0, 0.0], &[]),
        Err(EvalError::UnknownParam(ParamId::new(0)))
    );
}

#[test]
fn nodes_after_the_root_are_not_evaluated() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.sin(x);
    let _later = arena.param(ParamId::new(7));
    let mut ev = ScalarEvaluator::new();
    let got = ev
        .eval(&arena, root, [0.5, 0.0, 0.0], &[])
        .unwrap_or(f64::NAN);
    assert_close(got, 0.5_f64.sin());
}

#[test]
fn invalid_roots_return_unknown_expr_without_panicking() {
    let mut source = Arena::new();
    let small = source.var(Axis::X);
    let y_axis = source.var(Axis::Y);
    let big = source.add(small, y_axis);
    assert_eq!(small.index(), 0);
    assert_eq!(big.index(), 2);

    let empty = Arena::new();
    let mut ev = ScalarEvaluator::new();
    assert_eq!(
        ev.eval(&empty, small, [0.0; 3], &[]),
        Err(EvalError::UnknownExpr(small))
    );
    assert_eq!(
        ev.eval(&source, big, [1.0, 0.0, 0.0], &[]),
        Ok(1.0),
        "same-arena root still works"
    );
    let mut one_node = Arena::new();
    let _only = one_node.var(Axis::Z);
    assert_eq!(
        ev.eval(&one_node, big, [0.0; 3], &[]),
        Err(EvalError::UnknownExpr(big))
    );
}

#[test]
fn scalar_evaluator_is_reusable_across_roots_and_arenas() {
    let mut first = Arena::new();
    let gyroid = build_gyroid(&mut first);
    let x_axis = first.var(Axis::X);
    let mut second = Arena::new();
    let y_axis = second.var(Axis::Y);
    let neg_y = second.neg(y_axis);
    let exp_y = second.exp(neg_y);
    let mut ev = ScalarEvaluator::new();

    let gyroid_value = ev.eval(&first, gyroid, [1.0, 2.0, 3.0], &[]);
    let exp_value = ev.eval(&second, exp_y, [0.0, 0.5, 0.0], &[]);
    let x_value = ev.eval(&first, x_axis, [1.0, 2.0, 3.0], &[]);
    let gyroid_again = ScalarEvaluator::new().eval(&first, gyroid, [1.0, 2.0, 3.0], &[]);
    assert_eq!(
        gyroid_value.map(f64::to_bits),
        gyroid_again.map(f64::to_bits)
    );
    assert_close(exp_value.unwrap_or(f64::NAN), (-0.5_f64).exp());
    assert_eq!(x_value, Ok(1.0));
}

#[test]
fn batched_evaluator_matches_scalar_bit_for_bit() {
    let mut arena = Arena::new();
    let root = build_gyroid(&mut arena);
    let mut rng = Lcg(0x5eed_0002);
    let mut points: Vec<[f64; 3]> = (0..300).map(|_| rng.next_point(6.0)).collect();
    points.push([0.0, 0.0, 0.0]);
    points.push([1e300, -1e300, 0.0]);

    let mut scalar = ScalarEvaluator::new();
    let expected: Vec<u64> = points
        .iter()
        .map(|&point| {
            scalar
                .eval(&arena, root, point, &[])
                .unwrap_or(f64::NAN)
                .to_bits()
        })
        .collect();

    let mut batched = BatchedEvaluator::new();
    let mut out = vec![f64::NAN; points.len()];
    assert_eq!(batched.eval(&arena, root, &points, &[], &mut out), Ok(()));
    let got: Vec<u64> = out.iter().map(|v| v.to_bits()).collect();
    assert_eq!(got, expected);

    let mut again = vec![0.0; points.len()];
    assert_eq!(batched.eval(&arena, root, &points, &[], &mut again), Ok(()));
    let again_bits: Vec<u64> = again.iter().map(|v| v.to_bits()).collect();
    assert_eq!(again_bits, expected);
}

#[test]
fn batched_evaluator_handles_parameters_and_errors() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let p0 = arena.param(ParamId::new(0));
    let square = arena.powi(x, 2);
    let root = arena.add(square, p0);
    let points = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [-3.0, 0.0, 0.0]];
    let mut out = [0.0; 3];
    let mut batched = BatchedEvaluator::new();

    assert_eq!(
        batched.eval(&arena, root, &points, &[10.0], &mut out),
        Ok(())
    );
    let expected = [11.0, 14.0, 19.0];
    for (got, want) in out.iter().zip(expected) {
        assert_close(*got, want);
    }

    let mut mismatched = [0.0; 2];
    assert_eq!(
        batched.eval(&arena, root, &points, &[10.0], &mut mismatched),
        Err(EvalError::OutputLength {
            expected: 3,
            actual: 2
        })
    );
    assert_eq!(
        batched.eval(&arena, root, &points, &[], &mut out),
        Err(EvalError::UnknownParam(ParamId::new(0)))
    );

    let mut empty_batch = BatchedEvaluator::new();
    assert_eq!(empty_batch.eval(&arena, root, &[], &[], &mut []), Ok(()));
}

#[test]
fn batched_evaluator_rejects_roots_outside_the_arena() {
    let mut source = Arena::new();
    let root = source.var(Axis::X);
    let empty = Arena::new();
    let points = [[1.0, 2.0, 3.0]];
    let mut out = [0.0; 1];
    let mut batched = BatchedEvaluator::new();
    assert_eq!(
        batched.eval(&empty, root, &points, &[], &mut out),
        Err(EvalError::UnknownExpr(root))
    );
}

#[test]
fn deep_expression_chain_evaluates_iteratively() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let mut acc = x;
    for _ in 0..5000 {
        acc = arena.add(acc, x);
    }
    let mut ev = ScalarEvaluator::new();
    let got = ev
        .eval(&arena, acc, [1.5, 0.0, 0.0], &[])
        .unwrap_or(f64::NAN);
    assert_close(got, 1.5 * 5001.0);

    let mut batched = BatchedEvaluator::new();
    let mut out = [0.0];
    assert_eq!(
        batched.eval(&arena, acc, &[[1.5, 0.0, 0.0]], &[], &mut out),
        Ok(())
    );
    assert_eq!(out[0].to_bits(), got.to_bits());
}

#[test]
fn evaluation_is_bitwise_deterministic() {
    let mut arena = Arena::new();
    let root = build_gyroid(&mut arena);
    let point = [0.7, -1.3, 2.1];
    let mut first = ScalarEvaluator::new();
    let one = first.eval(&arena, root, point, &[]).unwrap_or(f64::NAN);
    let mut second = ScalarEvaluator::new();
    for _ in 0..10 {
        let value = second.eval(&arena, root, point, &[]).unwrap_or(f64::NAN);
        assert_eq!(value.to_bits(), one.to_bits());
    }
}
