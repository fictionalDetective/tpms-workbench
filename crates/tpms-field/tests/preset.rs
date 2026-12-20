// SPDX-License-Identifier: Apache-2.0

//! P1-04: preset reference values, periodicity and gradient checks.

use std::f64::consts::PI;

use tpms_field::{Arena, ExprId, Preset, ScalarEvaluator};

fn field_at(arena: &Arena, root: ExprId, point: [f64; 3]) -> f64 {
    let mut evaluator = ScalarEvaluator::new();
    match evaluator.eval(arena, root, point, &[]) {
        Ok(value) => value,
        Err(error) => panic!("evaluation failed: {error}"),
    }
}

fn assert_close(actual: f64, expected: f64, context: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= 1e-12 * scale,
        "{context}: actual {actual:?}, expected {expected:?}"
    );
}

/// Published nodal approximations used as the independent reference.
///
/// Von Schnering and Nesper, "Nodal surfaces of Fourier series: fundamental
/// invariants of structured matter", Z. Phys. B 83 (1991) 407-412; the same four
/// equations are listed in guide section 18.3. They are written in phase
/// coordinates X, Y, Z and the level constant is the right-hand side c (zero below).
fn trusted_reference(preset: Preset, point: [f64; 3]) -> f64 {
    let [x, y, z] = point;
    let (sin_x, cos_x) = x.sin_cos();
    let (sin_y, cos_y) = y.sin_cos();
    let (sin_z, cos_z) = z.sin_cos();
    match preset {
        Preset::Gyroid => sin_x * cos_y + sin_y * cos_z + sin_z * cos_x,
        Preset::SchwarzP => cos_x + cos_y + cos_z,
        Preset::SchwarzD => {
            sin_x * sin_y * sin_z
                + sin_x * cos_y * cos_z
                + cos_x * sin_y * cos_z
                + cos_x * cos_y * sin_z
        }
        Preset::Neovius => 3.0 * (cos_x + cos_y + cos_z) + 4.0 * cos_x * cos_y * cos_z,
    }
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
fn preset_metadata_and_roots_are_stable() {
    assert_eq!(
        Preset::ALL,
        [
            Preset::Gyroid,
            Preset::SchwarzP,
            Preset::SchwarzD,
            Preset::Neovius,
        ]
    );
    let names = ["Gyroid", "Schwarz P", "Schwarz D", "Neovius"];
    for (preset, expected_name) in Preset::ALL.into_iter().zip(names) {
        assert_eq!(preset.name(), expected_name);
        assert_eq!(preset.to_string(), expected_name);
        assert_ne!(preset.formula(), "");

        let mut arena = Arena::new();
        let first = preset.build(&mut arena);
        let length = arena.len();
        let second = preset.build(&mut arena);
        assert_eq!(second, first);
        assert_eq!(
            arena.len(),
            length,
            "{} build must be hash-consed",
            preset.name()
        );
    }

    let mut arena = Arena::new();
    let roots: Vec<ExprId> = Preset::ALL
        .into_iter()
        .map(|preset| preset.build(&mut arena))
        .collect();
    for (index, left) in roots.iter().enumerate() {
        for right in &roots[index + 1..] {
            assert_ne!(left, right, "preset roots must be distinct");
        }
    }
}

#[test]
fn presets_match_trusted_reference_special_values() {
    let half_pi = PI / 2.0;
    let cases: [(Preset, [f64; 3], f64); 22] = [
        (Preset::Gyroid, [0.0, 0.0, 0.0], 0.0),
        (Preset::Gyroid, [half_pi, 0.0, 0.0], 1.0),
        (Preset::Gyroid, [0.0, half_pi, 0.0], 1.0),
        (Preset::Gyroid, [0.0, 0.0, half_pi], 1.0),
        (Preset::Gyroid, [half_pi, half_pi, half_pi], 0.0),
        (Preset::SchwarzP, [0.0, 0.0, 0.0], 3.0),
        (Preset::SchwarzP, [PI, 0.0, 0.0], 1.0),
        (Preset::SchwarzP, [PI, PI, 0.0], -1.0),
        (Preset::SchwarzP, [PI, PI, PI], -3.0),
        (Preset::SchwarzP, [half_pi, half_pi, half_pi], 0.0),
        (Preset::SchwarzD, [0.0, 0.0, 0.0], 0.0),
        (Preset::SchwarzD, [half_pi, half_pi, half_pi], 1.0),
        (Preset::SchwarzD, [half_pi, 0.0, 0.0], 1.0),
        (Preset::SchwarzD, [0.0, half_pi, 0.0], 1.0),
        (Preset::SchwarzD, [0.0, 0.0, half_pi], 1.0),
        (Preset::SchwarzD, [-half_pi, -half_pi, -half_pi], -1.0),
        (Preset::Neovius, [0.0, 0.0, 0.0], 13.0),
        (Preset::Neovius, [PI, 0.0, 0.0], -1.0),
        (Preset::Neovius, [PI, PI, 0.0], 1.0),
        (Preset::Neovius, [PI, PI, PI], -13.0),
        (Preset::Neovius, [half_pi, half_pi, half_pi], 0.0),
        (Preset::Neovius, [0.0, 0.0, PI], -1.0),
    ];
    for (preset, point, expected) in cases {
        let mut arena = Arena::new();
        let root = preset.build(&mut arena);
        let actual = field_at(&arena, root, point);
        assert_close(actual, expected, &format!("{} at {point:?}", preset.name()));
    }
}

#[test]
fn presets_match_trusted_reference_at_random_points() {
    let seeds = [0x5eed_0104, 0x5eed_0105, 0x5eed_0106, 0x5eed_0107];
    for (preset, seed) in Preset::ALL.into_iter().zip(seeds) {
        let mut arena = Arena::new();
        let root = preset.build(&mut arena);
        let mut rng = Lcg(seed);
        for _ in 0..1000 {
            let point = rng.next_point(PI);
            let expected = trusted_reference(preset, point);
            let actual = field_at(&arena, root, point);
            assert_close(actual, expected, &format!("{} at {point:?}", preset.name()));
        }
    }
}

#[test]
fn preset_gradients_match_finite_differences() {
    let step = 1e-6;
    let seeds = [0x5eed_0204, 0x5eed_0205, 0x5eed_0206, 0x5eed_0207];
    for (preset, seed) in Preset::ALL.into_iter().zip(seeds) {
        let mut arena = Arena::new();
        let root = preset.build(&mut arena);
        let Ok(roots) = arena.gradient_roots(root) else {
            panic!("{}: gradient construction failed", preset.name());
        };
        let mut evaluator = ScalarEvaluator::new();
        let mut rng = Lcg(seed);
        for _ in 0..1000 {
            let point = rng.next_point(PI);
            for (axis, grad_root) in roots.iter().enumerate() {
                let analytic = match evaluator.eval(&arena, *grad_root, point, &[]) {
                    Ok(value) => value,
                    Err(error) => panic!("{}: gradient evaluation failed: {error}", preset.name()),
                };
                let mut plus = point;
                plus[axis] += step;
                let mut minus = point;
                minus[axis] -= step;
                let f_plus = field_at(&arena, root, plus);
                let f_minus = field_at(&arena, root, minus);
                let numeric = (f_plus - f_minus) / (2.0 * step);
                let tolerance = 1e-5 * (1.0 + numeric.abs());
                assert!(
                    (analytic - numeric).abs() <= tolerance,
                    "{}: axis {axis} at {point:?}: analytic {analytic:?}, numeric {numeric:?}",
                    preset.name()
                );
            }
        }
    }
}

#[test]
fn presets_are_periodic_over_two_pi_in_each_axis() {
    let shifts = [
        [2.0 * PI, 0.0, 0.0],
        [0.0, 2.0 * PI, 0.0],
        [0.0, 0.0, 2.0 * PI],
        [2.0 * PI, 2.0 * PI, 2.0 * PI],
    ];
    let tolerance = 1e-11;
    let seeds = [0x5eed_0304, 0x5eed_0305, 0x5eed_0306, 0x5eed_0307];
    for (preset, seed) in Preset::ALL.into_iter().zip(seeds) {
        let mut arena = Arena::new();
        let root = preset.build(&mut arena);
        let Ok(grad_roots) = arena.gradient_roots(root) else {
            panic!("{}: gradient construction failed", preset.name());
        };
        let mut evaluator = ScalarEvaluator::new();
        let mut rng = Lcg(seed);
        for _ in 0..1000 {
            let point = rng.next_point(PI);
            let base = field_at(&arena, root, point);
            let base_grad: Vec<f64> = grad_roots
                .iter()
                .map(|id| match evaluator.eval(&arena, *id, point, &[]) {
                    Ok(value) => value,
                    Err(error) => panic!("{}: gradient evaluation failed: {error}", preset.name()),
                })
                .collect();
            for shift in shifts {
                let shifted = [
                    point[0] + shift[0],
                    point[1] + shift[1],
                    point[2] + shift[2],
                ];
                let value = field_at(&arena, root, shifted);
                assert!(
                    (value - base).abs() <= tolerance * (1.0 + base.abs()),
                    "{}: value at {point:?} + {shift:?}: {value:?} versus {base:?}",
                    preset.name()
                );
                for (axis, id) in grad_roots.iter().enumerate() {
                    let shifted_grad = match evaluator.eval(&arena, *id, shifted, &[]) {
                        Ok(value) => value,
                        Err(error) => {
                            panic!("{}: gradient evaluation failed: {error}", preset.name())
                        }
                    };
                    assert!(
                        (shifted_grad - base_grad[axis]).abs()
                            <= tolerance * (1.0 + base_grad[axis].abs()),
                        "{}: gradient axis {axis} at {point:?} + {shift:?}: \
                         {shifted_grad:?} versus {:?}",
                        preset.name(),
                        base_grad[axis]
                    );
                }
            }
        }
    }
}
