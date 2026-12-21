// SPDX-License-Identifier: Apache-2.0

//! P1-09: n-gon splitting and interior curve tests.
//!
//! The gyroid phase cell pins the 8 hexagons -> 48 quads split, midpoint and
//! interior-curve endpoints, shared interior curves, jump ratios, quad corners
//! and boundary curves, determinism and option application. Validation before
//! evaluation, typed failures, defaults, error formatting and Schwarz P/D
//! smoke checks cover the remaining contract.

use std::error::Error;
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use tpms_field::{Arena, Axis, EvalError, ExprError, ExprId, Field, ParamId, Preset};
use tpms_trace::{
    Cell, DEFAULT_SPLIT_BOUNDARY_SAMPLES, DEFAULT_SPLIT_HALF_EDGE_SAMPLES,
    DEFAULT_SPLIT_INTERIOR_SAMPLES, DEFAULT_SPLIT_JOIN_TOLERANCE, DEFAULT_SPLIT_MAX_JUMP_RATIO,
    Dart, Layout, LayoutEdge, LayoutFace, LayoutOpts, LayoutVertex, Plane, Polyline, ProjectError,
    ProjectOpts, QuadFace, SplitError, SplitFace, SplitLayout, SplitOpts, SurfaceSpec,
    build_layout, split_layout,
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

fn missing_parameter_field() -> Result<Field, Box<dyn Error>> {
    let mut arena = Arena::new();
    let x = arena.var(Axis::X);
    let parameter = arena.param(ParamId::new(0));
    let root = arena.add(x, parameter);
    Ok(Field::new(arena, root, Vec::new())?)
}

/// Two parallel sheets `x = +1` and `x = -1` with a zero gradient at `x = 0`.
fn square_field() -> Result<Field, Box<dyn Error>> {
    field_from_root(|arena| {
        let x = arena.var(Axis::X);
        let xx = arena.mul(x, x);
        let one = arena.constant(1.0);
        let negative = arena.neg(one);
        arena.add(xx, negative)
    })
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

fn layout_edge(
    points: &[[f64; 3]],
    start: usize,
    end: usize,
) -> Result<LayoutEdge, Box<dyn Error>> {
    Ok(LayoutEdge {
        start,
        end,
        plane: Plane {
            axis: Axis::X,
            offset: 0.0,
        },
        curve: polyline_from_points(points)?,
        start_tangent: [1.0, 0.0, 0.0],
        end_tangent: [1.0, 0.0, 0.0],
    })
}

/// One triangular face on `x^2 - 1 = 0` whose side 0 passes through
/// `(midpoint_x, 0.5, 0)` at exactly half its arc length. The other two sides
/// lie on the `x = 1` sheet, so the boundary mean projects to that sheet while
/// the interior curve from the centre to midpoint 0 crosses `x = 0`.
fn detour_layout(midpoint_x: f64) -> Result<Layout, Box<dyn Error>> {
    let v0 = [1.0, 0.0, 0.0];
    let v1 = [1.0, 1.0, 0.0];
    let v2 = [1.0, 0.0, 1.0];
    let detour = [midpoint_x, 0.5, 0.0];
    let edges = vec![
        layout_edge(&[v0, detour, v1], 0, 1)?,
        layout_edge(&[v1, v2], 1, 2)?,
        layout_edge(&[v2, v0], 2, 0)?,
    ];
    let darts = vec![
        Dart {
            edge: 0,
            forward: true,
        },
        Dart {
            edge: 1,
            forward: true,
        },
        Dart {
            edge: 2,
            forward: true,
        },
    ];
    Ok(Layout {
        cell: Cell {
            min: [0.0; 3],
            max: [4.0; 3],
        },
        vertices: vec![
            LayoutVertex { point: v0 },
            LayoutVertex { point: v1 },
            LayoutVertex { point: v2 },
        ],
        edges,
        faces: vec![LayoutFace {
            darts,
            sub_box: [0, 0, 0],
        }],
    })
}

fn gyroid_layout() -> Result<(Field, Layout), Box<dyn Error>> {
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
    Ok((field, layout))
}

fn periodic_residual(value: f64, target: f64, period: f64) -> f64 {
    let difference = value - target;
    difference - (difference / period).round() * period
}

/// Returns `(max step, median step, ratio)` for consecutive points.
fn step_stats(points: &[[f64; 3]]) -> Result<(f64, f64, f64), Box<dyn Error>> {
    let mut steps = Vec::new();
    for pair in points.windows(2) {
        let [from, to] = pair else {
            continue;
        };
        let step = distance3(*from, *to);
        if !step.is_finite() {
            return Err("non-finite consecutive step".into());
        }
        steps.push(step);
    }
    if steps.is_empty() {
        return Err("no consecutive steps".into());
    }
    let max_step = steps.iter().copied().fold(0.0_f64, f64::max);
    let mut sorted = steps;
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len();
    let median = if count.is_multiple_of(2) {
        let mid = count / 2;
        let low = *sorted.get(mid - 1).ok_or("missing lower median")?;
        let high = *sorted.get(mid).ok_or("missing upper median")?;
        f64::midpoint(low, high)
    } else {
        *sorted.get(count / 2).ok_or("missing median")?
    };
    if median <= 0.0 {
        return Err("zero median step".into());
    }
    Ok((max_step, median, max_step / median))
}

fn assert_open_polyline(curve: &Polyline, expected_points: usize, context: &str) {
    assert!(!curve.closed, "{context}: boundary must be open");
    assert_eq!(
        curve.points.len(),
        expected_points,
        "{context}: point count"
    );
    assert_eq!(
        curve.arc_lengths.len(),
        expected_points,
        "{context}: arc length count"
    );
    assert!(
        curve
            .points
            .iter()
            .all(|point| point.iter().all(|component| component.is_finite())),
        "{context}: non-finite point"
    );
    assert_eq!(
        curve.arc_lengths.first().copied(),
        Some(0.0),
        "{context}: arc start"
    );
    assert!(
        curve.arc_lengths.windows(2).all(|pair| match pair {
            [low, high] => low <= high,
            _ => true,
        }),
        "{context}: arc lengths must be monotone"
    );
}

fn assert_face_interior(
    split: &SplitLayout,
    face_index: usize,
    face: &SplitFace,
    opts: &SplitOpts,
) -> Result<(), Box<dyn Error>> {
    for side in 0..face.midpoints.len() {
        let interior_index = *face.interior.get(side).ok_or("missing interior index")?;
        let interior = split
            .interior
            .get(interior_index)
            .ok_or("missing interior curve")?;
        assert_eq!(interior.face, face_index);
        assert_eq!(interior.side, side);
        let curve = &interior.curve;
        let context = format!("face {face_index} side {side} interior");
        assert_open_polyline(curve, opts.interior_samples, &context);
        assert_eq!(
            curve.points.first().copied(),
            Some(face.centre),
            "{context}: start"
        );
        let midpoint = *face.midpoints.get(side).ok_or("missing midpoint")?;
        assert_eq!(
            curve.points.last().copied(),
            Some(midpoint),
            "{context}: end"
        );
        let (max_step, median, ratio) = step_stats(&curve.points)?;
        assert!(
            max_step > 0.0 && median > 0.0,
            "{context}: degenerate steps"
        );
        assert!(
            ratio.is_finite() && ratio <= opts.max_jump_ratio,
            "{context}: jump ratio {ratio} exceeds {}",
            opts.max_jump_ratio
        );
    }
    Ok(())
}

fn assert_face_quad(
    split: &SplitLayout,
    face_index: usize,
    face: &SplitFace,
    side: usize,
    quad_index: usize,
    quad: &QuadFace,
    opts: &SplitOpts,
) -> Result<(), Box<dyn Error>> {
    let n = face.midpoints.len();
    let next = (side + 1) % n;
    let previous = (side + n - 1) % n;
    assert_eq!(quad.face, face_index);
    assert_eq!(quad.side, side);
    let corners = quad.corners;
    assert_eq!(corners[0], face.centre, "quad {quad_index}: corner 0");
    assert_eq!(
        corners[1],
        *face.midpoints.get(side).ok_or("missing midpoint k")?,
        "quad {quad_index}: corner 1"
    );
    assert_eq!(
        corners[2],
        *face.midpoints.get(next).ok_or("missing midpoint k+1")?,
        "quad {quad_index}: corner 2"
    );
    assert!(
        corners
            .iter()
            .all(|corner| corner.iter().all(|component| component.is_finite())),
        "quad {quad_index}: non-finite corner"
    );
    let context = format!("quad {quad_index}");
    assert_open_polyline(&quad.c0, opts.interior_samples, &format!("{context} c0"));
    assert_open_polyline(&quad.c1, opts.half_edge_samples, &format!("{context} c1"));
    assert_open_polyline(&quad.d0, opts.interior_samples, &format!("{context} d0"));
    assert_open_polyline(&quad.d1, opts.half_edge_samples, &format!("{context} d1"));
    assert_eq!(quad.c0.points.first().copied(), Some(corners[0]));
    assert_eq!(quad.c0.points.last().copied(), Some(corners[1]));
    assert_eq!(quad.c1.points.first().copied(), Some(corners[2]));
    assert_eq!(quad.c1.points.last().copied(), Some(corners[3]));
    assert_eq!(quad.d0.points.first().copied(), Some(corners[0]));
    assert_eq!(quad.d0.points.last().copied(), Some(corners[2]));
    assert_eq!(quad.d1.points.first().copied(), Some(corners[1]));
    assert_eq!(quad.d1.points.last().copied(), Some(corners[3]));

    let c0_index = *face.interior.get(side).ok_or("missing c0 interior")?;
    let d0_index = *face.interior.get(next).ok_or("missing d0 interior")?;
    let c0 = split
        .interior
        .get(c0_index)
        .ok_or("missing c0 interior curve")?;
    let d0 = split
        .interior
        .get(d0_index)
        .ok_or("missing d0 interior curve")?;
    assert!(Arc::ptr_eq(&quad.c0, &c0.curve));
    assert!(Arc::ptr_eq(&quad.d0, &d0.curve));
    let previous_quad_index = *face.quads.get(previous).ok_or("missing previous")?;
    let previous_quad = split
        .quads
        .get(previous_quad_index)
        .ok_or("missing previous quad")?;
    assert!(
        Arc::ptr_eq(&quad.c0, &previous_quad.d0),
        "quad {quad_index}: c0 must be the previous sibling's d0"
    );
    let next_quad_index = *face.quads.get(next).ok_or("missing next")?;
    let next_quad = split
        .quads
        .get(next_quad_index)
        .ok_or("missing next quad")?;
    assert!(
        Arc::ptr_eq(&quad.d0, &next_quad.c0),
        "quad {quad_index}: d0 must be the next sibling's c0"
    );
    Ok(())
}

fn assert_split_matches_layout(
    split: &SplitLayout,
    opts: &SplitOpts,
) -> Result<(), Box<dyn Error>> {
    assert_eq!(split.faces.len(), split.layout.faces.len());
    let mut quad_total = 0_usize;
    for (face_index, (layout_face, face)) in split
        .layout
        .faces
        .iter()
        .zip(split.faces.iter())
        .enumerate()
    {
        let n = layout_face.darts.len();
        assert!(n >= 3, "face {face_index}: fewer than three sides");
        assert_eq!(face.midpoints.len(), n, "face {face_index}: midpoints");
        assert_eq!(face.interior.len(), n, "face {face_index}: interior");
        assert_eq!(face.quads.len(), n, "face {face_index}: quads");
        assert!(
            face.centre.iter().all(|value| value.is_finite()),
            "face {face_index}: non-finite centre"
        );

        assert_face_interior(split, face_index, face, opts)?;

        for side in 0..n {
            let quad_index = *face.quads.get(side).ok_or("missing quad index")?;
            let quad = split.quads.get(quad_index).ok_or("missing quad")?;
            assert_face_quad(split, face_index, face, side, quad_index, quad, opts)?;
            quad_total += 1;
        }
    }
    assert_eq!(split.quads.len(), quad_total);
    assert_eq!(split.interior.len(), quad_total);
    for interior in &split.interior {
        let mut uses = 0_usize;
        for quad in &split.quads {
            if Arc::ptr_eq(&quad.c0, &interior.curve) || Arc::ptr_eq(&quad.d0, &interior.curve) {
                assert_eq!(
                    quad.face, interior.face,
                    "interior curve shared across faces"
                );
                uses += 1;
            }
        }
        assert_eq!(
            uses, 2,
            "face {} side {}: interior curve must be used by two sibling quads",
            interior.face, interior.side
        );
    }
    Ok(())
}

#[test]
fn gyroid_cell_splits_every_face_into_six_shared_quads() -> Result<(), Box<dyn Error>> {
    let (field, layout) = gyroid_layout()?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = SplitOpts::default();
    let split = split_layout(&spec, &layout, &opts)?;
    assert_eq!(split.layout, layout);
    assert_eq!(split.faces.len(), 8, "gyroid faces");
    assert_eq!(split.interior.len(), 48, "gyroid interior curves");
    assert_eq!(split.quads.len(), 48, "gyroid quads");
    assert_split_matches_layout(&split, &opts)?;

    for (face_index, (layout_face, face)) in split
        .layout
        .faces
        .iter()
        .zip(split.faces.iter())
        .enumerate()
    {
        assert_eq!(layout_face.darts.len(), 6, "face {face_index}: sides");
        assert_eq!(face.midpoints.len(), 6, "face {face_index}: midpoints");
        assert_eq!(face.quads.len(), 6, "face {face_index}: quads");
        for axis in 0..3 {
            let bit = *layout_face.sub_box.get(axis).ok_or("missing sub-box bit")?;
            let expected = if bit == 1 { 1.5 * PI } else { 0.5 * PI };
            let actual = *face.centre.get(axis).ok_or("missing centre coordinate")?;
            let residual = periodic_residual(actual.rem_euclid(TAU), expected, TAU);
            assert!(
                residual.abs() < 1e-3,
                "face {face_index} axis {axis}: centre {actual} is not near the dual-grid point {expected}"
            );
        }
    }

    let mut max_ratio = 0.0_f64;
    for interior in &split.interior {
        let (_, _, ratio) = step_stats(&interior.curve.points)?;
        max_ratio = max_ratio.max(ratio);
    }
    assert!(
        max_ratio < 2.0,
        "gyroid max jump ratio {max_ratio} should stay near the P1-00 prototype value 1.072"
    );

    let custom = SplitOpts {
        boundary_samples: 181,
        interior_samples: 41,
        half_edge_samples: 9,
        ..SplitOpts::default()
    };
    let split_custom = split_layout(&spec, &layout, &custom)?;
    assert_eq!(split_custom.quads.len(), 48);
    assert_split_matches_layout(&split_custom, &custom)?;

    let repeat = split_layout(&spec, &layout, &opts)?;
    assert_eq!(split, repeat, "split must be deterministic");
    Ok(())
}

#[test]
fn schwarz_p_splits_and_schwarz_d_fails_typed() -> Result<(), Box<dyn Error>> {
    let cell = Cell {
        min: [0.0; 3],
        max: [TAU; 3],
    };
    let layout_opts = LayoutOpts::default();

    let p_field = field_for_preset(Preset::SchwarzP)?;
    let p_spec = SurfaceSpec {
        field: &p_field,
        level: 0.0,
        tol: 1e-10,
    };
    let p_layout = build_layout(&p_spec, cell, &layout_opts)?;
    assert!(!p_layout.faces.is_empty(), "Schwarz P: graph has no faces");
    let split_opts = SplitOpts::default();
    let p_split = split_layout(&p_spec, &p_layout, &split_opts)?;
    let expected_quads: usize = p_layout.faces.iter().map(|face| face.darts.len()).sum();
    assert_eq!(
        p_split.quads.len(),
        expected_quads,
        "Schwarz P: one quad per face side"
    );
    assert_split_matches_layout(&p_split, &split_opts)?;
    let repeat = split_layout(&p_spec, &p_layout, &split_opts)?;
    assert_eq!(p_split, repeat, "Schwarz P: determinism");

    // Schwarz D's large triangular faces have a boundary mean far from the
    // level set. The prototype convention therefore rejects them with typed
    // errors instead of emitting sheet-jumping interior curves.
    let d_field = field_for_preset(Preset::SchwarzD)?;
    let d_spec = SurfaceSpec {
        field: &d_field,
        level: 0.0,
        tol: 1e-10,
    };
    let d_layout = build_layout(&d_spec, cell, &layout_opts)?;
    assert!(!d_layout.faces.is_empty(), "Schwarz D: graph has no faces");
    match split_layout(&d_spec, &d_layout, &split_opts) {
        Err(SplitError::CentreProjection {
            face: 0,
            source: ProjectError::Runaway { .. },
        }) => {}
        other => panic!("expected Schwarz D face 0 centre Runaway, got {other:?}"),
    }
    let raised_step = SplitOpts {
        projection: ProjectOpts {
            max_step: 4.0,
            ..ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    match split_layout(&d_spec, &d_layout, &raised_step) {
        Err(SplitError::SheetJump {
            face: 0,
            side: 0,
            ratio,
            limit,
        }) => {
            assert_eq!(limit.to_bits(), raised_step.max_jump_ratio.to_bits());
            assert!(
                ratio.is_finite() && ratio > limit,
                "Schwarz D jump ratio {ratio} should exceed {limit}"
            );
        }
        other => panic!("expected Schwarz D face 0 side 0 SheetJump, got {other:?}"),
    }
    Ok(())
}

fn assert_invalid_split_opts(
    spec: &SurfaceSpec<'_>,
    layout: &Layout,
    label: &str,
    mutate: impl FnOnce(&mut SplitOpts),
) {
    let mut opts = SplitOpts::default();
    mutate(&mut opts);
    let result = split_layout(spec, layout, &opts);
    assert!(
        matches!(result, Err(SplitError::InvalidOptions)),
        "{label}: expected InvalidOptions, got {result:?}"
    );
}

fn assert_invalid_sample_options(spec: &SurfaceSpec<'_>, layout: &Layout) {
    assert_invalid_split_opts(spec, layout, "zero boundary samples", |o| {
        o.boundary_samples = 0;
    });
    assert_invalid_split_opts(spec, layout, "two boundary samples", |o| {
        o.boundary_samples = 2;
    });
    assert_invalid_split_opts(spec, layout, "too many boundary samples", |o| {
        o.boundary_samples = 1_000_001;
    });
    assert_invalid_split_opts(spec, layout, "zero interior samples", |o| {
        o.interior_samples = 0;
    });
    assert_invalid_split_opts(spec, layout, "one interior sample", |o| {
        o.interior_samples = 1;
    });
    assert_invalid_split_opts(spec, layout, "too many interior samples", |o| {
        o.interior_samples = 1_000_001;
    });
    assert_invalid_split_opts(spec, layout, "zero half-edge samples", |o| {
        o.half_edge_samples = 0;
    });
    assert_invalid_split_opts(spec, layout, "one half-edge sample", |o| {
        o.half_edge_samples = 1;
    });
    assert_invalid_split_opts(spec, layout, "too many half-edge samples", |o| {
        o.half_edge_samples = 1_000_001;
    });
}

fn assert_invalid_run_options(spec: &SurfaceSpec<'_>, layout: &Layout) {
    for ratio in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -1.0,
        0.5,
        0.999,
    ] {
        assert_invalid_split_opts(spec, layout, "bad max jump ratio", |o| {
            o.max_jump_ratio = ratio;
        });
    }
    for tolerance in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_invalid_split_opts(spec, layout, "bad join tolerance", |o| {
            o.join_tolerance = tolerance;
        });
    }
    assert_invalid_split_opts(spec, layout, "zero max iterations", |o| {
        o.projection.max_iterations = 0;
    });
    for gradient in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_invalid_split_opts(spec, layout, "bad min gradient", |o| {
            o.projection.min_gradient = gradient;
        });
    }
    for step in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_invalid_split_opts(spec, layout, "bad max step", |o| {
            o.projection.max_step = step;
        });
    }
}

