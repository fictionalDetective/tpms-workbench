// SPDX-License-Identifier: Apache-2.0

//! P1-12 curve-fit tests: independent parameterisation/knot oracles, public
//! tolerance/refinement behaviour, exact endpoint and planarity contracts,
//! typed failures, Schoenberg-Whitney coverage and the committed `SciPy`
//! reference fixture.

use std::error::Error;
use std::fs;

use serde_json::Value;

use tpms_fit::{
    BSplineCurve, DEFAULT_FIT_DEGREE, DEFAULT_FIT_MAX_CONTROL_POINTS,
    DEFAULT_FIT_MIN_CONTROL_POINTS, DEFAULT_FIT_TOLERANCE, FitError, FitOpts, FitReport,
    Parameterization, eval_curve, fit_curve,
};
use tpms_trace::Polyline;

const SEED: u64 = 20_261_222;
const FIXTURE_CONTROL_TOL: f64 = 1e-10;
const FIXTURE_PARAMETER_TOL: f64 = 1e-12;
const FIXTURE_KNOT_TOL: f64 = 1e-12;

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
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let mut sum = 0.0;
    for axis in 0..3 {
        let delta = b[axis] - a[axis];
        sum += delta * delta;
    }
    sum.sqrt()
}

fn polyline(points: Vec<[f64; 3]>, closed: bool) -> Polyline {
    let mut arc_lengths = Vec::with_capacity(points.len());
    arc_lengths.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        total += distance(pair[0], pair[1]);
        arc_lengths.push(total);
    }
    Polyline {
        points,
        arc_lengths,
        closed,
    }
}

fn chord_parameters_oracle(points: &[[f64; 3]]) -> Vec<f64> {
    let mut cumulative = Vec::with_capacity(points.len());
    cumulative.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        total += distance(pair[0], pair[1]);
        cumulative.push(total);
    }
    for value in &mut cumulative {
        *value /= total;
    }
    if let Some(last) = cumulative.last_mut() {
        *last = 1.0;
    }
    cumulative
}

fn centripetal_parameters_oracle(points: &[[f64; 3]]) -> Vec<f64> {
    let mut cumulative = Vec::with_capacity(points.len());
    cumulative.push(0.0);
    let mut total = 0.0;
    for pair in points.windows(2) {
        total += distance(pair[0], pair[1]).sqrt();
        cumulative.push(total);
    }
    for value in &mut cumulative {
        *value /= total;
    }
    if let Some(last) = cumulative.last_mut() {
        *last = 1.0;
    }
    cumulative
}

fn assert_abs(actual: f64, expected: f64, tolerance: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: actual {actual:?}, expected {expected:?}, tolerance {tolerance:e}"
    );
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tolerance * scale,
        "{label}: actual {actual:?}, expected {expected:?}, tolerance {tolerance:e}"
    );
}

fn assert_point_close(actual: [f64; 3], expected: [f64; 3], tolerance: f64, label: &str) {
    for (axis, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
        assert_close(a, e, tolerance, &format!("{label}[{axis}]"));
    }
}

fn recompute_report(
    curve: &BSplineCurve,
    points: &[[f64; 3]],
    parameters: &[f64],
) -> Result<FitReport, Box<dyn Error>> {
    let mut sum = 0.0;
    let mut max_error = 0.0;
    let mut worst_parameter = parameters.first().copied().unwrap_or(0.0);
    for ((point, &parameter), index) in points.iter().zip(parameters).zip(0_usize..) {
        let fitted = eval_curve(curve, parameter)?;
        let error = distance(fitted, *point);
        assert!(error.is_finite(), "non-finite error at sample {index}");
        if error > max_error {
            max_error = error;
            worst_parameter = parameter;
        }
        sum += error;
    }
    let mean_error = if points.is_empty() {
        0.0
    } else {
        sum / f64_from_usize(points.len())
    };
    Ok(FitReport {
        max_error,
        mean_error,
        control_points: curve.ctrl().len(),
        iterations: 0,
        worst_parameter,
        worst_parameter_v: 0.0,
    })
}

