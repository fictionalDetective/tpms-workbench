// SPDX-License-Identifier: Apache-2.0

//! Deterministic JSON statistics report and human-readable summary.

use std::fmt::Write as _;
use std::path::Path;

use tpms_step::StepSchema;

use crate::pipeline::{ERROR_LIMIT_FORMULA, ExportOutcome, PHASE_MAP, THICKNESS_DEFINITION};

/// Report schema identifier written into every JSON report.
pub const REPORT_SCHEMA: &str = "tpms-cli-report/1";

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if u32::from(other) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(other));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn json_f64(label: &str, value: f64) -> Result<String, String> {
    if !value.is_finite() {
        return Err(format!("report field {label} is not finite: {value}"));
    }
    Ok(format!("{value}"))
}

fn push_indent(out: &mut String, spaces: usize) {
    for _ in 0..spaces {
        out.push(' ');
    }
}

fn push_string(out: &mut String, indent: usize, key: &str, value: &str, comma: bool) {
    push_indent(out, indent);
    out.push_str(&json_string(key));
    out.push_str(": ");
    out.push_str(&json_string(value));
    if comma {
        out.push(',');
    }
    out.push('\n');
}

fn push_raw(out: &mut String, indent: usize, key: &str, raw: &str, comma: bool) {
    push_indent(out, indent);
    out.push_str(&json_string(key));
    out.push_str(": ");
    out.push_str(raw);
    if comma {
        out.push(',');
    }
    out.push('\n');
}

fn push_f64(
    out: &mut String,
    indent: usize,
    key: &str,
    value: f64,
    comma: bool,
) -> Result<(), String> {
    let raw = json_f64(key, value)?;
    push_raw(out, indent, key, &raw, comma);
    Ok(())
}

fn push_usize(out: &mut String, indent: usize, key: &str, value: usize, comma: bool) {
    push_raw(out, indent, key, &value.to_string(), comma);
}

fn push_bool(out: &mut String, indent: usize, key: &str, value: bool, comma: bool) {
    push_raw(
        out,
        indent,
        key,
        if value { "true" } else { "false" },
        comma,
    );
}

fn schema_id(schema: StepSchema) -> &'static str {
    match schema {
        StepSchema::Ap242 => "ap242",
        StepSchema::Ap214 => "ap214",
    }
}

fn write_input(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    out.push_str("  \"input\": {\n");
    push_string(out, 4, "source", outcome.source.kind, true);
    match outcome.source.preset {
        Some(preset) => push_string(out, 4, "preset", preset, true),
        None => push_raw(out, 4, "preset", "null", true),
    }
    push_string(out, 4, "formula", &outcome.source.formula, true);
    push_string(
        out,
        4,
        "physical_expression",
        &outcome.source.physical_expression,
        true,
    );
    if outcome.source.parameters.is_empty() {
        push_raw(out, 4, "parameters", "{}", false);
    } else {
        push_indent(out, 4);
        out.push_str("\"parameters\": {\n");
        let count = outcome.source.parameters.len();
        for (index, (name, value)) in outcome.source.parameters.iter().enumerate() {
            push_f64(out, 6, name, *value, index + 1 < count)?;
        }
        push_indent(out, 4);
        out.push_str("}\n");
    }
    out.push_str("  },\n");
    Ok(())
}

fn write_cell(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    out.push_str("  \"cell\": {\n");
    push_f64(out, 4, "size_mm", outcome.cell_size, true)?;
    let zero = json_f64("min_mm", 0.0)?;
    push_raw(out, 4, "min_mm", &format!("[{zero}, {zero}, {zero}]"), true);
    let length = json_f64("max_mm", outcome.cell_size)?;
    push_raw(
        out,
        4,
        "max_mm",
        &format!("[{length}, {length}, {length}]"),
        true,
    );
    push_string(out, 4, "phase_map", PHASE_MAP, true);
    push_f64(
        out,
        4,
        "phase_scale_mm_per_radian",
        outcome.phase_scale,
        false,
    )?;
    out.push_str("  },\n");
    Ok(())
}

fn write_sheet(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    out.push_str("  \"sheet\": {\n");
    push_string(out, 4, "mode", "field_offset", true);
    push_f64(out, 4, "level", outcome.level, true)?;
    push_f64(out, 4, "thickness", outcome.thickness, true)?;
    push_f64(
        out,
        4,
        "minus_level",
        outcome.level - outcome.thickness,
        true,
    )?;
    push_f64(
        out,
        4,
        "plus_level",
        outcome.level + outcome.thickness,
        true,
    )?;
    push_bool(out, 4, "approximate_wall_thickness", true, false);
    out.push_str("  },\n");
    Ok(())
}

