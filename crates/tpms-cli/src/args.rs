// SPDX-License-Identifier: Apache-2.0

//! Command-line argument parsing and validation for `tpms-cli`.

use std::ffi::OsString;
use std::path::PathBuf;

use tpms_field::Preset;
use tpms_step::{CsvSection, DEFAULT_STL_TOLERANCE_MM};

/// Default physical cell size `L` in millimetres.
pub const DEFAULT_CELL_SIZE_MM: f64 = 10.0;
/// Default sheet centre level `c` in field units.
pub const DEFAULT_LEVEL: f64 = 0.0;
/// Default field-offset half-thickness `t`.
pub const DEFAULT_THICKNESS: f64 = 0.5;
/// Exit-criterion geometric error factor: `eps = ERROR_FACTOR * L`.
pub const ERROR_FACTOR: f64 = 1e-3;

/// Help text printed by `--help`.
pub const HELP: &str = "\
tpms-cli - TPMS Workbench Phase 1 formula-to-STEP pipeline

Usage:
  tpms-cli --preset <name> --step <path> [options]
  tpms-cli --formula <expr> --step <path> [options]

Input (exactly one):
  --preset <name>          gyroid, schwarz-p, schwarz-d or neovius
  --formula <expr>         phase-coordinate formula in x, y and z
  --param <name=value>     bind one formula parameter (repeatable)

Geometry (defaults in brackets):
  --cell-size <mm>         physical cubic cell size L [10]
  --level <c>              sheet centre level f = c [0]
  --thickness <t>          field-offset half-thickness [0.5]
  --fit-tolerance <mm>     maximum fitted-surface error [1e-3 * L]

Output:
  --step <path>            STEP file to write (required)
  --report <path>          JSON statistics report to write (optional)
  --schema <ap242|ap214>   STEP application protocol [ap242]
  --stl <path>             binary STL file to write (optional, millimetres)
  --stl-tolerance <mm>     STL chordal tolerance [0.01]
  --csv <path>             deterministic versioned CSV records to write (optional)
  --csv-sections <list>    comma-separated csv sections: parameters,metrics,validation [all]

Other:
  --help, -h               show this help and exit 0
  --version, -V            show the version and exit 0

Exit codes:
  0  export completed (STEP and any requested STL, CSV or report)
  1  geometry, fit, validation, STEP, STL, CSV or I/O failure
  2  invalid arguments or formula/parameter binding

Examples:
  tpms-cli --formula \"sin(x) * cos(y) + sin(y) * cos(z) + sin(z) * cos(x)\" \\
    --cell-size 10 --level 0 --thickness 0.5 --step gyroid.step --report gyroid.json
  tpms-cli --preset schwarz-p --step schwarz-p.step
";

/// Compiled CLI version line.
pub const VERSION: &str = concat!("tpms-cli ", env!("CARGO_PKG_VERSION"));

/// What `parse_args` decided the process should do.
#[derive(Debug, Clone, PartialEq)]
pub enum ParseOutcome {
    /// Run the pipeline with validated options.
    Run(Box<Options>),
    /// Print help and exit successfully.
    Help,
    /// Print the version and exit successfully.
    Version,
}

/// Surface source selected on the command line.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldChoice {
    /// Built-in preset family.
    Preset(Preset),
    /// User formula in phase coordinates.
    Formula(String),
}

/// STEP application protocol selected on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaChoice {
    /// AP242 managed model based 3D engineering.
    Ap242,
    /// AP214 automotive design.
    Ap214,
}