fn f64_from_usize(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn uneven_circle(count: usize, radius: f64, x: f64) -> Vec<[f64; 3]> {
    let mut rng = SplitMix64::new(SEED);
    let mut parameters: Vec<f64> = (0..count).map(|_| rng.range(0.0, 1.0)).collect();
    parameters.sort_by(f64::total_cmp);
    parameters[0] = 0.0;
    if let Some(last) = parameters.last_mut() {
        *last = 1.0;
    }
    parameters
        .into_iter()
        .map(|t| {
            let angle = 0.3 + 5.2 * t;
            [x, radius * angle.cos(), radius * angle.sin()]
        })
        .collect()
}

fn sharp_turn_points(count: usize) -> Vec<[f64; 3]> {
    (0..count)
        .map(|index| {
            let t = f64_from_usize(index) / f64_from_usize(count - 1);
            let angle = 0.1 + 6.8 * t;
            let bend = (-18.0 * (t - 0.45) * (t - 0.45)).exp();
            [
                angle.cos() + 0.45 * bend,
                angle.sin() + 0.35 * bend,
                (2.0 * angle).sin() - 0.3 * bend,
            ]
        })
        .collect()
}

fn options(
    degree: usize,
    tolerance: f64,
    min_control_points: usize,
    max_control_points: usize,
) -> FitOpts {
    FitOpts {
        degree,
        parameterization: Parameterization::ChordLength,
        tolerance,
        min_control_points,
        max_control_points,
    }
}

fn json_f64(value: &Value) -> Result<f64, Box<dyn Error>> {
    value
        .as_f64()
        .ok_or_else(|| "fixture value is not an f64".into())
}

fn json_point(value: &Value) -> Result<[f64; 3], Box<dyn Error>> {
    let array = value
        .as_array()
        .ok_or_else(|| "fixture point is not an array".to_string())?;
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
        .ok_or_else(|| "fixture value is not an array".to_string())?
        .iter()
        .map(json_f64)
        .collect()
}

fn json_points(value: &Value) -> Result<Vec<[f64; 3]>, Box<dyn Error>> {
    value
        .as_array()
        .ok_or_else(|| "fixture points are not an array".to_string())?
        .iter()
        .map(json_point)
        .collect()
}

#[test]
fn defaults_match_the_approved_contract() {
    let opts = FitOpts::default();
    assert_eq!(opts.degree, DEFAULT_FIT_DEGREE);
    assert_eq!(opts.parameterization, Parameterization::ChordLength);
    assert_abs(
        opts.tolerance,
        DEFAULT_FIT_TOLERANCE,
        0.0,
        "default tolerance",
    );
    assert_eq!(opts.min_control_points, DEFAULT_FIT_MIN_CONTROL_POINTS);
    assert_eq!(opts.max_control_points, DEFAULT_FIT_MAX_CONTROL_POINTS);
}

#[test]
fn endpoints_are_exact_and_an_axis_aligned_plane_is_preserved() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(41, 3.5, 2.5);
    let input = polyline(points.clone(), false);
    let opts = options(3, 1e-2, 4, 24);
    let (curve, report) = fit_curve(&input, &opts)?;

    let first = points.first().copied().ok_or("no first point")?;
    let last = points.last().copied().ok_or("no last point")?;
    assert_eq!(curve.ctrl().first().copied(), Some(first));
    assert_eq!(curve.ctrl().last().copied(), Some(last));
    for control in curve.ctrl() {
        assert_eq!(control[0], 2.5);
    }
    assert_point_close(eval_curve(&curve, 0.0)?, first, 1e-15, "start");
    assert_point_close(eval_curve(&curve, 1.0)?, last, 1e-15, "end");
    assert!(report.max_error <= opts.tolerance);
    assert_eq!(report.control_points, curve.ctrl().len());
    Ok(())
}

