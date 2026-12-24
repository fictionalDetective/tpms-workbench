// SPDX-License-Identifier: Apache-2.0

//! P1-17/A13 fixed-knot curve-fit tests: exact endpoint and knot retention,
//! straight-line reproduction, report oracle, known-spline recovery,
//! determinism and typed validation failures.

use std::error::Error;
use std::fs;

use serde_json::Value;

use tpms_fit::{FitError, FitOpts, Parameterization, eval_curve, fit_curve, fit_curve_fixed_knots};
use tpms_trace::Polyline;

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2])
}

fn polyline(points: Vec<[f64; 3]>) -> Polyline {
    let mut arc_lengths = Vec::with_capacity(points.len());
    arc_lengths.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        total += distance(*from, *to);
        arc_lengths.push(total);
    }
    Polyline {
        points,
        arc_lengths,
        closed: false,
    }
}

fn mirror_knots(degree: usize, controls: usize) -> Result<Vec<f64>, Box<dyn Error>> {
    let interior = controls - degree - 1;
    let mut knots = vec![0.0; degree + 1];
    if interior > 0 {
        let count = u32::try_from(interior + 1)?;
        let denominator = f64::from(count);
        for index in 1..=interior {
            let value = f64::from(u32::try_from(index)?) / denominator;
            if index * 2 <= interior {
                knots.push(value);
            } else if interior % 2 == 1 && index * 2 == interior + 1 {
                knots.push(0.5);
            } else {
                let mirror_index = interior + 1 - index;
                let mirror = f64::from(u32::try_from(mirror_index)?) / denominator;
                knots.push(1.0 - mirror);
            }
        }
        knots.sort_by(f64::total_cmp);
    }
    knots.resize(controls + degree + 1, 1.0);
    Ok(knots)
}

