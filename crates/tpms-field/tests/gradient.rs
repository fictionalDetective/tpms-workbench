// SPDX-License-Identifier: Apache-2.0

//! P1-02: symbolic differentiation and simplification tests.

use tpms_field::{Arena, Axis, ExprError, ExprId, ScalarEvaluator};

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

fn build_schwarz_p(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let cos_x = arena.cos(x);
    let cos_y = arena.cos(y);
    let cos_z = arena.cos(z);
    let sum_xy = arena.add(cos_x, cos_y);
    arena.add(sum_xy, cos_z)
}

fn build_schwarz_d(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let sin_x = arena.sin(x);
    let cos_x = arena.cos(x);
    let sin_y = arena.sin(y);
    let cos_y = arena.cos(y);
    let sin_z = arena.sin(z);
    let cos_z = arena.cos(z);
    let first_xy = arena.mul(sin_x, sin_y);
    let term_1 = arena.mul(first_xy, sin_z);
    let second_xy = arena.mul(sin_x, cos_y);
    let term_2 = arena.mul(second_xy, cos_z);
    let third_xy = arena.mul(cos_x, sin_y);
    let term_3 = arena.mul(third_xy, cos_z);
    let fourth_xy = arena.mul(cos_x, cos_y);
    let term_4 = arena.mul(fourth_xy, sin_z);
    let sum_12 = arena.add(term_1, term_2);
    let sum_34 = arena.add(term_3, term_4);
    arena.add(sum_12, sum_34)
}

fn build_neovius(arena: &mut Arena) -> ExprId {
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let z = arena.var(Axis::Z);
    let cos_x = arena.cos(x);
    let cos_y = arena.cos(y);
    let cos_z = arena.cos(z);
    let sum_xy = arena.add(cos_x, cos_y);
    let sum = arena.add(sum_xy, cos_z);
    let three = arena.constant(3.0);
    let scaled_sum = arena.mul(three, sum);
    let product_xy = arena.mul(cos_x, cos_y);
    let product = arena.mul(product_xy, cos_z);
    let four = arena.constant(4.0);
    let scaled_product = arena.mul(four, product);
    arena.add(scaled_sum, scaled_product)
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

fn assert_close(actual: f64, expected: f64) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= 1e-12 * scale,
        "actual {actual:?} expected {expected:?}"
    );
}

fn field_at(arena: &Arena, root: ExprId, point: [f64; 3]) -> f64 {
    let mut evaluator = ScalarEvaluator::new();
    evaluator.eval(arena, root, point, &[]).unwrap_or(f64::NAN)
}

fn gradient_at(arena: &mut Arena, root: ExprId, point: [f64; 3]) -> [f64; 3] {
    let Ok(roots) = arena.gradient_roots(root) else {
        panic!("gradient construction failed");
    };
    let mut evaluator = ScalarEvaluator::new();
    roots.map(|id| evaluator.eval(arena, id, point, &[]).unwrap_or(f64::NAN))
}

#[test]
fn gradient_matches_finite_differences_for_every_preset() {
    let presets = [
        ("gyroid", build_gyroid as fn(&mut Arena) -> ExprId),
        ("schwarz_p", build_schwarz_p as fn(&mut Arena) -> ExprId),
        ("schwarz_d", build_schwarz_d as fn(&mut Arena) -> ExprId),
        ("neovius", build_neovius as fn(&mut Arena) -> ExprId),
    ];
    for (name, build) in presets {
        let mut arena = Arena::new();
        let root = build(&mut arena);
        let Ok(roots) = arena.gradient_roots(root) else {
            panic!("{name}: gradient construction failed");
        };
        let mut evaluator = ScalarEvaluator::new();
        let mut rng = Lcg(0x5eed_0102);
        let step = 1e-6;
        let pi = std::f64::consts::PI;
        for _ in 0..1000 {
            let point = rng.next_point(pi);
            for (axis, grad_root) in roots.iter().enumerate() {
                let analytic = evaluator
                    .eval(&arena, *grad_root, point, &[])
                    .unwrap_or(f64::NAN);
                let mut plus = point;
                plus[axis] += step;
                let mut minus = point;
                minus[axis] -= step;
                let f_plus = evaluator.eval(&arena, root, plus, &[]).unwrap_or(f64::NAN);
                let f_minus = evaluator.eval(&arena, root, minus, &[]).unwrap_or(f64::NAN);
                let numeric = (f_plus - f_minus) / (2.0 * step);
                let tolerance = 1e-5 * (1.0 + numeric.abs());
                assert!(
                    (analytic - numeric).abs() <= tolerance,
                    "{name}: axis {axis} at {point:?}: analytic {analytic:?} numeric {numeric:?}"
                );
            }
        }
    }
}