#[test]
fn tilted_plane_is_preserved_to_rounding() -> Result<(), Box<dyn Error>> {
    let points: Vec<[f64; 3]> = (0..41)
        .map(|index| {
            let parameter = f64_from_usize(index) / 40.0;
            let angle = 0.2 + 4.6 * parameter;
            let px = angle.cos();
            let py = 0.8 * (2.0 * angle).sin();
            let pz = f64::midpoint(1.0 - 2.0 * px, py);
            [px, py, pz]
        })
        .collect();
    let input = polyline(points, false);
    let opts = options(3, 1e-2, 4, 24);
    let (curve, _) = fit_curve(&input, &opts)?;

    for (index, control) in curve.ctrl().iter().enumerate() {
        let residual = 2.0 * control[0] - control[1] + 2.0 * control[2] - 1.0;
        assert!(
            residual.abs() <= 1e-10,
            "control {index} plane residual {residual:e}"
        );
    }
    Ok(())
}

#[test]
fn fit_report_matches_recomputed_sample_errors() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(65, 4.0, 0.0);
    let input = polyline(points.clone(), false);
    let opts = options(3, 1e-3, 4, 32);
    let (curve, report) = fit_curve(&input, &opts)?;
    let parameters = chord_parameters_oracle(&points);
    let expected = recompute_report(&curve, &points, &parameters)?;

    assert_close(report.max_error, expected.max_error, 1e-12, "max error");
    assert_close(report.mean_error, expected.mean_error, 1e-12, "mean error");
    assert_eq!(report.control_points, expected.control_points);
    assert_abs(
        report.worst_parameter,
        expected.worst_parameter,
        1e-12,
        "worst parameter",
    );
    assert_eq!(report.worst_parameter_v, 0.0, "curve worst v");
    assert!(report.max_error <= opts.tolerance);
    Ok(())
}

#[test]
fn refinement_increases_control_points_until_tolerance_is_met() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(97, 5.0, 0.0);
    let input = polyline(points, false);
    let opts = options(3, 1e-3, 4, 32);
    let (curve, report) = fit_curve(&input, &opts)?;

    assert!(report.iterations > 1);
    assert_eq!(
        report.control_points,
        4 + 2 * (report.iterations - 1),
        "control counts advance by two"
    );
    assert_eq!(report.control_points, curve.ctrl().len());
    assert!(report.max_error <= opts.tolerance);
    Ok(())
}

#[test]
fn exhausted_budget_returns_tolerance_not_met() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(65, 5.0, 0.0);
    let input = polyline(points, false);
    let opts = options(3, 1e-14, 4, 4);
    let Err(error) = fit_curve(&input, &opts) else {
        return Err("tight budget unexpectedly met tolerance".into());
    };
    match error {
        FitError::ToleranceNotMet { report } => {
            assert_eq!(report.control_points, 4);
            assert_eq!(report.iterations, 1);
            assert!(report.max_error > opts.tolerance);
            assert!(report.max_error.is_finite());
        }
        other => return Err(format!("unexpected error: {other}").into()),
    }
    Ok(())
}

#[test]
fn fixed_budget_uses_one_iteration_and_is_deterministic() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(49, 2.0, -1.0);
    let input = polyline(points, false);
    let opts = options(3, 1.0, 8, 8);
    let first = fit_curve(&input, &opts)?;
    let second = fit_curve(&input, &opts)?;

    assert_eq!(first, second);
    assert_eq!(first.1.iterations, 1);
    assert_eq!(first.1.control_points, 8);
    Ok(())
}

#[test]
fn every_supported_degree_fits_the_same_section_curve() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(41, 3.0, 0.5);
    let input = polyline(points, false);
    for degree in 1..=5 {
        let tolerance = if degree == 1 { 1e-1 } else { 1e-2 };
        let opts = options(degree, tolerance, degree + 1, 24);
        let (curve, report) = fit_curve(&input, &opts)?;
        assert_eq!(curve.degree(), degree);
        assert!(
            report.max_error <= tolerance,
            "degree {degree} missed tolerance"
        );
    }
    Ok(())
}

