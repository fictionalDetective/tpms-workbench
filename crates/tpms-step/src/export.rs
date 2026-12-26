// SPDX-License-Identifier: Apache-2.0

//! Internal STEP AP242/AP214 B-rep entity graph emission (D-029, N8).

use tpms_brep::{Brep, BrepError, EdgeUse, Face, FaceGeometry, Plane, validate_brep};

use crate::error::StepError;
use crate::value::{EntityId, StepValue};
use crate::writer::{StepOptions, StepSchema, StepWriter};

const SHAPE_ORIGIN: [f64; 3] = [0.0, 0.0, 0.0];
const SHAPE_AXIS: [f64; 3] = [0.0, 0.0, 1.0];
const SHAPE_REFERENCE: [f64; 3] = [1.0, 0.0, 0.0];
const COORDINATE_AXES: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Emits a validated [`Brep`] as deterministic AP242 or AP214 STEP text.
///
/// `options.uncertainty` is validated first, then the B-rep is checked with
/// [`validate_brep`] before any geometry is emitted. The entity graph follows
/// the fixed order in D-029/N8: product context, millimetre/radian/uncertainty
/// geometric context, vertices, edges, faces, closed shells/solids, identity
/// shape placement and the shape-definition link. Orientation tags and loop
/// orders are copied from the B-rep and never flipped.
///
/// # Errors
///
/// Returns [`StepError::InvalidUncertainty`] for invalid options,
/// [`StepError::InvalidBrep`] when the B-rep validator fails, or any writer
/// or built-in self-check error encountered while emitting the graph.
pub fn write_step(brep: &Brep, options: &StepOptions) -> Result<String, StepError> {
    let mut writer = StepWriter::new(options)?;
    validate_brep(brep).map_err(|source| StepError::InvalidBrep { source })?;
    let product_definition_shape = emit_product_chain(&mut writer, options)?;
    let context = emit_geometric_context(&mut writer, options)?;
    let (point_ids, vertex_ids) = emit_vertices(&mut writer, brep)?;
    let edge_curve_ids = emit_edges(&mut writer, brep, &point_ids, &vertex_ids)?;
    let face_ids = emit_faces(&mut writer, brep, &edge_curve_ids)?;
    let solid_ids = emit_shells(&mut writer, brep, &face_ids)?;
    emit_shape(&mut writer, &solid_ids, product_definition_shape, context)?;
    writer.finish()
}

fn invalid_topology() -> StepError {
    StepError::InvalidBrep {
        source: BrepError::TopologyMismatch,
    }
}

fn index_error() -> StepError {
    StepError::InvalidBrep {
        source: BrepError::IndexOverflow,
    }
}

fn text(value: &str) -> StepValue {
    StepValue::Text(value.to_owned())
}

fn enumeration(name: &str) -> StepValue {
    StepValue::Enumeration(name.to_owned())
}

fn flag(value: bool) -> StepValue {
    enumeration(if value { "T" } else { "F" })
}

fn reference(id: EntityId) -> StepValue {
    StepValue::Reference(id)
}

fn ref_list(ids: &[EntityId]) -> StepValue {
    StepValue::List(ids.iter().copied().map(StepValue::Reference).collect())
}

fn point_list(point: [f64; 3]) -> StepValue {
    StepValue::List(point.into_iter().map(StepValue::Real).collect())
}

fn integer(value: usize) -> Result<StepValue, StepError> {
    i64::try_from(value)
        .map(StepValue::Integer)
        .map_err(|_| index_error())
}

fn add_point(writer: &mut StepWriter, point: [f64; 3]) -> Result<EntityId, StepError> {
    writer.add_entity("CARTESIAN_POINT", &[text(""), point_list(point)])
}