fn write_fit(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    out.push_str("  \"fit\": {\n");
    push_usize(out, 4, "degree", outcome.fit.degree, true);
    push_f64(out, 4, "tolerance_mm", outcome.fit.tolerance_mm, true)?;
    push_f64(out, 4, "error_limit_mm", outcome.fit.error_limit_mm, true)?;
    push_string(out, 4, "error_limit_formula", ERROR_LIMIT_FORMULA, true);
    push_f64(
        out,
        4,
        "minus_max_error_mm",
        outcome.fit.minus_max_error_mm,
        true,
    )?;
    push_f64(
        out,
        4,
        "plus_max_error_mm",
        outcome.fit.plus_max_error_mm,
        true,
    )?;
    push_f64(out, 4, "max_error_mm", outcome.fit.max_error_mm, true)?;
    push_usize(
        out,
        4,
        "minus_control_points",
        outcome.fit.minus_control_points,
        true,
    );
    push_usize(
        out,
        4,
        "plus_control_points",
        outcome.fit.plus_control_points,
        true,
    );
    push_bool(
        out,
        4,
        "error_limit_met",
        outcome.fit.error_limit_met,
        false,
    );
    out.push_str("  },\n");
    Ok(())
}

fn write_topology(out: &mut String, outcome: &ExportOutcome) {
    let topology = &outcome.topology;
    out.push_str("  \"topology\": {\n");
    push_usize(out, 4, "vertices", topology.vertices, true);
    push_usize(out, 4, "edges", topology.edges, true);
    push_usize(out, 4, "faces", topology.faces, true);
    push_usize(out, 4, "shells", topology.shells, true);
    push_raw(
        out,
        4,
        "euler_characteristic",
        &topology.euler_characteristic.to_string(),
        true,
    );
    push_usize(out, 4, "genus", topology.genus, true);
    if topology.per_shell.is_empty() {
        push_raw(out, 4, "per_shell", "[]", true);
    } else {
        push_indent(out, 4);
        out.push_str("\"per_shell\": [\n");
        let count = topology.per_shell.len();
        for (index, shell) in topology.per_shell.iter().enumerate() {
            out.push_str("      {\n");
            push_usize(out, 8, "shell", shell.shell, true);
            push_usize(out, 8, "vertices", shell.vertices, true);
            push_usize(out, 8, "edges", shell.edges, true);
            push_usize(out, 8, "faces", shell.faces, true);
            push_raw(
                out,
                8,
                "euler_characteristic",
                &shell.euler_characteristic.to_string(),
                true,
            );
            push_usize(out, 8, "genus", shell.genus, false);
            push_indent(out, 6);
            out.push('}');
            if index + 1 < count {
                out.push(',');
            }
            out.push('\n');
        }
        push_indent(out, 4);
        out.push_str("],\n");
    }
    push_usize(out, 4, "cap_faces", topology.cap_faces, true);
    push_usize(
        out,
        4,
        "box_edge_segments",
        topology.box_edge_segments,
        true,
    );
    push_usize(out, 4, "solid_bodies", topology.solid_bodies, true);
    push_bool(out, 4, "single_solid", topology.single_solid, false);
    out.push_str("  },\n");
}

fn write_thickness(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    let thickness = &outcome.thickness_stats;
    out.push_str("  \"thickness\": {\n");
    push_bool(out, 4, "approximate", true, true);
    push_string(out, 4, "mode", "field_offset", true);
    push_string(out, 4, "definition", THICKNESS_DEFINITION, true);
    push_usize(out, 4, "grid_side", thickness.grid_side, true);
    push_usize(out, 4, "face_count", thickness.face_count, true);
    push_usize(out, 4, "valid_samples", thickness.valid_samples, true);
    push_usize(out, 4, "skipped_samples", thickness.skipped_samples, true);
    push_f64(out, 4, "min_mm", thickness.min_mm, true)?;
    push_f64(out, 4, "mean_mm", thickness.mean_mm, true)?;
    push_f64(out, 4, "max_mm", thickness.max_mm, false)?;
    out.push_str("  },\n");
    Ok(())
}

fn push_string_array(out: &mut String, indent: usize, key: &str, values: &[&str], comma: bool) {
    push_indent(out, indent);
    out.push_str(&json_string(key));
    out.push_str(": [");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&json_string(value));
    }
    out.push(']');
    if comma {
        out.push(',');
    }
    out.push('\n');
}