#[test]
fn configuration_and_options_are_validated_before_evaluation() -> Result<(), Box<dyn Error>> {
    let missing = missing_parameter_field()?;
    let spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-6,
    };
    let layout = detour_layout(-0.4)?;

    for level in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec { level, ..spec };
        assert!(
            matches!(
                split_layout(&bad, &layout, &SplitOpts::default()),
                Err(SplitError::InvalidLevel)
            ),
            "level {level:?} must fail validation before evaluation"
        );
    }
    for tol in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let bad = SurfaceSpec { tol, ..spec };
        assert!(
            matches!(
                split_layout(&bad, &layout, &SplitOpts::default()),
                Err(SplitError::InvalidTolerance)
            ),
            "tolerance {tol:?} must fail validation before evaluation"
        );
    }

    assert_invalid_sample_options(&spec, &layout);
    assert_invalid_run_options(&spec, &layout);

    let bad_cells = [
        Cell {
            min: [f64::NAN, 0.0, 0.0],
            max: [4.0; 3],
        },
        Cell {
            min: [0.0; 3],
            max: [4.0, f64::INFINITY, 4.0],
        },
        Cell {
            min: [1.0; 3],
            max: [1.0 + f64::EPSILON; 3],
        },
        Cell {
            min: [4.0, 0.0, 0.0],
            max: [0.0, 4.0, 4.0],
        },
        Cell {
            min: [0.0; 3],
            max: [0.0, 4.0, 4.0],
        },
    ];
    for cell in bad_cells {
        let mut bad_layout = layout.clone();
        bad_layout.cell = cell;
        assert!(
            matches!(
                split_layout(&spec, &bad_layout, &SplitOpts::default()),
                Err(SplitError::InvalidCell)
            ),
            "cell {cell:?} must be rejected before field evaluation"
        );
    }

    // Valid configuration reaches the missing parameter through projection.
    let error = split_layout(&spec, &layout, &SplitOpts::default())
        .err()
        .ok_or("missing parameter field should fail")?;
    assert!(
        matches!(
            &error,
            SplitError::CentreProjection {
                face: 0,
                source: ProjectError::Eval(EvalError::UnknownParam(id)),
            } if id.index() == 0
        ),
        "unexpected error: {error:?}"
    );
    assert!(
        error.source().is_some(),
        "centre projection error must expose its source"
    );
    Ok(())
}