#[test]
fn differentiation_rules_match_known_derivatives() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let product = arena.mul(x, y);
    let grad = gradient_at(&mut arena, product, [2.0, 3.0, 0.0]);
    assert_close(grad[0], 3.0);
    assert_close(grad[1], 2.0);
    assert_close(grad[2], 0.0);

    let cube = arena.powi(x, 3);
    let grad = gradient_at(&mut arena, cube, [2.0, 0.0, 0.0]);
    assert_close(grad[0], 12.0);

    let sine = arena.sin(x);
    let grad = gradient_at(&mut arena, sine, [2.0, 0.0, 0.0]);
    assert_close(grad[0], 2.0_f64.cos());

    let cosine = arena.cos(x);
    let grad = gradient_at(&mut arena, cosine, [2.0, 0.0, 0.0]);
    assert_close(grad[0], -2.0_f64.sin());

    let exponential = arena.exp(x);
    let grad = gradient_at(&mut arena, exponential, [2.0, 0.0, 0.0]);
    assert_close(grad[0], 2.0_f64.exp());

    let parameter = arena.param(tpms_field::ParamId::new(0));
    let grad = gradient_at(&mut arena, parameter, [2.0, 0.0, 0.0]);
    assert_close(grad[0], 0.0);
    assert_close(grad[1], 0.0);
    assert_close(grad[2], 0.0);

    let constant = arena.constant(7.0);
    let grad = gradient_at(&mut arena, constant, [2.0, 0.0, 0.0]);
    assert_close(grad[0], 0.0);
}

#[test]
fn subgradients_are_defined_at_abs_min_max_and_sign_kinks() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);

    let absolute = arena.abs(x);
    let grad = gradient_at(&mut arena, absolute, [-2.0, 0.0, 0.0]);
    assert_close(grad[0], -1.0);
    let grad = gradient_at(&mut arena, absolute, [2.0, 0.0, 0.0]);
    assert_close(grad[0], 1.0);
    let grad = gradient_at(&mut arena, absolute, [0.0, 0.0, 0.0]);
    assert_close(grad[0], 0.0);

    let minimum = arena.min(x, y);
    let grad = gradient_at(&mut arena, minimum, [1.0, 2.0, 0.0]);
    assert_close(grad[0], 1.0);
    assert_close(grad[1], 0.0);
    let grad = gradient_at(&mut arena, minimum, [3.0, 2.0, 0.0]);
    assert_close(grad[0], 0.0);
    assert_close(grad[1], 1.0);
    let grad = gradient_at(&mut arena, minimum, [2.0, 2.0, 0.0]);
    assert_close(grad[0], 0.5);
    assert_close(grad[1], 0.5);

    let maximum = arena.max(x, y);
    let grad = gradient_at(&mut arena, maximum, [1.0, 2.0, 0.0]);
    assert_close(grad[0], 0.0);
    assert_close(grad[1], 1.0);
    let grad = gradient_at(&mut arena, maximum, [3.0, 2.0, 0.0]);
    assert_close(grad[0], 1.0);
    assert_close(grad[1], 0.0);
    let grad = gradient_at(&mut arena, maximum, [2.0, 2.0, 0.0]);
    assert_close(grad[0], 0.5);
    assert_close(grad[1], 0.5);

    let sign = arena.sign(x);
    let grad = gradient_at(&mut arena, sign, [0.0, 0.0, 0.0]);
    assert_close(grad[0], 0.0);
    let grad = gradient_at(&mut arena, sign, [-2.0, 0.0, 0.0]);
    assert_close(grad[0], 0.0);
}