/// Validated options for one CLI export.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Preset or formula input.
    pub field: FieldChoice,
    /// Parameter bindings in command-line order.
    pub params: Vec<(String, f64)>,
    /// Physical cell size `L` in millimetres.
    pub cell_size: f64,
    /// Sheet centre level `c`.
    pub level: f64,
    /// Field-offset half-thickness `t`.
    pub thickness: f64,
    /// Resolved physical fit tolerance in millimetres.
    pub fit_tolerance: f64,
    /// STEP schema.
    pub schema: SchemaChoice,
    /// STEP output path.
    pub step_path: PathBuf,
    /// Optional JSON report output path.
    pub report_path: Option<PathBuf>,
    /// Optional binary STL output path.
    pub stl_path: Option<PathBuf>,
    /// STL chordal tolerance in millimetres.
    pub stl_tolerance: f64,
    /// Optional CSV output path.
    pub csv_path: Option<PathBuf>,
    /// CSV sections in canonical order.
    pub csv_sections: Vec<CsvSection>,
}

/// Returns the lowercase CLI identifier of a preset.
pub const fn preset_id(preset: Preset) -> &'static str {
    match preset {
        Preset::Gyroid => "gyroid",
        Preset::SchwarzP => "schwarz-p",
        Preset::SchwarzD => "schwarz-d",
        Preset::Neovius => "neovius",
    }
}

fn parse_preset(value: &str) -> Result<Preset, String> {
    Preset::ALL
        .into_iter()
        .find(|preset| preset_id(*preset) == value)
        .ok_or_else(|| {
            format!("unknown preset `{value}`; expected gyroid, schwarz-p, schwarz-d or neovius")
        })
}

fn parse_schema(value: &str) -> Result<SchemaChoice, String> {
    match value {
        "ap242" => Ok(SchemaChoice::Ap242),
        "ap214" => Ok(SchemaChoice::Ap214),
        _ => Err(format!(
            "invalid --schema value `{value}`; expected ap242 or ap214"
        )),
    }
}

fn parse_csv_sections(value: &str) -> Result<Vec<CsvSection>, String> {
    if value.trim().is_empty() {
        return Err(String::from(
            "--csv-sections must name at least one of parameters, metrics or validation",
        ));
    }
    let mut selected: Vec<CsvSection> = Vec::new();
    for token in value.split(',') {
        let section = match token.trim() {
            "parameters" => CsvSection::Parameters,
            "metrics" => CsvSection::Metrics,
            "validation" => CsvSection::Validation,
            other => {
                return Err(format!(
                    "invalid --csv-sections entry `{other}`; expected parameters, metrics or validation"
                ));
            }
        };
        if selected.contains(&section) {
            return Err(format!(
                "--csv-sections lists `{}` more than once",
                section.as_str().to_lowercase()
            ));
        }
        selected.push(section);
    }
    // Store in canonical emission order.
    Ok(CsvSection::all()
        .into_iter()
        .filter(|section| selected.contains(section))
        .collect())
}

fn parse_number(name: &str, value: &str) -> Result<f64, String> {
    let parsed = value
        .parse::<f64>()
        .map_err(|_| format!("invalid numeric value for {name}: `{value}`"))?;
    if !parsed.is_finite() {
        return Err(format!("{name} must be finite, got `{value}`"));
    }
    Ok(parsed)
}

fn parse_param_binding(value: &str) -> Result<(String, f64), String> {
    let Some((name, raw)) = value.split_once('=') else {
        return Err(format!(
            "invalid --param value `{value}`; expected name=value"
        ));
    };
    if name.is_empty() {
        return Err(format!(
            "invalid --param value `{value}`; parameter name is empty"
        ));
    }
    let number = parse_number("parameter value", raw)?;
    Ok((String::from(name), number))
}

fn set_once<T>(slot: &mut Option<T>, name: &str, value: T) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("option {name} was given more than once"));
    }
    *slot = Some(value);
    Ok(())
}

fn take_value<I>(inline: Option<String>, args: &mut I, name: &str) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    match inline {
        Some(value) => Ok(value),
        None => args
            .next()
            .ok_or_else(|| format!("option {name} requires a value")),
    }
}