fn same_bits(left: [f64; 3], right: [f64; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

fn chord_parameters(points: &[[f64; 3]]) -> Vec<f64> {
    let mut parameters = Vec::with_capacity(points.len());
    parameters.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        total += distance(*from, *to);
        parameters.push(total);
    }
    for parameter in &mut parameters {
        *parameter /= total;
    }
    if let Some(last) = parameters.last_mut() {
        *last = 1.0;
    }
    parameters
}

#[test]
fn straight_line_is_reproduced_with_supplied_knots() -> Result<(), Box<dyn Error>> {
    let degree = 3;
    let controls = 9;
    let knots = vec![
        0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0, 1.0,
    ];
    assert_eq!(knots.len(), controls + degree + 1);
    let points: Vec<[f64; 3]> = (0..31)
        .map(|index| {
            let t = f64::from(index) / 30.0;
            [-1.0 + 4.0 * t, 2.0 - 3.0 * t, 1.5 + 0.5 * t]
        })
        .collect();
    let data = polyline(points.clone());
    let (curve, report) =
        fit_curve_fixed_knots(&data, degree, &knots, Parameterization::ChordLength)?;
    assert_eq!(curve.degree(), degree);
    assert_eq!(curve.ctrl().len(), controls);
    assert_eq!(report.control_points, controls);
    assert_eq!(report.iterations, 1);
    assert_eq!(report.worst_parameter_v, 0.0);
    assert!(
        curve
            .knots()
            .iter()
            .zip(knots.iter())
            .all(|(actual, expected)| actual.to_bits() == expected.to_bits()),
        "supplied knots must be retained bitwise"
    );
    let first = *points.first().ok_or("missing first point")?;
    let last = *points.last().ok_or("missing last point")?;
    let control_first = *curve.ctrl().first().ok_or("missing first control")?;
    let control_last = *curve.ctrl().last().ok_or("missing last control")?;
    assert!(same_bits(control_first, first), "first control endpoint");
    assert!(same_bits(control_last, last), "last control endpoint");
    for (index, expected) in points.iter().enumerate() {
        let parameter = f64::from(u32::try_from(index)?) / f64::from(30_u32);
        let fitted = eval_curve(&curve, parameter)?;
        assert!(
            distance(fitted, *expected) <= 1e-12,
            "line sample {index} error {:e}",
            distance(fitted, *expected)
        );
    }
    assert!(
        report.max_error <= 1e-12,
        "max error {:e}",
        report.max_error
    );
    assert!(
        report.mean_error <= 1e-12,
        "mean error {:e}",
        report.mean_error
    );
    Ok(())
}

#[test]
fn endpoints_keep_signed_zero_bits() -> Result<(), Box<dyn Error>> {
    let degree = 2;
    let controls = 5;
    let knots = mirror_knots(degree, controls)?;
    let first = [-0.0, 1.0, -2.5];
    let last = [3.0, -0.0, 0.0];
    let points: Vec<[f64; 3]> = (0..17)
        .map(|index| {
            let t = f64::from(index) / 16.0;
            if index == 0 {
                first
            } else if index == 16 {
                last
            } else {
                [
                    first[0] + (last[0] - first[0]) * t,
                    first[1] + (last[1] - first[1]) * t,
                    first[2] + (last[2] - first[2]) * t,
                ]
            }
        })
        .collect();
    let data = polyline(points);
    let (curve, _) = fit_curve_fixed_knots(&data, degree, &knots, Parameterization::ChordLength)?;
    let first_control = *curve.ctrl().first().ok_or("missing first control")?;
    let last_control = *curve.ctrl().last().ok_or("missing last control")?;
    assert!(
        same_bits(first_control, first),
        "signed-zero first endpoint"
    );
    assert!(same_bits(last_control, last), "signed-zero last endpoint");
    Ok(())
}

#[test]
fn report_matches_independent_evaluation_oracle() -> Result<(), Box<dyn Error>> {
    let degree = 3;
    let controls = 8;
    let knots = mirror_knots(degree, controls)?;
    let points: Vec<[f64; 3]> = (0..25)
        .map(|index| {
            let t = f64::from(index) / 24.0;
            let angle = t * std::f64::consts::TAU;
            [
                t * 2.0,
                0.5 * angle.sin(),
                0.25 * angle.cos() + 0.1 * angle.sin(),
            ]
        })
        .collect();
    let data = polyline(points.clone());
    let (curve, report) =
        fit_curve_fixed_knots(&data, degree, &knots, Parameterization::ChordLength)?;
    let parameters = chord_parameters(&points);
    let mut max_error = 0.0_f64;
    let mut worst_parameter = 0.0_f64;
    let mut sum = 0.0_f64;
    for (index, (point, &parameter)) in points.iter().zip(&parameters).enumerate() {
        let fitted = eval_curve(&curve, parameter)?;
        let error = distance(fitted, *point);
        if error > max_error {
            max_error = error;
            worst_parameter = parameter;
        }
        sum += error;
        assert!(error.is_finite(), "sample {index} error finite");
    }
    let mean_error = sum / f64::from(u32::try_from(points.len())?);
    let scale_max = max_error.abs().max(1.0);
    let scale_mean = mean_error.abs().max(1.0);
    assert!(
        (report.max_error - max_error).abs() <= 1e-12 * scale_max,
        "max report {} vs oracle {max_error}",
        report.max_error
    );
    assert!(
        (report.mean_error - mean_error).abs() <= 1e-12 * scale_mean,
        "mean report {} vs oracle {mean_error}",
        report.mean_error
    );
    assert!(
        (report.worst_parameter - worst_parameter).abs() <= 1e-12,
        "worst parameter {} vs oracle {worst_parameter}",
        report.worst_parameter
    );
    assert_eq!(report.worst_parameter_v, 0.0);
    assert_eq!(report.control_points, controls);
    assert_eq!(report.iterations, 1);
    Ok(())
}

fn json_f64(value: &Value) -> Result<f64, Box<dyn Error>> {
    value
        .as_f64()
        .ok_or_else(|| "fixture value is not an f64".into())
}

fn json_point(value: &Value) -> Result<[f64; 3], Box<dyn Error>> {
    let array = value.as_array().ok_or("fixture point is not an array")?;
    let mut values = array.iter();
    let x = json_f64(values.next().ok_or("fixture point has no x")?)?;
    let y = json_f64(values.next().ok_or("fixture point has no y")?)?;
    let z = json_f64(values.next().ok_or("fixture point has no z")?)?;
    if values.next().is_some() {
        return Err("fixture point has more than three coordinates".into());
    }
    Ok([x, y, z])
}

fn json_f64_array(value: &Value) -> Result<Vec<f64>, Box<dyn Error>> {
    value
        .as_array()
        .ok_or("fixture value is not an array")?
        .iter()
        .map(json_f64)
        .collect()
}

fn json_points(value: &Value) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    value
        .as_array()
        .ok_or("fixture points are not an array")?
        .iter()
        .map(json_point)
        .collect()
}