#[test]
fn centripetal_and_chord_parameterisation_both_fit_sharp_turns() -> Result<(), Box<dyn Error>> {
    let input = polyline(sharp_turn_points(57), false);
    let chord = options(3, 3e-2, 4, 24);
    let centripetal = FitOpts {
        parameterization: Parameterization::Centripetal,
        ..chord
    };
    let (chord_curve, chord_report) = fit_curve(&input, &chord)?;
    let (centripetal_curve, centripetal_report) = fit_curve(&input, &centripetal)?;

    assert!(chord_report.max_error <= chord.tolerance);
    assert!(centripetal_report.max_error <= centripetal.tolerance);
    assert_ne!(chord_curve.ctrl(), centripetal_curve.ctrl());
    Ok(())
}

#[test]
fn closed_polyline_with_matching_first_and_last_points_fits() -> Result<(), Box<dyn Error>> {
    let mut points = uneven_circle(49, 2.5, 1.25);
    let first = points.first().copied().ok_or("no first point")?;
    if let Some(last) = points.last_mut() {
        *last = first;
    }
    let input = polyline(points, true);
    let opts = options(3, 1e-2, 4, 24);
    let (curve, report) = fit_curve(&input, &opts)?;
    assert_eq!(curve.ctrl().first().copied(), Some(first));
    assert_eq!(curve.ctrl().last().copied(), Some(first));
    assert!(report.max_error <= opts.tolerance);
    Ok(())
}

#[test]
fn duplicate_nonfinite_and_extreme_points_are_typed_errors() {
    let opts = options(1, 1e-3, 2, 3);

    let duplicate = polyline(
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        false,
    );
    assert_eq!(
        fit_curve(&duplicate, &opts),
        Err(FitError::DuplicatePoint { index: 1 })
    );

    let non_finite = polyline(
        vec![[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]],
        false,
    );
    assert_eq!(
        fit_curve(&non_finite, &opts),
        Err(FitError::NonFinitePoint { index: 1 })
    );

    let extreme = polyline(
        vec![[-1e308, 0.0, 0.0], [1e308, 0.0, 0.0], [1.0, 0.0, 0.0]],
        false,
    );
    assert_eq!(
        fit_curve(&extreme, &opts),
        Err(FitError::NonFiniteDistance { index: 1 })
    );

    let collapsed = polyline(
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1e-300, 0.0],
            [2.0, 0.0, 0.0],
        ],
        false,
    );
    let opts = options(1, 1e-3, 2, 4);
    assert_eq!(
        fit_curve(&collapsed, &opts),
        Err(FitError::NonIncreasingParameter { index: 2 })
    );
}

#[test]
fn too_few_points_and_invalid_options_are_typed_errors() {
    let one = polyline(vec![[0.0, 0.0, 0.0]], false);
    assert_eq!(
        fit_curve(&one, &FitOpts::default()),
        Err(FitError::TooFewPoints {
            needed: 2,
            available: 1
        })
    );

    let three = polyline(
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        false,
    );
    assert_eq!(
        fit_curve(&three, &FitOpts::default()),
        Err(FitError::TooFewPoints {
            needed: 4,
            available: 3
        })
    );

    for degree in [0, 6] {
        let opts = options(degree, 1e-3, 2, 8);
        assert_eq!(
            fit_curve(&three, &opts),
            Err(FitError::UnsupportedDegree { degree })
        );
    }

    for tolerance in [0.0, -1.0, f64::INFINITY] {
        let opts = options(1, tolerance, 2, 3);
        assert_eq!(
            fit_curve(&three, &opts),
            Err(FitError::InvalidTolerance { tolerance })
        );
    }
    let nan_opts = options(1, f64::NAN, 2, 3);
    assert!(matches!(
        fit_curve(&three, &nan_opts),
        Err(FitError::InvalidTolerance { tolerance }) if tolerance.is_nan()
    ));

    let bad_min = options(3, 1e-3, 3, 8);
    assert_eq!(
        fit_curve(&three, &bad_min),
        Err(FitError::InvalidControlPointBounds { min: 3, max: 8 })
    );

    let bad_max = options(3, 1e-3, 4, 3);
    assert_eq!(
        fit_curve(&three, &bad_max),
        Err(FitError::InvalidControlPointBounds { min: 4, max: 3 })
    );
}

