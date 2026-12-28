// SPDX-License-Identifier: Apache-2.0

//! Builds the physical-millimetre field from a preset or a phase formula.

use std::f64::consts::TAU;

use tpms_field::{Arena, ExprId, Field, Node, print_expression};

use crate::args::{FieldChoice, preset_id};

/// Field, canonical formula and parameter table ready for the pipeline.
#[derive(Debug)]
pub struct PreparedField {
    /// Field in physical millimetres with symbolic gradients.
    pub field: Field,
    /// `"preset"` or `"formula"`.
    pub source_kind: &'static str,
    /// Lowercase preset identifier when the source is a preset.
    pub preset: Option<&'static str>,
    /// Canonical phase-coordinate formula source.
    pub formula: String,
    /// Printed expression after the phase-to-millimetre substitution.
    pub physical_expression: String,
    /// Bound parameters in formula first-occurrence order.
    pub parameters: Vec<(String, f64)>,
}

fn child(mapped: &[ExprId], id: ExprId) -> Result<ExprId, String> {
    mapped
        .get(id.index())
        .copied()
        .ok_or_else(|| String::from("expression child is outside the mapped prefix"))
}

fn map_node(
    node: Node,
    out: &mut Arena,
    mapped: &[ExprId],
    scale: ExprId,
) -> Result<ExprId, String> {
    match node {
        Node::Const(bits) => Ok(out.constant(f64::from_bits(bits))),
        Node::Var(axis) => {
            let variable = out.var(axis);
            Ok(out.mul(scale, variable))
        }
        Node::Param(id) => Ok(out.param(id)),
        Node::Add(lhs, rhs) => Ok(out.add(child(mapped, lhs)?, child(mapped, rhs)?)),
        Node::Mul(lhs, rhs) => Ok(out.mul(child(mapped, lhs)?, child(mapped, rhs)?)),
        Node::Neg(value) => Ok(out.neg(child(mapped, value)?)),
        Node::Powi(base, exponent) => Ok(out.powi(child(mapped, base)?, exponent)),
        Node::Sin(value) => Ok(out.sin(child(mapped, value)?)),
        Node::Cos(value) => Ok(out.cos(child(mapped, value)?)),
        Node::Exp(value) => Ok(out.exp(child(mapped, value)?)),
        Node::Abs(value) => Ok(out.abs(child(mapped, value)?)),
        Node::Sign(value) => Ok(out.sign(child(mapped, value)?)),
        Node::Min(lhs, rhs) => Ok(out.min(child(mapped, lhs)?, child(mapped, rhs)?)),
        Node::Max(lhs, rhs) => Ok(out.max(child(mapped, lhs)?, child(mapped, rhs)?)),
    }
}

/// Rebuilds the arena prefix up to `root` with `X = k * x` per phase axis.
fn map_physical(source: &Arena, root: ExprId, phase_scale: f64) -> Result<(Arena, ExprId), String> {
    let nodes = source
        .nodes()
        .get(..=root.index())
        .ok_or_else(|| String::from("expression root is outside the arena"))?;
    let mut out = Arena::new();
    let scale = out.constant(phase_scale);
    let mut mapped = Vec::with_capacity(nodes.len());
    for node in nodes {
        let id = map_node(*node, &mut out, &mapped, scale)?;
        mapped.push(id);
    }
    let physical_root = mapped
        .get(root.index())
        .copied()
        .ok_or_else(|| String::from("mapped expression root is missing"))?;
    Ok((out, physical_root))
}

fn bind_parameters(names: &[String], bindings: &[(String, f64)]) -> Result<Vec<f64>, String> {
    for (name, _) in bindings {
        if !names.iter().any(|candidate| candidate == name) {
            return Err(format!("unknown parameter `{name}` in --param"));
        }
    }
    let mut values = Vec::with_capacity(names.len());
    for name in names {
        let value = bindings
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, value)| *value)
            .ok_or_else(|| {
                format!("missing value for parameter `{name}`; pass --param {name}=...")
            })?;
        values.push(value);
    }
    Ok(values)
}