fn emit_product_chain(
    writer: &mut StepWriter,
    options: &StepOptions,
) -> Result<EntityId, StepError> {
    let (context_label, protocol, year) = match options.schema {
        StepSchema::Ap242 => (
            "Managed model based 3d engineering",
            "ap242_managed_model_based_3d_engineering",
            2014_i64,
        ),
        StepSchema::Ap214 => (
            "core data for automotive mechanical design processes",
            "automotive_design",
            2000_i64,
        ),
    };
    let application_context = writer.add_entity("APPLICATION_CONTEXT", &[text(context_label)])?;
    writer.add_entity(
        "APPLICATION_PROTOCOL_DEFINITION",
        &[
            text("international standard"),
            text(protocol),
            StepValue::Integer(year),
            reference(application_context),
        ],
    )?;
    let product_context = writer.add_entity(
        "PRODUCT_CONTEXT",
        &[text(""), reference(application_context), text("mechanical")],
    )?;
    let product = writer.add_entity(
        "PRODUCT",
        &[
            text(&options.file_name),
            text(&options.description),
            text(""),
            StepValue::List(vec![reference(product_context)]),
        ],
    )?;
    let formation = writer.add_entity(
        "PRODUCT_DEFINITION_FORMATION",
        &[text(""), text(""), reference(product)],
    )?;
    let definition_context = writer.add_entity(
        "PRODUCT_DEFINITION_CONTEXT",
        &[
            text("part definition"),
            reference(application_context),
            text("design"),
        ],
    )?;
    let product_definition = writer.add_entity(
        "PRODUCT_DEFINITION",
        &[
            text("design"),
            text(""),
            reference(formation),
            reference(definition_context),
        ],
    )?;
    let product_definition_shape = writer.add_entity(
        "PRODUCT_DEFINITION_SHAPE",
        &[text(""), text(""), reference(product_definition)],
    )?;
    writer.add_entity(
        "PRODUCT_RELATED_PRODUCT_CATEGORY",
        &[
            text("part"),
            StepValue::Omitted,
            StepValue::List(vec![reference(product)]),
        ],
    )?;
    Ok(product_definition_shape)
}

fn emit_geometric_context(
    writer: &mut StepWriter,
    options: &StepOptions,
) -> Result<EntityId, StepError> {
    let no_args: &[StepValue] = &[];
    let length_unit = writer.add_complex_entity(&[
        ("LENGTH_UNIT", no_args),
        ("NAMED_UNIT", &[StepValue::Derived]),
        ("SI_UNIT", &[enumeration("MILLI"), enumeration("METRE")]),
    ])?;
    let plane_angle_unit = writer.add_complex_entity(&[
        ("NAMED_UNIT", &[StepValue::Derived]),
        ("PLANE_ANGLE_UNIT", no_args),
        ("SI_UNIT", &[StepValue::Omitted, enumeration("RADIAN")]),
    ])?;
    let solid_angle_unit = writer.add_complex_entity(&[
        ("NAMED_UNIT", &[StepValue::Derived]),
        ("SI_UNIT", &[StepValue::Omitted, enumeration("STERADIAN")]),
        ("SOLID_ANGLE_UNIT", no_args),
    ])?;
    let uncertainty = writer.add_entity(
        "UNCERTAINTY_MEASURE_WITH_UNIT",
        &[
            StepValue::Typed {
                name: String::from("LENGTH_MEASURE"),
                value: Box::new(StepValue::Real(options.uncertainty)),
            },
            reference(length_unit),
            text("distance_accuracy_value"),
            text("confusion accuracy"),
        ],
    )?;
    writer.add_complex_entity(&[
        ("GEOMETRIC_REPRESENTATION_CONTEXT", &[StepValue::Integer(3)]),
        (
            "GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT",
            &[StepValue::List(vec![reference(uncertainty)])],
        ),
        (
            "GLOBAL_UNIT_ASSIGNED_CONTEXT",
            &[StepValue::List(vec![
                reference(length_unit),
                reference(plane_angle_unit),
                reference(solid_angle_unit),
            ])],
        ),
        (
            "REPRESENTATION_CONTEXT",
            &[text(""), text("3D Context with UNIT and UNCERTAINTY")],
        ),
    ])
}

fn emit_vertices(
    writer: &mut StepWriter,
    brep: &Brep,
) -> Result<(Vec<EntityId>, Vec<EntityId>), StepError> {
    let mut points = Vec::with_capacity(brep.vertices.len());
    let mut vertices = Vec::with_capacity(brep.vertices.len());
    for vertex in &brep.vertices {
        let point = add_point(writer, vertex.point)?;
        let vertex_id = writer.add_entity("VERTEX_POINT", &[text(""), reference(point)])?;
        points.push(point);
        vertices.push(vertex_id);
    }
    Ok((points, vertices))
}

fn compress_knots(knots: &[f64]) -> Result<(StepValue, StepValue), StepError> {
    let mut compressed: Vec<(f64, i64)> = Vec::new();
    for &knot in knots {
        if let Some((last, multiplicity)) = compressed.last_mut()
            && (*last).partial_cmp(&knot) == Some(std::cmp::Ordering::Equal)
        {
            *multiplicity = multiplicity.checked_add(1).ok_or_else(index_error)?;
            continue;
        }
        compressed.push((knot, 1));
    }
    let multiplicities = StepValue::List(
        compressed
            .iter()
            .map(|&(_, multiplicity)| StepValue::Integer(multiplicity))
            .collect(),
    );
    let unique = StepValue::List(
        compressed
            .iter()
            .map(|&(knot, _)| StepValue::Real(knot))
            .collect(),
    );
    Ok((multiplicities, unique))
}

