// SPDX-License-Identifier: Apache-2.0

//! P1-15 A12 edge-refinement tests against an independent Cox-de Boor oracle.

use std::error::Error;
use std::f64::consts::PI;

use tpms_fit::{
    BSplineCurve, BSplineSurface, ControlGrid, FitError, PatchEdges, eval_curve, eval_surface,
    refine_patch_edges,
};
use tpms_trace::BoundaryCurve;

fn small_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn curve(degree: usize, knots: &[f64], ctrl: &[[f64; 3]]) -> Result<BSplineCurve, Box<dyn Error>> {
    Ok(BSplineCurve::new(degree, knots.to_vec(), ctrl.to_vec())?)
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

fn oracle_eval(curve: &BSplineCurve, t: f64) -> [f64; 3] {
    let n_ctrl = curve.ctrl().len();
    let p = curve.degree();
    let knots = curve.knots();
    let mut point = [0.0; 3];
    for (i, control) in curve.ctrl().iter().enumerate() {
        let weight = oracle_basis(i, p, t, knots, n_ctrl);
        for axis in 0..3 {
            point[axis] += weight * control[axis];
        }
    }
    point
}

fn bits_equal(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn assert_bits(actual: [f64; 3], expected: [f64; 3], label: &str) {
    assert!(
        bits_equal(actual, expected),
        "{label}: expected {expected:?} bits, got {actual:?}"
    );
}

fn assert_knots_bit_equal(actual: &BSplineCurve, expected: &BSplineCurve, label: &str) {
    assert_eq!(
        actual.knots().len(),
        expected.knots().len(),
        "{label}: knot len"
    );
    for (index, (&a, &b)) in actual
        .knots()
        .iter()
        .zip(expected.knots().iter())
        .enumerate()
    {
        assert_eq!(a.to_bits(), b.to_bits(), "{label}: knot {index}");
    }
}

fn assert_curve_bits_equal(actual: &BSplineCurve, expected: &BSplineCurve, label: &str) {
    assert_eq!(actual.degree(), expected.degree(), "{label}: degree");
    assert_eq!(
        actual.ctrl().len(),
        expected.ctrl().len(),
        "{label}: ctrl len"
    );
    assert_knots_bit_equal(actual, expected, label);
    for (index, (&a, &b)) in actual.ctrl().iter().zip(expected.ctrl().iter()).enumerate() {
        assert_bits(a, b, &format!("{label}: ctrl {index}"));
    }
}

fn assert_edges_bit_equal(actual: &PatchEdges, expected: &PatchEdges, label: &str) {
    assert_curve_bits_equal(&actual.c0, &expected.c0, &format!("{label}: c0"));
    assert_curve_bits_equal(&actual.c1, &expected.c1, &format!("{label}: c1"));
    assert_curve_bits_equal(&actual.d0, &expected.d0, &format!("{label}: d0"));
    assert_curve_bits_equal(&actual.d1, &expected.d1, &format!("{label}: d1"));
}

fn corner_bits_equal(edges: &PatchEdges) -> bool {
    let Some(c0_start) = edges.c0.ctrl().first().copied() else {
        return false;
    };
    let Some(c0_end) = edges.c0.ctrl().last().copied() else {
        return false;
    };
    let Some(c1_start) = edges.c1.ctrl().first().copied() else {
        return false;
    };
    let Some(c1_end) = edges.c1.ctrl().last().copied() else {
        return false;
    };
    let pairs = [
        (c0_start, edges.d0.ctrl().first().copied()),
        (c0_end, edges.d1.ctrl().first().copied()),
        (c1_start, edges.d0.ctrl().last().copied()),
        (c1_end, edges.d1.ctrl().last().copied()),
    ];
    pairs
        .iter()
        .all(|(left, right)| matches!(right, Some(point) if bits_equal(*left, *point)))
}

fn clamped_unit_bits(curve: &BSplineCurve) -> bool {
    let p = curve.degree();
    let knots = curve.knots();
    let zero = 0.0_f64.to_bits();
    let one = 1.0_f64.to_bits();
    let Some(tail) = knots.len().checked_sub(p + 1) else {
        return false;
    };
    (0..=p).all(|k| {
        knots.get(k).is_some_and(|value| value.to_bits() == zero)
            && knots
                .get(tail + k)
                .is_some_and(|value| value.to_bits() == one)
    }) && knots.windows(2).all(|pair| pair[0] <= pair[1])
}

fn cubic_edges() -> Result<PatchEdges, Box<dyn Error>> {
    let degree = 3;
    let n = 6;
    let knots = clamped_uniform_knots(degree, n);
    let mut c0_ctrl = Vec::with_capacity(n);
    let mut c1_ctrl = Vec::with_capacity(n);
    for i in 0..n {
        let t = small_f64(i) / small_f64(n - 1);
        c0_ctrl.push([
            t,
            0.12 * (PI * t).sin(),
            0.1 * (PI * t).cos() + 0.03 * t * t,
        ]);
        c1_ctrl.push([
            t,
            1.0 + 0.1 * (PI * t).sin(),
            0.08 * (PI * t).cos() - 0.02 * t,
        ]);
    }
    let c0_start = *c0_ctrl.first().ok_or("c0 start")?;
    let c0_end = *c0_ctrl.last().ok_or("c0 end")?;
    let c1_start = *c1_ctrl.first().ok_or("c1 start")?;
    let c1_end = *c1_ctrl.last().ok_or("c1 end")?;
    let mut d0_ctrl = Vec::with_capacity(n);
    let mut d1_ctrl = Vec::with_capacity(n);
    for j in 0..n {
        let s = small_f64(j) / small_f64(n - 1);
        let wave = 0.05 * (PI * s).sin();
        d0_ctrl.push([wave, s, 0.1 * (1.0 - s) + 0.02 * s * s]);
        d1_ctrl.push([1.0 + wave, s, 0.1 * (1.0 - s) + 0.05 * s * (1.0 - s)]);
    }
    *d0_ctrl.first_mut().ok_or("d0 start")? = c0_start;
    *d0_ctrl.last_mut().ok_or("d0 end")? = c1_start;
    *d1_ctrl.first_mut().ok_or("d1 start")? = c0_end;
    *d1_ctrl.last_mut().ok_or("d1 end")? = c1_end;
    Ok(PatchEdges {
        c0: curve(degree, &knots, &c0_ctrl)?,
        c1: curve(degree, &knots, &c1_ctrl)?,
        d0: curve(degree, &knots, &d0_ctrl)?,
        d1: curve(degree, &knots, &d1_ctrl)?,
    })
}

#[test]
fn degree_one_bilinear_edges_refine_with_expected_knots_and_exact_shape()
-> Result<(), Box<dyn Error>> {
    let degree = 1;
    let knots = [0.0, 0.0, 1.0, 1.0];
    let edges = PatchEdges {
        c0: curve(degree, &knots, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]])?,
        c1: curve(degree, &knots, &[[0.0, 1.0, 0.0], [1.0, 1.0, 0.0]])?,
        d0: curve(degree, &knots, &[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0]])?,
        d1: curve(degree, &knots, &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]])?,
    };
    let refined = refine_patch_edges(&edges)?;
    let expected_knots: [f64; 6] = [0.0, 0.0, 0.25, 0.5, 1.0, 1.0];
    for (label, curve) in [
        ("c0", &refined.c0),
        ("c1", &refined.c1),
        ("d0", &refined.d0),
        ("d1", &refined.d1),
    ] {
        assert_eq!(curve.degree(), 1, "{label}: degree");
        assert_eq!(curve.ctrl().len(), 4, "{label}: control count");
        assert_eq!(curve.knots().len(), expected_knots.len(), "{label}: knots");
        for (index, (&actual, &expected)) in
            curve.knots().iter().zip(expected_knots.iter()).enumerate()
        {
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "{label}: knot {index}"
            );
        }
        assert!(clamped_unit_bits(curve), "{label}: clamped/unit");
    }
    let expected = [
        (
            &refined.c0,
            "c0",
            [
                [0.0, 0.0, 0.0],
                [0.25, 0.0, 0.0],
                [0.5, 0.0, 0.0],
                [1.0, 0.0, 0.0],
            ],
        ),
        (
            &refined.c1,
            "c1",
            [
                [0.0, 1.0, 0.0],
                [0.25, 1.0, 0.0],
                [0.5, 1.0, 0.0],
                [1.0, 1.0, 0.0],
            ],
        ),
        (
            &refined.d0,
            "d0",
            [
                [0.0, 0.0, 0.0],
                [0.0, 0.25, 0.0],
                [0.0, 0.5, 0.0],
                [0.0, 1.0, 0.0],
            ],
        ),
        (
            &refined.d1,
            "d1",
            [
                [1.0, 0.0, 0.0],
                [1.0, 0.25, 0.0],
                [1.0, 0.5, 0.0],
                [1.0, 1.0, 0.0],
            ],
        ),
    ];
    for (actual, label, wanted_ctrl) in expected {
        assert_eq!(
            actual.ctrl().len(),
            wanted_ctrl.len(),
            "{label}: ctrl count"
        );
        for (index, (&point, &wanted)) in actual.ctrl().iter().zip(wanted_ctrl.iter()).enumerate() {
            for axis in 0..3 {
                assert!(
                    (point[axis] - wanted[axis]).abs() <= 1e-15,
                    "{label}: ctrl {index} axis {axis}: {} vs {}",
                    point[axis],
                    wanted[axis]
                );
            }
        }
    }
    Ok(())
}