#[derive(Debug, Default)]
struct RawOptions {
    preset: Option<Preset>,
    formula: Option<String>,
    params: Vec<(String, f64)>,
    cell_size: Option<f64>,
    level: Option<f64>,
    thickness: Option<f64>,
    fit_tolerance: Option<f64>,
    schema: Option<SchemaChoice>,
    step_path: Option<String>,
    report_path: Option<String>,
    stl_path: Option<String>,
    stl_tolerance: Option<f64>,
    csv_path: Option<String>,
    csv_sections: Option<Vec<CsvSection>>,
}

fn apply_option<I>(
    raw: &mut RawOptions,
    name: &str,
    inline: Option<String>,
    args: &mut I,
) -> Result<(), String>
where
    I: Iterator<Item = String>,
{
    match name {
        "--preset" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.preset, name, parse_preset(&value)?)
        }
        "--formula" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.formula, name, value)
        }
        "--param" => {
            let value = take_value(inline, args, name)?;
            let (param_name, number) = parse_param_binding(&value)?;
            if raw
                .params
                .iter()
                .any(|(existing, _)| existing == &param_name)
            {
                return Err(format!("parameter `{param_name}` was given more than once"));
            }
            raw.params.push((param_name, number));
            Ok(())
        }
        "--cell-size" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.cell_size, name, parse_number(name, &value)?)
        }
        "--level" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.level, name, parse_number(name, &value)?)
        }
        "--thickness" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.thickness, name, parse_number(name, &value)?)
        }
        "--fit-tolerance" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.fit_tolerance, name, parse_number(name, &value)?)
        }
        "--schema" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.schema, name, parse_schema(&value)?)
        }
        "--step" => {
            let value = take_value(inline, args, name)?;
            if value.is_empty() {
                return Err(String::from("--step path must not be empty"));
            }
            set_once(&mut raw.step_path, name, value)
        }
        "--report" => {
            let value = take_value(inline, args, name)?;
            if value.is_empty() {
                return Err(String::from("--report path must not be empty"));
            }
            set_once(&mut raw.report_path, name, value)
        }
        "--stl" => {
            let value = take_value(inline, args, name)?;
            if value.is_empty() {
                return Err(String::from("--stl path must not be empty"));
            }
            set_once(&mut raw.stl_path, name, value)
        }
        "--stl-tolerance" => {
            let value = take_value(inline, args, name)?;
            let tolerance = parse_number(name, &value)?;
            if tolerance <= 0.0 {
                return Err(format!("--stl-tolerance must be positive, got {tolerance}"));
            }
            set_once(&mut raw.stl_tolerance, name, tolerance)
        }
        "--csv" => {
            let value = take_value(inline, args, name)?;
            if value.is_empty() {
                return Err(String::from("--csv path must not be empty"));
            }
            set_once(&mut raw.csv_path, name, value)
        }
        "--csv-sections" => {
            let value = take_value(inline, args, name)?;
            set_once(&mut raw.csv_sections, name, parse_csv_sections(&value)?)
        }
        other => Err(format!("unknown argument `{other}`")),
    }
}

fn validate_geometry(
    cell_size: f64,
    level: f64,
    thickness: f64,
    fit_tolerance: Option<f64>,
) -> Result<f64, String> {
    if cell_size <= 0.0 {
        return Err(format!("--cell-size must be positive, got {cell_size}"));
    }
    if thickness <= 0.0 {
        return Err(format!("--thickness must be positive, got {thickness}"));
    }
    let midpoint = cell_size * 0.5;
    if !midpoint.is_finite() || midpoint <= 0.0 || midpoint >= cell_size {
        return Err(format!(
            "--cell-size is too small to leave a representable midpoint: {cell_size}"
        ));
    }
    let newton_tolerance = 1e-10 * cell_size;
    if !newton_tolerance.is_finite() || newton_tolerance <= 0.0 {
        return Err(format!(
            "--cell-size is too small for the Newton tolerance 1e-10 * L: {cell_size}"
        ));
    }
    let minus_level = level - thickness;
    let plus_level = level + thickness;
    if !minus_level.is_finite() || !plus_level.is_finite() {
        return Err(String::from(
            "--level and --thickness produce a non-finite skin level",
        ));
    }
    let fit_tolerance = fit_tolerance.unwrap_or(ERROR_FACTOR * cell_size);
    if !fit_tolerance.is_finite() || fit_tolerance <= 0.0 {
        return Err(format!(
            "--fit-tolerance must be positive and finite, got {fit_tolerance}"
        ));
    }
    let scale = cell_size / std::f64::consts::TAU;
    let phase_scale = std::f64::consts::TAU / cell_size;
    if !scale.is_finite() || scale <= 0.0 || !phase_scale.is_finite() {
        return Err(format!(
            "--cell-size is outside the supported numerical range: {cell_size}"
        ));
    }
    Ok(fit_tolerance)
}