#[test]
fn simplify_applies_the_documented_identities() {
    let mut arena = Arena::new();
    let zero = arena.constant(0.0);
    let one = arena.constant(1.0);
    let two = arena.constant(2.0);
    let three = arena.constant(3.0);
    let negative_two = arena.constant(-2.0);
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);

    let expr = arena.add(zero, x);
    assert_eq!(arena.simplify(expr), Ok(x));
    let expr = arena.add(x, zero);
    assert_eq!(arena.simplify(expr), Ok(x));
    let expr = arena.mul(one, x);
    assert_eq!(arena.simplify(expr), Ok(x));
    let expr = arena.mul(x, one);
    assert_eq!(arena.simplify(expr), Ok(x));
    let expr = arena.mul(zero, x);
    assert_eq!(arena.simplify(expr), Ok(zero));
    let expr = arena.mul(x, zero);
    assert_eq!(arena.simplify(expr), Ok(zero));

    let neg_x = arena.neg(x);
    let expr = arena.neg(neg_x);
    assert_eq!(arena.simplify(expr), Ok(x));

    let expr = arena.add(two, three);
    assert_eq!(arena.simplify(expr), Ok(arena.constant(5.0)));
    let expr = arena.mul(two, three);
    assert_eq!(arena.simplify(expr), Ok(arena.constant(6.0)));

    let expr = arena.powi(x, 0);
    assert_eq!(arena.simplify(expr), Ok(one));
    let expr = arena.powi(x, 1);
    assert_eq!(arena.simplify(expr), Ok(x));
    let expr = arena.powi(x, 3);
    let simplified = arena.simplify(expr);
    assert!(simplified.is_ok(), "non-constant power stays symbolic");

    let expr = arena.min(x, x);
    assert_eq!(arena.simplify(expr), Ok(x));
    let expr = arena.max(x, x);
    assert_eq!(arena.simplify(expr), Ok(x));

    let expr = arena.sin(zero);
    assert_eq!(arena.simplify(expr), Ok(zero));
    let expr = arena.abs(negative_two);
    assert_eq!(arena.simplify(expr), Ok(two));
    let expr = arena.sign(negative_two);
    assert_eq!(arena.simplify(expr), Ok(arena.constant(-1.0)));
    let expr = arena.sign(zero);
    assert_eq!(arena.simplify(expr), Ok(zero));
    let expr = arena.exp(zero);
    assert_eq!(arena.simplify(expr), Ok(one));

    let expr = arena.sin(x);
    assert_eq!(arena.simplify(expr), Ok(expr));
    let expr = arena.add(x, y);
    assert_eq!(arena.simplify(expr), Ok(expr));
}

#[test]
fn simplify_preserves_evaluation_and_is_idempotent() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let y = arena.var(Axis::Y);
    let zero = arena.constant(0.0);
    let product = arena.mul(x, y);
    let expr = arena.add(zero, product);
    let before = field_at(&arena, expr, [3.0, 4.0, 0.0]);
    let Ok(simplified) = arena.simplify(expr) else {
        panic!("simplify failed");
    };
    let after = field_at(&arena, simplified, [3.0, 4.0, 0.0]);
    assert_eq!(after.to_bits(), before.to_bits());
    assert_eq!(arena.simplify(simplified), Ok(simplified));
}

#[test]
fn differentiating_powi_with_the_smallest_exponent_is_an_error_not_a_panic() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let root = arena.powi(x, i32::MIN);
    assert_eq!(
        arena.differentiate(root, Axis::X),
        Err(ExprError::ExponentOutOfRange(i32::MIN))
    );
}

#[test]
fn invalid_roots_are_reported_for_gradient_and_simplify() {
    let mut source = Arena::new();
    let root = source.var(Axis::X);
    let empty = Arena::new();
    let mut arena = empty;
    assert_eq!(
        arena.differentiate(root, Axis::X),
        Err(ExprError::UnknownExpr(root))
    );
    assert_eq!(arena.simplify(root), Err(ExprError::UnknownExpr(root)));
    assert_eq!(
        arena.gradient_roots(root),
        Err(ExprError::UnknownExpr(root))
    );
}

#[test]
fn gradients_are_hash_consed_and_deterministic() {
    let mut arena = Arena::new();
    let root = build_gyroid(&mut arena);
    let Ok(dx) = arena.differentiate(root, Axis::X) else {
        panic!("dx failed");
    };
    let Ok(dy) = arena.differentiate(root, Axis::Y) else {
        panic!("dy failed");
    };
    let Ok(dz) = arena.differentiate(root, Axis::Z) else {
        panic!("dz failed");
    };
    assert_eq!(arena.gradient_roots(root), Ok([dx, dy, dz]));

    let length = arena.len();
    let dx_again = arena.differentiate(root, Axis::X);
    assert_eq!(dx_again, Ok(dx));
    assert_eq!(arena.len(), length, "second differentiation adds no nodes");

    let point = [0.4, -0.7, 1.1];
    let first = gradient_at(&mut arena, root, point);
    let second = gradient_at(&mut arena, root, point);
    assert_eq!(first.map(f64::to_bits), second.map(f64::to_bits));
}

#[test]
fn gradient_of_a_deep_chain_is_iterative_and_folds_to_a_constant() {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let mut acc = x;
    for _ in 0..2000 {
        acc = arena.add(acc, x);
    }
    let Ok(dx) = arena.differentiate(acc, Axis::X) else {
        panic!("deep gradient failed");
    };
    let value = field_at(&arena, dx, [1.0, 0.0, 0.0]);
    assert_close(value, 2001.0);
    let grad = gradient_at(&mut arena, acc, [1.0, 0.0, 0.0]);
    assert_close(grad[0], 2001.0);
    assert_close(grad[1], 0.0);
    assert_close(grad[2], 0.0);
}