fn write_export(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    out.push_str("  \"export\": {\n");
    push_string(out, 4, "step_schema", schema_id(outcome.schema), true);
    push_usize(out, 4, "step_bytes", outcome.step_text.len(), true);
    push_string(out, 4, "step_sha256", &outcome.step_sha256, true);
    let has_stl = outcome.stl.is_some();
    let has_csv = outcome.csv.is_some();
    push_f64(
        out,
        4,
        "uncertainty_mm",
        outcome.uncertainty_mm,
        has_stl || has_csv,
    )?;
    if let Some(stl) = &outcome.stl {
        out.push_str("    \"stl\": {\n");
        push_usize(out, 6, "bytes", stl.bytes.len(), true);
        push_string(out, 6, "sha256", &stl.sha256, true);
        push_usize(out, 6, "triangle_count", stl.stats.triangle_count, true);
        push_usize(out, 6, "shell_count", stl.stats.shell_count, true);
        push_usize(
            out,
            6,
            "segments_per_edge",
            stl.stats.segments_per_edge,
            true,
        );
        push_f64(
            out,
            6,
            "chordal_tolerance_mm",
            stl.stats.chordal_tolerance_mm,
            true,
        )?;
        push_f64(
            out,
            6,
            "max_sampled_deviation_mm",
            stl.stats.max_sampled_deviation_mm,
            true,
        )?;
        push_f64(
            out,
            6,
            "signed_volume_mm3",
            stl.stats.signed_volume_mm3,
            false,
        )?;
        push_indent(out, 4);
        out.push('}');
        if has_csv {
            out.push(',');
        }
        out.push('\n');
    }
    if let Some(csv) = &outcome.csv {
        let sections: Vec<&str> = csv
            .sections
            .iter()
            .map(|section| section.as_str())
            .collect();
        out.push_str("    \"csv\": {\n");
        push_usize(out, 6, "bytes", csv.text.len(), true);
        push_string(out, 6, "sha256", &csv.sha256, true);
        push_string_array(out, 6, "sections", &sections, false);
        push_indent(out, 4);
        out.push_str("}\n");
    }
    out.push_str("  },\n");
    Ok(())
}

fn write_timings(out: &mut String, outcome: &ExportOutcome) -> Result<(), String> {
    let timings = &outcome.timings;
    out.push_str("  \"timings_ms\": {\n");
    push_f64(out, 4, "field", timings.field, true)?;
    push_f64(out, 4, "trace", timings.trace, true)?;
    push_f64(out, 4, "split", timings.split, true)?;
    push_f64(out, 4, "fit", timings.fit, true)?;
    push_f64(out, 4, "thickness", timings.thickness, true)?;
    push_f64(out, 4, "validate", timings.validate, true)?;
    push_f64(out, 4, "step", timings.step, true)?;
    push_f64(out, 4, "total", timings.total, false)?;
    out.push_str("  }\n");
    Ok(())
}

/// Renders the deterministic `tpms-cli-report/1` JSON document.
pub fn render_report(outcome: &ExportOutcome) -> Result<String, String> {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    push_string(&mut out, 2, "schema", REPORT_SCHEMA, true);
    write_input(&mut out, outcome)?;
    write_cell(&mut out, outcome)?;
    write_sheet(&mut out, outcome)?;
    write_fit(&mut out, outcome)?;
    write_topology(&mut out, outcome);
    write_thickness(&mut out, outcome)?;
    write_export(&mut out, outcome)?;
    write_timings(&mut out, outcome)?;
    out.push_str("}\n");
    Ok(out)
}