#[test]
fn scipy_fixture_cases_are_reproduced_with_fixed_knots() -> Result<(), Box<dyn Error>> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fit_scipy.json");
    let root: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let cases = root
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("fixture has no cases")?;
    assert!(!cases.is_empty(), "fixture must contain cases");
    for case in cases {
        let name = case
            .get("name")
            .and_then(Value::as_str)
            .ok_or("fixture case has no name")?;
        let degree = usize::try_from(
            case.get("degree")
                .and_then(Value::as_u64)
                .ok_or("fixture case has no degree")?,
        )?;
        let n_ctrl = usize::try_from(
            case.get("n_ctrl")
                .and_then(Value::as_u64)
                .ok_or("fixture case has no n_ctrl")?,
        )?;
        let parameterization = match case
            .get("parameterization")
            .and_then(Value::as_str)
            .ok_or("fixture case has no parameterization")?
        {
            "chord_length" => Parameterization::ChordLength,
            "centripetal" => Parameterization::Centripetal,
            other => return Err(format!("unknown parameterization {other}").into()),
        };
        let points = json_points(case.get("points").ok_or("fixture case has no points")?)?;
        let knots = json_f64_array(case.get("knots").ok_or("fixture case has no knots")?)?;
        let expected_controls = json_points(
            case.get("control_points")
                .ok_or("fixture case has no control_points")?,
        )?;
        let input = polyline(points);
        let (curve, report) = fit_curve_fixed_knots(&input, degree, &knots, parameterization)?;
        assert_eq!(report.control_points, n_ctrl, "{name}");
        assert_eq!(report.iterations, 1, "{name}");
        assert_eq!(curve.degree(), degree, "{name}");
        assert_eq!(curve.ctrl().len(), n_ctrl, "{name}");
        assert_eq!(curve.knots(), knots.as_slice(), "{name}");
        for (index, (&actual, &expected)) in curve.ctrl().iter().zip(&expected_controls).enumerate()
        {
            let tolerance =
                1e-10 * (1.0 + expected[0].abs() + expected[1].abs() + expected[2].abs());
            assert!(
                distance(actual, expected) <= tolerance,
                "{name} control {index}: {actual:?} vs {expected:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn repeated_fixed_knot_calls_are_bitwise_deterministic() -> Result<(), Box<dyn Error>> {
    let degree = 3;
    let controls = 10;
    let knots = mirror_knots(degree, controls)?;
    let points: Vec<[f64; 3]> = (0..41)
        .map(|index| {
            let t = f64::from(index) / 40.0;
            let angle = t * 2.0 * std::f64::consts::PI;
            [
                t + 0.1 * angle.sin(),
                0.3 * angle.cos(),
                0.2 * (2.0 * angle).sin(),
            ]
        })
        .collect();
    let data = polyline(points);
    let first = fit_curve_fixed_knots(&data, degree, &knots, Parameterization::ChordLength)?;
    let second = fit_curve_fixed_knots(&data, degree, &knots, Parameterization::ChordLength)?;
    assert_eq!(first.0, second.0);
    assert_eq!(first.1, second.1);
    assert!(
        first
            .0
            .ctrl()
            .iter()
            .zip(second.0.ctrl().iter())
            .all(|(left, right)| same_bits(*left, *right))
    );
    Ok(())
}

#[test]
fn invalid_degrees_and_knots_return_typed_errors() -> Result<(), Box<dyn Error>> {
    let points: Vec<[f64; 3]> = (0..9)
        .map(|index| {
            let t = f64::from(index);
            [t, 2.0 * t + 1.0, -t]
        })
        .collect();
    let data = polyline(points.clone());
    let degree = 3;
    let knots = mirror_knots(degree, 6)?;

    assert!(matches!(
        fit_curve_fixed_knots(&data, 0, &knots, Parameterization::ChordLength),
        Err(FitError::UnsupportedDegree { degree: 0 })
    ));
    assert!(matches!(
        fit_curve_fixed_knots(&data, 6, &knots, Parameterization::ChordLength),
        Err(FitError::UnsupportedDegree { degree: 6 })
    ));
    assert!(matches!(
        fit_curve_fixed_knots(
            &data,
            degree,
            &[0.0, 0.0, 1.0, 1.0],
            Parameterization::ChordLength
        ),
        Err(FitError::TooFewPoints { .. })
    ));
    assert!(matches!(
        fit_curve_fixed_knots(&data, degree, &[0.0; 4], Parameterization::ChordLength),
        Err(FitError::TooFewPoints { .. })
    ));
    let too_many_controls = mirror_knots(degree, points.len() + 1)?;
    assert!(matches!(
        fit_curve_fixed_knots(
            &data,
            degree,
            &too_many_controls,
            Parameterization::ChordLength
        ),
        Err(FitError::TooFewPoints { .. })
    ));
    let mut non_finite = knots.clone();
    if let Some(slot) = non_finite.get_mut(2) {
        *slot = f64::NAN;
    }
    assert!(matches!(
        fit_curve_fixed_knots(&data, degree, &non_finite, Parameterization::ChordLength),
        Err(FitError::Spline(_))
    ));
    let mut non_monotone = knots.clone();
    if let Some(slot) = non_monotone.get_mut(4) {
        *slot = 0.75;
    }
    if let Some(slot) = non_monotone.get_mut(5) {
        *slot = 0.25;
    }
    assert!(matches!(
        fit_curve_fixed_knots(&data, degree, &non_monotone, Parameterization::ChordLength),
        Err(FitError::Spline(_))
    ));
    let empty_end_span = vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0, 1.0];
    assert!(matches!(
        fit_curve_fixed_knots(
            &data,
            degree,
            &empty_end_span,
            Parameterization::ChordLength
        ),
        Err(FitError::Spline(_))
    ));
    Ok(())
}

#[test]
fn invalid_data_returns_typed_errors() -> Result<(), Box<dyn Error>> {
    let degree = 3;
    let knots = mirror_knots(degree, 6)?;
    let too_few = polyline(vec![[0.0, 0.0, 0.0]]);
    assert!(matches!(
        fit_curve_fixed_knots(&too_few, degree, &knots, Parameterization::ChordLength),
        Err(FitError::TooFewPoints { .. })
    ));
    let duplicate = polyline(vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
    ]);
    assert!(matches!(
        fit_curve_fixed_knots(
            &duplicate,
            1,
            &[0.0, 0.0, 0.5, 0.75, 1.0, 1.0],
            Parameterization::ChordLength
        ),
        Err(FitError::DuplicatePoint { index: 2 })
    ));
    let non_finite_point = polyline(vec![
        [0.0, 0.0, 0.0],
        [1.0, f64::INFINITY, 0.0],
        [2.0, 0.0, 0.0],
    ]);
    assert!(matches!(
        fit_curve_fixed_knots(
            &non_finite_point,
            1,
            &[0.0, 0.0, 0.5, 1.0, 1.0],
            Parameterization::ChordLength
        ),
        Err(FitError::NonFinitePoint { index: 1 })
    ));
    Ok(())
}