fn emit_edges(
    writer: &mut StepWriter,
    brep: &Brep,
    vertex_points: &[EntityId],
    vertex_ids: &[EntityId],
) -> Result<Vec<EntityId>, StepError> {
    let mut edge_curve_ids = Vec::with_capacity(brep.edges.len());
    for edge in &brep.edges {
        let start_point = vertex_points
            .get(edge.start)
            .copied()
            .ok_or_else(invalid_topology)?;
        let end_point = vertex_points
            .get(edge.end)
            .copied()
            .ok_or_else(invalid_topology)?;
        let start_vertex = vertex_ids
            .get(edge.start)
            .copied()
            .ok_or_else(invalid_topology)?;
        let end_vertex = vertex_ids
            .get(edge.end)
            .copied()
            .ok_or_else(invalid_topology)?;
        let controls = edge.curve.ctrl();
        let last_index = controls
            .len()
            .checked_sub(1)
            .filter(|&last| last > 0)
            .ok_or_else(invalid_topology)?;
        let mut control_ids = Vec::with_capacity(controls.len());
        for (control_index, &control) in controls.iter().enumerate() {
            let id = if control_index == 0 {
                start_point
            } else if control_index == last_index {
                end_point
            } else {
                add_point(writer, control)?
            };
            control_ids.push(id);
        }
        let (multiplicities, knots) = compress_knots(edge.curve.knots())?;
        let curve = writer.add_entity(
            "B_SPLINE_CURVE_WITH_KNOTS",
            &[
                text(""),
                integer(edge.curve.degree())?,
                ref_list(&control_ids),
                enumeration("UNSPECIFIED"),
                flag(false),
                flag(false),
                multiplicities,
                knots,
                enumeration("UNSPECIFIED"),
            ],
        )?;
        edge_curve_ids.push(writer.add_entity(
            "EDGE_CURVE",
            &[
                text(""),
                reference(start_vertex),
                reference(end_vertex),
                reference(curve),
                flag(true),
            ],
        )?);
    }
    Ok(edge_curve_ids)
}

fn plane_reference_direction(normal: [f64; 3], face_index: usize) -> Result<[f64; 3], StepError> {
    let mut axis_index = 0_usize;
    for candidate in 1..3 {
        let current_abs = normal[axis_index].abs();
        if normal[candidate].abs() < current_abs {
            axis_index = candidate;
        }
    }
    let axis = COORDINATE_AXES
        .get(axis_index)
        .copied()
        .ok_or_else(invalid_topology)?;
    let cross = [
        axis[1] * normal[2] - axis[2] * normal[1],
        axis[2] * normal[0] - axis[0] * normal[2],
        axis[0] * normal[1] - axis[1] * normal[0],
    ];
    let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if !length.is_finite() || length == 0.0 {
        return Err(StepError::InvalidBrep {
            source: BrepError::InvalidPlaneNormal { face: face_index },
        });
    }
    Ok([cross[0] / length, cross[1] / length, cross[2] / length])
}

fn emit_plane(
    writer: &mut StepWriter,
    plane: &Plane,
    face_index: usize,
) -> Result<EntityId, StepError> {
    let origin = add_point(writer, plane.origin)?;
    let axis = writer.add_entity("DIRECTION", &[text(""), point_list(plane.normal)])?;
    let reference_direction = plane_reference_direction(plane.normal, face_index)?;
    let ref_direction =
        writer.add_entity("DIRECTION", &[text(""), point_list(reference_direction)])?;
    let placement = writer.add_entity(
        "AXIS2_PLACEMENT_3D",
        &[
            text(""),
            reference(origin),
            reference(axis),
            reference(ref_direction),
        ],
    )?;
    writer.add_entity("PLANE", &[text(""), reference(placement)])
}