#[test]
fn cubic_edges_preserve_shape_endpoints_and_paired_knots() -> Result<(), Box<dyn Error>> {
    let edges = cubic_edges()?;
    let originals = [&edges.c0, &edges.c1, &edges.d0, &edges.d1];
    let params: Vec<f64> = (0..=64).map(|i| small_f64(i) / 64.0).collect();

    let mut current = edges.clone();
    for step in 1..=2 {
        let next = refine_patch_edges(&current)?;
        for (label, before, after) in [
            ("c0", &current.c0, &next.c0),
            ("c1", &current.c1, &next.c1),
            ("d0", &current.d0, &next.d0),
            ("d1", &current.d1, &next.d1),
        ] {
            assert_eq!(after.degree(), 3, "{label}: degree");
            assert_eq!(
                after.ctrl().len(),
                before.ctrl().len() + 2,
                "{label}: count"
            );
            assert_eq!(
                after.knots().len(),
                before.knots().len() + 2,
                "{label}: knot count"
            );
            assert!(clamped_unit_bits(after), "{label}: clamped/unit");
            let first_before = before.ctrl().first().copied().ok_or("before first")?;
            let first_after = after.ctrl().first().copied().ok_or("after first")?;
            let last_before = before.ctrl().last().copied().ok_or("before last")?;
            let last_after = after.ctrl().last().copied().ok_or("after last")?;
            assert_bits(first_after, first_before, &format!("{label}: first ctrl"));
            assert_bits(last_after, last_before, &format!("{label}: last ctrl"));
            for &t in &params {
                let old = oracle_eval(before, t);
                let new = oracle_eval(after, t);
                for axis in 0..3 {
                    let scale = 1.0_f64.max(old[axis].abs()).max(new[axis].abs());
                    let diff = (old[axis] - new[axis]).abs();
                    assert!(
                        diff <= 1e-12 * scale,
                        "step {step} edge {label} param {t} axis {axis}: diff {diff:e}"
                    );
                }
            }
        }
        assert_knots_bit_equal(&next.c0, &next.c1, "paired c0/c1 knots");
        assert_knots_bit_equal(&next.d0, &next.d1, "paired d0/d1 knots");
        assert!(corner_bits_equal(&next), "step {step}: corner bits");
        current = next;
    }

    for (index, original) in originals.iter().enumerate() {
        let final_curve = match index {
            0 => &current.c0,
            1 => &current.c1,
            2 => &current.d0,
            _ => &current.d1,
        };
        let first = original.ctrl().first().copied().ok_or("original first")?;
        let last = original.ctrl().last().copied().ok_or("original last")?;
        let final_first = final_curve.ctrl().first().copied().ok_or("final first")?;
        let final_last = final_curve.ctrl().last().copied().ok_or("final last")?;
        assert_bits(final_first, first, "two-step first ctrl");
        assert_bits(final_last, last, "two-step last ctrl");
    }
    Ok(())
}