fn assert_degenerate_face_before_evaluation(layout: &Layout, spec: &SurfaceSpec<'_>, label: &str) {
    let result = split_layout(spec, layout, &SplitOpts::default());
    assert!(
        matches!(result, Err(SplitError::DegenerateFace { face: 0 })),
        "{label}: expected DegenerateFace, got {result:?}"
    );
}

#[test]
fn malformed_faces_fail_before_evaluation() -> Result<(), Box<dyn Error>> {
    let missing = missing_parameter_field()?;
    let spec = SurfaceSpec {
        field: &missing,
        level: 0.0,
        tol: 1e-6,
    };
    let base = detour_layout(-0.4)?;

    let mut two_darts = base.clone();
    if let Some(face) = two_darts.faces.get_mut(0) {
        face.darts.pop();
    }
    assert_degenerate_face_before_evaluation(&two_darts, &spec, "digon");

    let mut missing_edge = base.clone();
    if let Some(dart) = missing_edge
        .faces
        .get_mut(0)
        .and_then(|face| face.darts.first_mut())
    {
        dart.edge = 99;
    }
    assert_degenerate_face_before_evaluation(&missing_edge, &spec, "missing edge");

    let mut bad_sub_box = base.clone();
    if let Some(face) = bad_sub_box.faces.get_mut(0) {
        face.sub_box = [2, 0, 0];
    }
    assert_degenerate_face_before_evaluation(&bad_sub_box, &spec, "sub-box bit");

    let mut short_curve = base.clone();
    if let Some(edge) = short_curve.edges.get_mut(0) {
        edge.curve = Polyline {
            points: vec![[1.0, 0.0, 0.0]],
            arc_lengths: vec![0.0],
            closed: false,
        };
    }
    assert_degenerate_face_before_evaluation(&short_curve, &spec, "one-point curve");

    let mut non_finite = base.clone();
    if let Some(point) = non_finite
        .edges
        .get_mut(1)
        .and_then(|edge| edge.curve.points.get_mut(1))
    {
        point[0] = f64::NAN;
    }
    assert_degenerate_face_before_evaluation(&non_finite, &spec, "non-finite point");

    let mut zero_length = base.clone();
    if let Some(edge) = zero_length.edges.get_mut(1) {
        edge.curve = polyline_from_points(&[[1.0, 1.0, 0.0], [1.0, 1.0, 0.0]])?;
    }
    assert_degenerate_face_before_evaluation(&zero_length, &spec, "zero-length dart");

    let mut wrong_arc_lengths = base;
    if let Some(edge) = wrong_arc_lengths.edges.get_mut(0) {
        edge.curve.arc_lengths.pop();
    }
    assert_degenerate_face_before_evaluation(&wrong_arc_lengths, &spec, "arc length mismatch");
    Ok(())
}