fn emit_face_geometry(
    writer: &mut StepWriter,
    face: &Face,
    face_index: usize,
) -> Result<EntityId, StepError> {
    match &face.geometry {
        FaceGeometry::Plane(plane) => emit_plane(writer, plane, face_index),
        FaceGeometry::BSpline(surface) => {
            let grid = surface.ctrl();
            let rows = grid.rows();
            let cols = grid.cols();
            if rows == 0 || cols == 0 {
                return Err(invalid_topology());
            }
            let mut control_rows = Vec::with_capacity(rows);
            for row in 0..rows {
                let mut row_ids = Vec::with_capacity(cols);
                for col in 0..cols {
                    let point = grid.get(row, col).ok_or_else(invalid_topology)?;
                    row_ids.push(add_point(writer, point)?);
                }
                control_rows.push(StepValue::List(
                    row_ids.into_iter().map(StepValue::Reference).collect(),
                ));
            }
            let (u_multiplicities, u_knots) = compress_knots(surface.knots_u())?;
            let (v_multiplicities, v_knots) = compress_knots(surface.knots_v())?;
            writer.add_entity(
                "B_SPLINE_SURFACE_WITH_KNOTS",
                &[
                    text(""),
                    integer(surface.deg_u())?,
                    integer(surface.deg_v())?,
                    StepValue::List(control_rows),
                    enumeration("UNSPECIFIED"),
                    flag(false),
                    flag(false),
                    flag(false),
                    u_multiplicities,
                    v_multiplicities,
                    u_knots,
                    v_knots,
                    enumeration("UNSPECIFIED"),
                ],
            )
        }
    }
}

fn emit_loop(
    writer: &mut StepWriter,
    uses: &[EdgeUse],
    edge_curve_ids: &[EntityId],
) -> Result<EntityId, StepError> {
    let mut oriented_ids = Vec::with_capacity(uses.len());
    for edge_use in uses {
        let edge_curve = edge_curve_ids
            .get(edge_use.edge)
            .copied()
            .ok_or_else(invalid_topology)?;
        oriented_ids.push(writer.add_entity(
            "ORIENTED_EDGE",
            &[
                text(""),
                StepValue::Derived,
                StepValue::Derived,
                reference(edge_curve),
                flag(edge_use.forward),
            ],
        )?);
    }
    writer.add_entity("EDGE_LOOP", &[text(""), ref_list(&oriented_ids)])
}

fn emit_bounds(
    writer: &mut StepWriter,
    outer: &[EdgeUse],
    inner: &[Vec<EdgeUse>],
    edge_curve_ids: &[EntityId],
) -> Result<Vec<EntityId>, StepError> {
    let outer_loop = emit_loop(writer, outer, edge_curve_ids)?;
    let mut bounds = vec![writer.add_entity(
        "FACE_OUTER_BOUND",
        &[text(""), reference(outer_loop), flag(true)],
    )?];
    for inner_loop in inner {
        let loop_id = emit_loop(writer, inner_loop, edge_curve_ids)?;
        bounds.push(writer.add_entity("FACE_BOUND", &[text(""), reference(loop_id), flag(true)])?);
    }
    Ok(bounds)
}

fn emit_faces(
    writer: &mut StepWriter,
    brep: &Brep,
    edge_curve_ids: &[EntityId],
) -> Result<Vec<EntityId>, StepError> {
    let mut face_ids = Vec::with_capacity(brep.faces.len());
    for (face_index, face) in brep.faces.iter().enumerate() {
        let geometry = emit_face_geometry(writer, face, face_index)?;
        let bounds = emit_bounds(writer, &face.outer, &face.inner, edge_curve_ids)?;
        face_ids.push(writer.add_entity(
            "ADVANCED_FACE",
            &[
                text(""),
                ref_list(&bounds),
                reference(geometry),
                flag(face.same_sense),
            ],
        )?);
    }
    Ok(face_ids)
}

fn emit_shells(
    writer: &mut StepWriter,
    brep: &Brep,
    face_ids: &[EntityId],
) -> Result<Vec<EntityId>, StepError> {
    let mut solid_ids = Vec::with_capacity(brep.shells.len());
    for shell in &brep.shells {
        let mut shell_faces = Vec::with_capacity(shell.faces.len());
        for &face_index in &shell.faces {
            shell_faces.push(
                face_ids
                    .get(face_index)
                    .copied()
                    .ok_or_else(invalid_topology)?,
            );
        }
        let closed_shell =
            writer.add_entity("CLOSED_SHELL", &[text(""), ref_list(&shell_faces)])?;
        solid_ids
            .push(writer.add_entity("MANIFOLD_SOLID_BREP", &[text(""), reference(closed_shell)])?);
    }
    Ok(solid_ids)
}