#[test]
fn refinement_is_deterministic_and_shared_edges_stay_bit_identical() -> Result<(), Box<dyn Error>> {
    let edges = cubic_edges()?;
    let once_a = refine_patch_edges(&edges)?;
    let once_b = refine_patch_edges(&edges)?;
    assert_edges_bit_equal(&once_a, &once_b, "repeat refine");
    let twice_a = refine_patch_edges(&once_a)?;
    let twice_b = refine_patch_edges(&once_b)?;
    assert_edges_bit_equal(&twice_a, &twice_b, "repeat second refine");

    // Neighbour A keeps the shared cubic as c1; neighbour B receives the
    // identical curve bits as c0 and owns the other three edges.
    let shared = edges.c1.clone();
    let shared_start = *shared.ctrl().first().ok_or("shared first")?;
    let shared_end = *shared.ctrl().last().ok_or("shared last")?;
    let knots = clamped_uniform_knots(3, 6);
    let mut top = Vec::with_capacity(6);
    let mut middle = Vec::with_capacity(6);
    let mut bottom = Vec::with_capacity(6);
    for i in 0..6 {
        let t = small_f64(i) / 5.0;
        top.push([2.0 + t, 1.0 + 0.1 * (PI * t).sin(), 0.08 * (PI * t).cos()]);
        middle.push([0.05 * (PI * t).sin(), t, 0.1 * t * (1.0 - t)]);
        bottom.push([2.0 + 0.05 * (PI * t).sin(), t, 0.05 * t * (1.0 - t)]);
    }
    let b_c1_start = *top.first().ok_or("b c1 start")?;
    let b_c1_end = *top.last().ok_or("b c1 end")?;
    *middle.first_mut().ok_or("b d0 start")? = shared_start;
    *middle.last_mut().ok_or("b d0 end")? = b_c1_start;
    *bottom.first_mut().ok_or("b d1 start")? = shared_end;
    *bottom.last_mut().ok_or("b d1 end")? = b_c1_end;
    let edges_b = PatchEdges {
        c0: shared,
        c1: curve(3, &knots, &top)?,
        d0: curve(3, &knots, &middle)?,
        d1: curve(3, &knots, &bottom)?,
    };
    let refined_a = refine_patch_edges(&edges)?;
    let refined_b = refine_patch_edges(&edges_b)?;
    assert_curve_bits_equal(&refined_a.c1, &refined_b.c0, "shared edge");
    Ok(())
}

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