#[test]
fn every_fitted_knot_span_contains_a_data_parameter() -> Result<(), Box<dyn Error>> {
    let points = uneven_circle(73, 3.0, 0.0);
    let input = polyline(points.clone(), false);
    let degree = 3;
    let control_points = 12;
    let opts = options(degree, 1.0, control_points, control_points);
    let (curve, _) = fit_curve(&input, &opts)?;
    let parameters = chord_parameters_oracle(&points);
    let knots = curve.knots();

    for k in degree..control_points {
        let lower = *knots.get(k).ok_or("missing lower knot")?;
        let upper = *knots.get(k + 1).ok_or("missing upper knot")?;
        let mut count = parameters
            .iter()
            .filter(|&&u| lower <= u && u < upper)
            .count();
        if k == control_points - 1 && parameters.last() == Some(&1.0) {
            count += 1;
        }
        assert!(count >= 1, "span {k} = [{lower}, {upper}) is empty");
    }
    Ok(())
}

#[test]
fn scipy_fixture_control_points_match() -> Result<(), Box<dyn Error>> {
    let text = fs::read_to_string("tests/fixtures/fit_scipy.json")?;
    let fixture: Value = serde_json::from_str(&text)?;
    let cases = fixture
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("fixture has no cases")?;

    for case in cases {
        let name = case
            .get("name")
            .and_then(Value::as_str)
            .ok_or("fixture case has no name")?;
        let degree = case
            .get("degree")
            .and_then(Value::as_u64)
            .ok_or("fixture case has no degree")?;
        let degree = usize::try_from(degree)?;
        let n_ctrl = case
            .get("n_ctrl")
            .and_then(Value::as_u64)
            .ok_or("fixture case has no n_ctrl")?;
        let n_ctrl = usize::try_from(n_ctrl)?;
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
        let expected_parameters = json_f64_array(
            case.get("parameters")
                .ok_or("fixture case has no parameters")?,
        )?;
        let expected_knots = json_f64_array(case.get("knots").ok_or("fixture case has no knots")?)?;
        let expected_controls = json_points(
            case.get("control_points")
                .ok_or("fixture case has no control_points")?,
        )?;

        let oracle_parameters = match parameterization {
            Parameterization::ChordLength => chord_parameters_oracle(&points),
            Parameterization::Centripetal => centripetal_parameters_oracle(&points),
        };
        assert_eq!(oracle_parameters.len(), expected_parameters.len(), "{name}");
        for (index, (&actual, &expected)) in oracle_parameters
            .iter()
            .zip(&expected_parameters)
            .enumerate()
        {
            assert_abs(
                actual,
                expected,
                FIXTURE_PARAMETER_TOL,
                &format!("{name} parameter {index}"),
            );
        }

        let input = polyline(points, false);
        let opts = FitOpts {
            degree,
            parameterization,
            tolerance: 1.0,
            min_control_points: n_ctrl,
            max_control_points: n_ctrl,
        };
        let (curve, report) = fit_curve(&input, &opts)?;
        assert_eq!(report.control_points, n_ctrl, "{name}");
        assert_eq!(report.iterations, 1, "{name}");
        assert_eq!(curve.knots().len(), expected_knots.len(), "{name}");
        for (index, (&actual, &expected)) in curve.knots().iter().zip(&expected_knots).enumerate() {
            assert_close(
                actual,
                expected,
                FIXTURE_KNOT_TOL,
                &format!("{name} knot {index}"),
            );
        }
        assert_eq!(curve.ctrl().len(), expected_controls.len(), "{name}");
        for (index, (&actual, &expected)) in curve.ctrl().iter().zip(&expected_controls).enumerate()
        {
            assert_point_close(
                actual,
                expected,
                FIXTURE_CONTROL_TOL,
                &format!("{name} control {index}"),
            );
        }
    }
    Ok(())
}