impl RawOptions {
    fn finish(self) -> Result<Options, String> {
        let field = match (self.preset, self.formula) {
            (Some(preset), None) => FieldChoice::Preset(preset),
            (None, Some(formula)) => {
                if formula.trim().is_empty() {
                    return Err(String::from("--formula must not be empty"));
                }
                FieldChoice::Formula(formula)
            }
            (Some(_), Some(_)) => {
                return Err(String::from(
                    "options --preset and --formula are mutually exclusive",
                ));
            }
            (None, None) => {
                return Err(String::from("one of --preset or --formula is required"));
            }
        };
        let cell_size = self.cell_size.unwrap_or(DEFAULT_CELL_SIZE_MM);
        let level = self.level.unwrap_or(DEFAULT_LEVEL);
        let thickness = self.thickness.unwrap_or(DEFAULT_THICKNESS);
        let fit_tolerance = validate_geometry(cell_size, level, thickness, self.fit_tolerance)?;
        let Some(step_path) = self.step_path else {
            return Err(String::from("option --step <path> is required"));
        };
        let step_path = PathBuf::from(step_path);
        let report_path = self.report_path.map(PathBuf::from);
        let stl_path = self.stl_path.map(PathBuf::from);
        let csv_path = self.csv_path.map(PathBuf::from);
        if self.stl_tolerance.is_some() && stl_path.is_none() {
            return Err(String::from("--stl-tolerance requires --stl"));
        }
        if self.csv_sections.is_some() && csv_path.is_none() {
            return Err(String::from("--csv-sections requires --csv"));
        }
        let mut used: Vec<(&str, &PathBuf)> = vec![("--step", &step_path)];
        if let Some(path) = report_path.as_ref() {
            used.push(("--report", path));
        }
        if let Some(path) = stl_path.as_ref() {
            used.push(("--stl", path));
        }
        if let Some(path) = csv_path.as_ref() {
            used.push(("--csv", path));
        }
        for (index, (left_name, left_path)) in used.iter().enumerate() {
            for (right_name, right_path) in used.iter().skip(index + 1) {
                if left_path == right_path {
                    return Err(format!(
                        "{left_name} and {right_name} must be different paths"
                    ));
                }
            }
        }
        Ok(Options {
            field,
            params: self.params,
            cell_size,
            level,
            thickness,
            fit_tolerance,
            schema: self.schema.unwrap_or(SchemaChoice::Ap242),
            step_path,
            report_path,
            stl_path,
            stl_tolerance: self.stl_tolerance.unwrap_or(DEFAULT_STL_TOLERANCE_MM),
            csv_path,
            csv_sections: self
                .csv_sections
                .unwrap_or_else(|| CsvSection::all().to_vec()),
        })
    }
}