#[test]
fn fixed_knot_entry_point_and_fit_curve_agree_on_linear_data() -> Result<(), Box<dyn Error>> {
    let points: Vec<[f64; 3]> = (0..21)
        .map(|index| {
            let t = f64::from(index) / 20.0;
            [t, 2.0 * t, -t]
        })
        .collect();
    let data = polyline(points);
    let opts = FitOpts {
        degree: 3,
        parameterization: Parameterization::ChordLength,
        tolerance: 1e-10,
        min_control_points: 6,
        max_control_points: 6,
    };
    let (flexible, flexible_report) = fit_curve(&data, &opts)?;
    let knots = flexible.knots().to_vec();
    let (fixed, fixed_report) =
        fit_curve_fixed_knots(&data, opts.degree, &knots, opts.parameterization)?;
    assert!(same_bits(
        *flexible.ctrl().first().ok_or("missing first control")?,
        *fixed.ctrl().first().ok_or("missing first control")?
    ));
    assert!(same_bits(
        *flexible.ctrl().last().ok_or("missing last control")?,
        *fixed.ctrl().last().ok_or("missing last control")?
    ));
    assert_eq!(flexible.knots(), fixed.knots());
    assert_eq!(flexible_report.control_points, fixed_report.control_points);
    assert_eq!(flexible_report.iterations, fixed_report.iterations);
    assert!(
        (flexible_report.max_error - fixed_report.max_error).abs() <= 1e-15,
        "straight-line reports should agree"
    );
    Ok(())
}