fn emit_shape(
    writer: &mut StepWriter,
    solid_ids: &[EntityId],
    product_definition_shape: EntityId,
    geometric_context: EntityId,
) -> Result<(), StepError> {
    let origin = add_point(writer, SHAPE_ORIGIN)?;
    let axis = writer.add_entity("DIRECTION", &[text(""), point_list(SHAPE_AXIS)])?;
    let ref_direction = writer.add_entity("DIRECTION", &[text(""), point_list(SHAPE_REFERENCE)])?;
    let identity = writer.add_entity(
        "AXIS2_PLACEMENT_3D",
        &[
            text(""),
            reference(origin),
            reference(axis),
            reference(ref_direction),
        ],
    )?;
    let mut items = Vec::with_capacity(solid_ids.len().saturating_add(1));
    items.push(reference(identity));
    for &solid in solid_ids {
        items.push(reference(solid));
    }
    let shape_representation = writer.add_entity(
        "ADVANCED_BREP_SHAPE_REPRESENTATION",
        &[
            text(""),
            StepValue::List(items),
            reference(geometric_context),
        ],
    )?;
    writer.add_entity(
        "SHAPE_DEFINITION_REPRESENTATION",
        &[
            reference(product_definition_shape),
            reference(shape_representation),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn inner_loops_emit_face_bound_and_keep_outer_bound() -> TestResult {
        let mut writer = StepWriter::new(&StepOptions::default())?;
        let edge_curve = writer.add_entity("EDGE_CURVE", &[])?;
        let edges = [edge_curve];
        let outer = [
            EdgeUse {
                edge: 0,
                forward: true,
            },
            EdgeUse {
                edge: 0,
                forward: false,
            },
        ];
        let inner = [vec![EdgeUse {
            edge: 0,
            forward: true,
        }]];
        let bounds = emit_bounds(&mut writer, &outer, &inner, &edges)?;
        assert_eq!(bounds.len(), 2);
        let text = writer.finish()?;
        assert!(text.contains("#1=EDGE_CURVE();\n"));
        assert!(text.contains("ORIENTED_EDGE('',*,*,#1,.T.);\n"));
        assert!(text.contains("ORIENTED_EDGE('',*,*,#1,.F.);\n"));
        assert!(text.contains("FACE_OUTER_BOUND('',#4,.T.);\n"));
        assert!(text.contains("FACE_BOUND('',#7,.T.);\n"));
        assert_eq!(
            text.lines()
                .filter(|line| line.contains("=FACE_OUTER_BOUND("))
                .count(),
            1
        );
        assert_eq!(
            text.lines()
                .filter(|line| line.contains("=FACE_BOUND("))
                .count(),
            1
        );
        Ok(())
    }

    #[test]
    fn shells_emit_one_solid_each_in_stored_order() -> TestResult {
        use tpms_brep::Shell;

        let mut writer = StepWriter::new(&StepOptions::default())?;
        let first_face = writer.add_entity("CARTESIAN_POINT", &[])?;
        let second_face = writer.add_entity("CARTESIAN_POINT", &[])?;
        let brep = Brep {
            vertices: Vec::new(),
            edges: Vec::new(),
            faces: Vec::new(),
            shells: vec![Shell { faces: vec![0] }, Shell { faces: vec![1] }],
        };
        let solids = emit_shells(&mut writer, &brep, &[first_face, second_face])?;
        assert_eq!(solids.len(), 2);
        let text = writer.finish()?;
        assert!(text.contains(concat!(
            "#1=CARTESIAN_POINT();\n",
            "#2=CARTESIAN_POINT();\n",
            "#3=CLOSED_SHELL('',(#1));\n",
            "#4=MANIFOLD_SOLID_BREP('',#3);\n",
            "#5=CLOSED_SHELL('',(#2));\n",
            "#6=MANIFOLD_SOLID_BREP('',#5);\n",
        )));
        Ok(())
    }

    #[test]
    fn plane_reference_direction_is_unit_perpendicular_and_deterministic() -> TestResult {
        let normals = [
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
        ];
        for normal in normals {
            let first = plane_reference_direction(normal, 0)?;
            let second = plane_reference_direction(normal, 0)?;
            assert_eq!(first.map(f64::to_bits), second.map(f64::to_bits));
            let dot = first[0] * normal[0] + first[1] * normal[1] + first[2] * normal[2];
            assert!(dot.abs() < 1e-12);
            let norm = (first[0] * first[0] + first[1] * first[1] + first[2] * first[2]).sqrt();
            assert!((norm - 1.0).abs() < 1e-12);
        }
        assert_eq!(
            plane_reference_direction([0.0, 0.0, -1.0], 0)?,
            [0.0, 1.0, 0.0]
        );
        assert_eq!(
            plane_reference_direction([1.0, 0.0, 0.0], 0)?,
            [0.0, 0.0, -1.0]
        );
        assert_eq!(
            plane_reference_direction([0.0, 1.0, 0.0], 0)?,
            [0.0, 0.0, 1.0]
        );
        Ok(())
    }
}