fn append_exchange_summary(out: &mut String, outcome: &ExportOutcome) {
    if let Some(stl) = &outcome.stl {
        let _ = writeln!(
            out,
            "  export STL: bytes={} triangles={} shells={} segments_per_edge={} \
             tolerance={:.6} mm max_sampled_deviation={:.9} mm volume={:.9} mm^3 sha256={}",
            stl.bytes.len(),
            stl.stats.triangle_count,
            stl.stats.shell_count,
            stl.stats.segments_per_edge,
            stl.stats.chordal_tolerance_mm,
            stl.stats.max_sampled_deviation_mm,
            stl.stats.signed_volume_mm3,
            stl.sha256
        );
    }
    if let Some(csv) = &outcome.csv {
        let sections = csv
            .sections
            .iter()
            .map(|section| section.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let _ = writeln!(
            out,
            "  export CSV: bytes={} sections={} sha256={}",
            csv.text.len(),
            sections,
            csv.sha256
        );
    }
}

/// Renders the human-readable summary printed on a completed export.
pub fn render_summary(
    outcome: &ExportOutcome,
    step_path: &Path,
    report_path: Option<&Path>,
    stl_path: Option<&Path>,
    csv_path: Option<&Path>,
) -> String {
    let mut out = String::new();
    let source_label = match outcome.source.preset {
        Some(preset) => format!("preset {preset}"),
        None => String::from("formula"),
    };
    let _ = writeln!(out, "tpms-cli: export complete ({source_label})");
    let _ = writeln!(out, "  formula: {}", outcome.source.formula);
    if !outcome.source.parameters.is_empty() {
        let parameters = outcome
            .source
            .parameters
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "  parameters: {parameters}");
    }
    let _ = writeln!(
        out,
        "  cell: L={} mm; level c={}; thickness t={}; phase map {} (scale {} mm/rad)",
        outcome.cell_size, outcome.level, outcome.thickness, PHASE_MAP, outcome.phase_scale
    );
    let _ = writeln!(
        out,
        "  fit: degree={}; control_points minus={} plus={}; tolerance={:.6} mm; \
         max estimated error={:.9} mm; limit {}={:.6} mm; error_limit_met={}",
        outcome.fit.degree,
        outcome.fit.minus_control_points,
        outcome.fit.plus_control_points,
        outcome.fit.tolerance_mm,
        outcome.fit.max_error_mm,
        ERROR_LIMIT_FORMULA,
        outcome.fit.error_limit_mm,
        outcome.fit.error_limit_met
    );
    let _ = writeln!(
        out,
        "  topology: V={} E={} F={} shells={} solid_bodies={} single_solid={}; \
         cap_faces={}; box_edge_segments={}",
        outcome.topology.vertices,
        outcome.topology.edges,
        outcome.topology.faces,
        outcome.topology.shells,
        outcome.topology.solid_bodies,
        outcome.topology.single_solid,
        outcome.topology.cap_faces,
        outcome.topology.box_edge_segments
    );
    let _ = writeln!(
        out,
        "  thickness (approximate field-offset): faces={} grid={}x{} valid_samples={} \
         skipped_samples={}; min={:.9} mm mean={:.9} mm max={:.9} mm",
        outcome.thickness_stats.face_count,
        outcome.thickness_stats.grid_side,
        outcome.thickness_stats.grid_side,
        outcome.thickness_stats.valid_samples,
        outcome.thickness_stats.skipped_samples,
        outcome.thickness_stats.min_mm,
        outcome.thickness_stats.mean_mm,
        outcome.thickness_stats.max_mm
    );
    let _ = writeln!(
        out,
        "  export: schema={} bytes={} sha256={}",
        schema_id(outcome.schema),
        outcome.step_text.len(),
        outcome.step_sha256
    );
    append_exchange_summary(&mut out, outcome);
    let _ = writeln!(
        out,
        "  timings_ms: field={:.3} trace={:.3} split={:.3} fit={:.3} thickness={:.3} \
         validate={:.3} step={:.3} total={:.3}",
        outcome.timings.field,
        outcome.timings.trace,
        outcome.timings.split,
        outcome.timings.fit,
        outcome.timings.thickness,
        outcome.timings.validate,
        outcome.timings.step,
        outcome.timings.total
    );
    let _ = writeln!(out, "  wrote STEP: {}", step_path.display());
    if let Some(stl_path) = stl_path {
        let _ = writeln!(out, "  wrote STL: {}", stl_path.display());
    }
    if let Some(csv_path) = csv_path {
        let _ = writeln!(out, "  wrote CSV: {}", csv_path.display());
    }
    if let Some(report_path) = report_path {
        let _ = writeln!(out, "  wrote report: {}", report_path.display());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{json_f64, json_string};

    #[test]
    fn json_strings_escape_quotes_controls_and_preserve_unicode() {
        assert_eq!(json_string("plain"), "\"plain\"");
        assert_eq!(
            json_string("a\"b\\c\n\t\r\u{08}\u{0c}\u{01}"),
            "\"a\\\"b\\\\c\\n\\t\\r\\b\\f\\u0001\""
        );
        assert_eq!(json_string("µm"), "\"µm\"");
    }

    #[test]
    fn json_numbers_reject_non_finite_values() {
        assert_eq!(json_f64("x", 1.5).as_deref(), Ok("1.5"));
        assert!(json_f64("x", f64::NAN).is_err());
        assert!(json_f64("x", f64::INFINITY).is_err());
        assert!(json_f64("x", f64::NEG_INFINITY).is_err());
    }
}