/// Parses command-line arguments (without the program name).
pub fn parse_args<I>(args: I) -> Result<ParseOutcome, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut values = Vec::new();
    for arg in args {
        let text = arg
            .into_string()
            .map_err(|_| String::from("arguments must be valid UTF-8"))?;
        values.push(text);
    }

    let mut raw = RawOptions::default();
    let mut args = values.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(ParseOutcome::Help);
        }
        if arg == "--version" || arg == "-V" {
            return Ok(ParseOutcome::Version);
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => {
                (name.to_string(), Some(value.to_string()))
            }
            _ => (arg, None),
        };
        if name == "--help" || name == "--version" {
            return Err(format!("option {name} does not take a value"));
        }
        apply_option(&mut raw, &name, inline, &mut args)?;
    }
    raw.finish()
        .map(|options| ParseOutcome::Run(Box::new(options)))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{
        DEFAULT_CELL_SIZE_MM, DEFAULT_LEVEL, DEFAULT_THICKNESS, FieldChoice, ParseOutcome,
        SchemaChoice, parse_args, preset_id,
    };
    use tpms_field::Preset;

    fn parse(args: &[&str]) -> Result<ParseOutcome, String> {
        parse_args(args.iter().map(|arg| OsString::from(*arg)))
    }

    fn options(args: &[&str]) -> super::Options {
        match parse(args) {
            Ok(ParseOutcome::Run(options)) => *options,
            other => panic!("expected run options, got {other:?}"),
        }
    }

    #[test]
    fn defaults_match_the_exit_criteria_cell() {
        let parsed = options(&["--preset", "gyroid", "--step", "out.step"]);
        assert_eq!(parsed.field, FieldChoice::Preset(Preset::Gyroid));
        assert_eq!(parsed.cell_size, DEFAULT_CELL_SIZE_MM);
        assert_eq!(parsed.level, DEFAULT_LEVEL);
        assert_eq!(parsed.thickness, DEFAULT_THICKNESS);
        assert!((parsed.fit_tolerance - 0.01).abs() <= 1e-15);
        assert_eq!(parsed.schema, SchemaChoice::Ap242);
        assert_eq!(parsed.step_path, PathBuf::from("out.step"));
        assert_eq!(parsed.report_path, None);
    }

    #[test]
    fn parses_formula_params_schema_and_report() {
        let parsed = options(&[
            "--formula=a * sin(x) + b",
            "--param",
            "a=2",
            "--param=b=-1.5",
            "--cell-size=20",
            "--level",
            "0.25",
            "--thickness=0.75",
            "--fit-tolerance",
            "0.05",
            "--schema",
            "ap214",
            "--report",
            "report.json",
            "--step",
            "out.step",
        ]);
        assert_eq!(
            parsed.field,
            FieldChoice::Formula(String::from("a * sin(x) + b"))
        );
        assert_eq!(
            parsed.params,
            vec![(String::from("a"), 2.0), (String::from("b"), -1.5)]
        );
        assert_eq!(parsed.cell_size, 20.0);
        assert_eq!(parsed.level, 0.25);
        assert_eq!(parsed.thickness, 0.75);
        assert_eq!(parsed.fit_tolerance, 0.05);
        assert_eq!(parsed.schema, SchemaChoice::Ap214);
        assert_eq!(parsed.report_path, Some(PathBuf::from("report.json")));
    }

    #[test]
    fn preset_ids_round_trip_through_the_parser() {
        for preset in Preset::ALL {
            let id = preset_id(preset);
            let parsed = options(&["--preset", id, "--step", "out.step"]);
            assert_eq!(parsed.field, FieldChoice::Preset(preset));
        }
    }

    #[test]
    fn help_and_version_short_circuit() {
        assert_eq!(parse(&["--help"]), Ok(ParseOutcome::Help));
        assert_eq!(parse(&["-h"]), Ok(ParseOutcome::Help));
        assert_eq!(parse(&["--version"]), Ok(ParseOutcome::Version));
        assert_eq!(parse(&["-V"]), Ok(ParseOutcome::Version));
    }

    #[test]
    fn rejects_bad_arguments_and_domain_values() {
        let cases: &[&[&str]] = &[
            &[],
            &["--preset", "gyroid"],
            &["--step", "out.step"],
            &["--preset", "sphere", "--step", "out.step"],
            &["--preset", "gyroid", "--formula", "x", "--step", "out.step"],
            &[
                "--preset", "gyroid", "--step", "out.step", "--schema", "ap203",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--cell-size",
                "0",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--cell-size",
                "NaN",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--thickness",
                "-1",
            ],
            &["--preset", "gyroid", "--step", "out.step", "--level", "inf"],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--fit-tolerance",
                "0",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--step",
                "other.step",
            ],
            &["--preset", "gyroid", "--step", "same", "--report", "same"],
            &["--preset", "gyroid", "--step", "out.step", "--bogus"],
            &["--preset", "gyroid", "--step", "out.step", "--help=1"],
            &["--formula", "a * x", "--param", "a", "--step", "out.step"],
            &["--formula", "a * x", "--param", "=1", "--step", "out.step"],
            &[
                "--formula",
                "a * x",
                "--param",
                "a=NaN",
                "--step",
                "out.step",
            ],
            &[
                "--formula",
                "a * x",
                "--param",
                "a=1",
                "--param",
                "a=2",
                "--step",
                "out.step",
            ],
            &["--formula", "   ", "--step", "out.step"],
        ];
        for case in cases {
            assert!(parse(case).is_err(), "expected rejection for {case:?}");
        }
    }

    #[test]
    fn rejects_bad_exchange_arguments_and_paths() {
        let cases: &[&[&str]] = &[
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--stl-tolerance",
                "0.02",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--csv-sections",
                "metrics",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--stl",
                "out.stl",
                "--stl-tolerance",
                "0",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--stl",
                "out.stl",
                "--stl-tolerance",
                "NaN",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--csv",
                "out.csv",
                "--csv-sections",
                "parameters,bogus",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--csv",
                "out.csv",
                "--csv-sections",
                "parameters,parameters",
            ],
            &[
                "--preset",
                "gyroid",
                "--step",
                "out.step",
                "--csv",
                "out.csv",
                "--csv-sections",
                " ",
            ],
            &["--preset", "gyroid", "--step", "out.step", "--stl", ""],
            &["--preset", "gyroid", "--step", "out.step", "--csv", ""],
            &["--preset", "gyroid", "--step", "same", "--stl", "same"],
            &[
                "--preset", "gyroid", "--step", "out.step", "--stl", "same", "--csv", "same",
            ],
            &[
                "--preset", "gyroid", "--step", "out.step", "--stl", "out.stl", "--report",
                "out.stl",
            ],
        ];
        for case in cases {
            assert!(parse(case).is_err(), "expected rejection for {case:?}");
        }
    }

    #[test]
    fn defaults_scale_with_cell_size_and_allow_inline_values() {
        let parsed = options(&["--preset=schwarz-p", "--cell-size=25", "--step=out.step"]);
        assert!(matches!(
            parsed.field,
            FieldChoice::Preset(Preset::SchwarzP)
        ));
        assert_eq!(parsed.cell_size, 25.0);
        assert!((parsed.fit_tolerance - 0.025).abs() <= 1e-15);
        assert_eq!(parsed.stl_path, None);
        assert_eq!(parsed.stl_tolerance, 0.01);
        assert_eq!(parsed.csv_path, None);
        assert_eq!(
            parsed.csv_sections,
            vec![
                super::CsvSection::Parameters,
                super::CsvSection::Metrics,
                super::CsvSection::Validation
            ]
        );
    }

    #[test]
    fn parses_stl_and_csv_outputs_and_canonical_sections() {
        let parsed = options(&[
            "--preset",
            "schwarz-p",
            "--step",
            "out.step",
            "--stl",
            "out.stl",
            "--stl-tolerance=0.02",
            "--csv",
            "out.csv",
            "--csv-sections",
            "validation,parameters",
        ]);
        assert_eq!(parsed.stl_path, Some(PathBuf::from("out.stl")));
        assert_eq!(parsed.stl_tolerance, 0.02);
        assert_eq!(parsed.csv_path, Some(PathBuf::from("out.csv")));
        assert_eq!(
            parsed.csv_sections,
            vec![super::CsvSection::Parameters, super::CsvSection::Validation]
        );
    }
}