/// Prepares a physical field on the cubic cell `[0, L]^3` for `choice`.
pub fn prepare_field(
    choice: &FieldChoice,
    bindings: &[(String, f64)],
    cell_size: f64,
) -> Result<PreparedField, String> {
    let mut source = Arena::new();
    let (root, names, formula, source_kind, preset) = match choice {
        FieldChoice::Preset(preset) => {
            if let Some((name, _)) = bindings.first() {
                return Err(format!(
                    "unknown parameter `{name}` in --param; preset `{}` has no parameters",
                    preset_id(*preset)
                ));
            }
            let root = preset.build(&mut source);
            (
                root,
                Vec::new(),
                String::from(preset.formula()),
                "preset",
                Some(preset_id(*preset)),
            )
        }
        FieldChoice::Formula(text) => {
            let parsed = tpms_field::parse(&mut source, text)
                .map_err(|error| format!("invalid formula: {error}"))?;
            let names = parsed.parameters().to_vec();
            (parsed.root(), names, text.clone(), "formula", None)
        }
    };
    let values = bind_parameters(&names, bindings)?;
    let parameters = names.iter().cloned().zip(values.iter().copied()).collect();
    let phase_scale = TAU / cell_size;
    let (physical_arena, physical_root) = map_physical(&source, root, phase_scale)?;
    let physical_expression = print_expression(&physical_arena, physical_root, &names)
        .map_err(|error| format!("cannot print physical expression: {error}"))?;
    let field = Field::new(physical_arena, physical_root, values)
        .map_err(|error| format!("cannot build field: {error}"))?;
    Ok(PreparedField {
        field,
        source_kind,
        preset,
        formula,
        physical_expression,
        parameters,
    })
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::prepare_field;
    use crate::args::FieldChoice;
    use tpms_field::Preset;

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1e-12,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn preset_is_mapped_to_physical_millimetres() {
        let prepared =
            prepare_field(&FieldChoice::Preset(Preset::SchwarzP), &[], 10.0).expect("prepare");
        assert_eq!(prepared.source_kind, "preset");
        assert_eq!(prepared.preset, Some("schwarz-p"));
        assert_eq!(prepared.parameters, Vec::<(String, f64)>::new());
        let value = prepared
            .field
            .eval([2.5, 0.0, 0.0])
            .expect("physical field evaluation");
        assert_close(value, 2.0);
        let gradient = prepared
            .field
            .grad([2.5, 0.0, 0.0])
            .expect("physical field gradient");
        assert_close(gradient[0], -TAU / 10.0);
        assert_close(gradient[1], 0.0);
        assert_close(gradient[2], 0.0);
    }

    #[test]
    fn formula_parameters_are_bound_in_first_occurrence_order() {
        let prepared = prepare_field(
            &FieldChoice::Formula(String::from("a * sin(x) + b")),
            &[(String::from("b"), 1.0), (String::from("a"), 2.0)],
            10.0,
        )
        .expect("prepare");
        assert_eq!(
            prepared.parameters,
            vec![(String::from("a"), 2.0), (String::from("b"), 1.0)]
        );
        let value = prepared.field.eval([2.5, 0.0, 0.0]).expect("evaluate");
        assert_close(value, 3.0);
        assert!(
            prepared
                .physical_expression
                .contains("0.6283185307179586 * x"),
            "{}",
            prepared.physical_expression
        );
    }

    #[test]
    fn reports_missing_unknown_and_preset_parameters() {
        let formula = FieldChoice::Formula(String::from("a * sin(x)"));
        let missing = prepare_field(&formula, &[], 10.0).expect_err("missing parameter");
        assert!(missing.contains("missing value for parameter `a`"));
        let unknown = prepare_field(
            &formula,
            &[(String::from("a"), 1.0), (String::from("extra"), 2.0)],
            10.0,
        )
        .expect_err("unknown parameter");
        assert!(unknown.contains("unknown parameter `extra`"));
        let preset = prepare_field(
            &FieldChoice::Preset(Preset::Gyroid),
            &[(String::from("a"), 1.0)],
            10.0,
        )
        .expect_err("preset parameter");
        assert!(preset.contains("unknown parameter `a`"));
    }
}