#[test]
fn refine_patch_edges_rejects_invalid_edge_pairs_with_typed_errors() -> Result<(), Box<dyn Error>> {
    let base = cubic_edges()?;

    let degree2 = curve(2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &[[0.0; 3]; 3])?;
    let bad_degree = replace_edge(&base, BoundaryCurve::C1, degree2);
    assert!(matches!(
        refine_patch_edges(&bad_degree),
        Err(FitError::EdgeDegreeMismatch {
            edge: BoundaryCurve::C1,
            expected: 3,
            actual: 2
        })
    ));

    let seven_ctrl = curve(3, &clamped_uniform_knots(3, 7), &[[0.0; 3]; 7])?;
    let bad_count = replace_edge(&base, BoundaryCurve::C1, seven_ctrl);
    assert!(matches!(
        refine_patch_edges(&bad_count),
        Err(FitError::EdgeControlCountMismatch {
            edge: BoundaryCurve::C1,
            expected: 6,
            actual: 7
        })
    ));

    let other_knots = [0.0, 0.0, 0.0, 0.0, 0.25, 0.75, 1.0, 1.0, 1.0, 1.0];
    let bad_knots = replace_edge(
        &base,
        BoundaryCurve::C1,
        curve(3, &other_knots, base.c1.ctrl())?,
    );
    assert!(matches!(
        refine_patch_edges(&bad_knots),
        Err(FitError::EdgeKnotMismatch {
            edge: BoundaryCurve::C1,
            index: 4
        })
    ));

    let mut negative_zero_knots = base.c0.knots().to_vec();
    if let Some(first) = negative_zero_knots.first_mut() {
        *first = -0.0;
    }
    let mut bad_clamp = base.clone();
    bad_clamp.c0 = curve(3, &negative_zero_knots, base.c0.ctrl())?;
    bad_clamp.c1 = curve(3, &negative_zero_knots, base.c1.ctrl())?;
    assert!(matches!(
        refine_patch_edges(&bad_clamp),
        Err(FitError::EdgeNotClamped {
            edge: BoundaryCurve::C0
        })
    ));

    let mut d0_ctrl = base.d0.ctrl().to_vec();
    let moved = [9.0, 9.0, 9.0];
    *d0_ctrl.first_mut().ok_or("d0 first")? = moved;
    let bad_corner = replace_edge(
        &base,
        BoundaryCurve::D0,
        curve(3, base.d0.knots(), &d0_ctrl)?,
    );
    let expected = base.c0.ctrl().first().copied().ok_or("c0 first")?;
    assert!(matches!(
        refine_patch_edges(&bad_corner),
        Err(FitError::CornerMismatch { corner: 0, expected: value, actual })
            if bits_equal(value, expected) && bits_equal(actual, moved)
    ));
    Ok(())
}

#[test]
fn refined_edges_construct_a_valid_surface_with_bitwise_boundaries() -> Result<(), Box<dyn Error>> {
    let edges = refine_patch_edges(&cubic_edges()?)?;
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
    let surface = BSplineSurface::new(
        3,
        3,
        edges.c0.knots().to_vec(),
        edges.d0.knots().to_vec(),
        grid,
    )?;
    assert_eq!(surface.ctrl().rows(), 8);
    assert_eq!(surface.ctrl().cols(), 8);
    for t in [0.0, 0.125, 0.25, 0.5, 0.875, 1.0] {
        let direct = oracle_eval(&edges.c0, t);
        let from_curve = eval_curve(&edges.c0, t)?;
        let from_surface = eval_surface(&surface, t, 0.0)?;
        for axis in 0..3 {
            assert!(
                (direct[axis] - from_surface[axis]).abs() <= 1e-12,
                "oracle/surface boundary mismatch"
            );
            assert!(
                (from_curve[axis] - from_surface[axis]).abs() <= 1e-12,
                "curve/surface boundary mismatch"
            );
        }
    }
    Ok(())
}