#[test]
fn projection_failures_are_typed_values() -> Result<(), Box<dyn Error>> {
    let field = square_field()?;
    let layout = detour_layout(-0.4)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };

    let one_iteration = SplitOpts {
        projection: ProjectOpts {
            max_iterations: 1,
            ..ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    match split_layout(&spec, &layout, &one_iteration) {
        Err(SplitError::CentreProjection {
            face: 0,
            source: ProjectError::MaxIterations { iterations, .. },
        }) => assert_eq!(iterations, 1),
        other => panic!("expected centre MaxIterations, got {other:?}"),
    }

    let huge_gradient = SplitOpts {
        projection: ProjectOpts {
            min_gradient: 1e9,
            ..ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    match split_layout(&spec, &layout, &huge_gradient) {
        Err(SplitError::CentreProjection {
            face: 0,
            source: ProjectError::GradientTooSmall { .. },
        }) => {}
        other => panic!("expected centre GradientTooSmall, got {other:?}"),
    }

    let tiny_step = SplitOpts {
        projection: ProjectOpts {
            max_step: 1e-9,
            ..ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    match split_layout(&spec, &layout, &tiny_step) {
        Err(SplitError::CentreProjection {
            face: 0,
            source: ProjectError::Runaway { .. },
        }) => {}
        other => panic!("expected centre Runaway, got {other:?}"),
    }
    Ok(())
}

#[test]
fn interior_projection_failure_reports_face_side_and_sample() -> Result<(), Box<dyn Error>> {
    let field = square_field()?;
    let layout = detour_layout(-1.0)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = SplitOpts {
        projection: ProjectOpts {
            max_step: 1000.0,
            ..ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    let error = split_layout(&spec, &layout, &opts)
        .err()
        .ok_or("interior chord through the fold should fail")?;
    match &error {
        SplitError::InteriorProjection {
            face: 0,
            side: 0,
            sample: 60,
            source: ProjectError::GradientTooSmall { gradient_norm, .. },
        } => assert!(*gradient_norm < opts.projection.min_gradient),
        other => panic!("expected InteriorProjection at sample 60, got {other:?}"),
    }
    assert!(
        error.source().is_some(),
        "interior projection error must expose its source"
    );
    Ok(())
}

#[test]
fn interior_sheet_jumps_are_rejected() -> Result<(), Box<dyn Error>> {
    let field = square_field()?;
    let layout = detour_layout(-0.4)?;
    let spec = SurfaceSpec {
        field: &field,
        level: 0.0,
        tol: 1e-10,
    };
    let opts = SplitOpts {
        projection: ProjectOpts {
            max_step: 1000.0,
            ..ProjectOpts::default()
        },
        ..SplitOpts::default()
    };
    match split_layout(&spec, &layout, &opts) {
        Err(SplitError::SheetJump {
            face: 0,
            side: 0,
            ratio,
            limit,
        }) => {
            assert_eq!(limit.to_bits(), opts.max_jump_ratio.to_bits());
            assert!(
                ratio.is_finite() && ratio > limit,
                "jump ratio {ratio} must exceed limit {limit}"
            );
        }
        other => panic!("expected SheetJump on the synthetic detour, got {other:?}"),
    }

    let (gyroid_field, gyroid_layout) = gyroid_layout()?;
    let gyroid_spec = SurfaceSpec {
        field: &gyroid_field,
        level: 0.0,
        tol: 1e-10,
    };
    let tight = SplitOpts {
        max_jump_ratio: 1.0,
        ..SplitOpts::default()
    };
    match split_layout(&gyroid_spec, &gyroid_layout, &tight) {
        Err(SplitError::SheetJump {
            face: 0,
            side: 0,
            ratio,
            limit,
        }) => {
            assert_eq!(limit.to_bits(), 1.0_f64.to_bits());
            assert!(ratio > 1.0, "gyroid ratio {ratio} should exceed 1.0");
        }
        other => panic!("expected tight gyroid jump rejection, got {other:?}"),
    }
    Ok(())
}

#[test]
fn split_error_display_and_sources_are_stable() {
    let errors = [
        SplitError::InvalidLevel,
        SplitError::InvalidTolerance,
        SplitError::InvalidOptions,
        SplitError::InvalidCell,
        SplitError::DegenerateFace { face: 0 },
        SplitError::CentreProjection {
            face: 0,
            source: ProjectError::InvalidLevel,
        },
        SplitError::InteriorProjection {
            face: 0,
            side: 1,
            sample: 5,
            source: ProjectError::InvalidTolerance,
        },
        SplitError::SheetJump {
            face: 0,
            side: 0,
            ratio: 9.5,
            limit: 4.0,
        },
    ];
    for (index, error) in errors.iter().enumerate() {
        assert!(
            !error.to_string().is_empty(),
            "split error {index} has empty Display"
        );
        let expected_source = matches!(
            error,
            SplitError::CentreProjection { .. } | SplitError::InteriorProjection { .. }
        );
        assert_eq!(
            error.source().is_some(),
            expected_source,
            "split error {index}: source presence"
        );
    }
    let jump = SplitError::SheetJump {
        face: 2,
        side: 1,
        ratio: 9.5,
        limit: 4.0,
    };
    let message = jump.to_string();
    assert!(
        message.contains("face 2") && message.contains("side 1"),
        "unexpected SheetJump display: {message}"
    );
}

#[test]
fn split_defaults_are_stable() {
    assert_eq!(DEFAULT_SPLIT_BOUNDARY_SAMPLES, 721);
    assert_eq!(DEFAULT_SPLIT_INTERIOR_SAMPLES, 121);
    assert_eq!(DEFAULT_SPLIT_HALF_EDGE_SAMPLES, 65);
    assert_eq!(DEFAULT_SPLIT_MAX_JUMP_RATIO.to_bits(), 4.0_f64.to_bits());
    assert_eq!(DEFAULT_SPLIT_JOIN_TOLERANCE.to_bits(), 1e-6_f64.to_bits());
    assert_eq!(
        SplitOpts::default(),
        SplitOpts {
            boundary_samples: DEFAULT_SPLIT_BOUNDARY_SAMPLES,
            interior_samples: DEFAULT_SPLIT_INTERIOR_SAMPLES,
            half_edge_samples: DEFAULT_SPLIT_HALF_EDGE_SAMPLES,
            max_jump_ratio: DEFAULT_SPLIT_MAX_JUMP_RATIO,
            join_tolerance: DEFAULT_SPLIT_JOIN_TOLERANCE,
            projection: ProjectOpts::default(),
        }
    );
}
