// SPDX-License-Identifier: Apache-2.0

//! Process-level tests for `tpms-cli` exit codes, reports and STEP exports.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

const GYROID_FORMULA: &str = "sin(x) * cos(y) + sin(y) * cos(z) + sin(z) * cos(x)";
const AP214_FORMULA: &str = "a * (cos(x) + cos(y) + cos(z))";
const CLI: &str = env!("CARGO_BIN_EXE_tpms-cli");

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "tpms-cli-test-{tag}-{}-{serial}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create test temp directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn file(&self, name: &str) -> String {
        self.path
            .join(name)
            .to_str()
            .expect("temporary path is UTF-8")
            .to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(CLI)
        .args(args)
        .output()
        .expect("launch tpms-cli")
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_exit(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "unexpected exit\nstdout:\n{}\nstderr:\n{}",
        stdout_text(output),
        stderr_text(output)
    );
}

fn json_field<'a>(report: &'a str, key: &str) -> &'a str {
    let needle = format!("\"{key}\": ");
    let start = report
        .find(&needle)
        .unwrap_or_else(|| panic!("missing report field {key}"))
        + needle.len();
    let rest = &report[start..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped
            .find('"')
            .unwrap_or_else(|| panic!("unterminated string field {key}"));
        &stripped[..end]
    } else {
        let end = rest.find([',', '\n']).unwrap_or(rest.len());
        rest[..end].trim()
    }
}

fn strip_timings(report: &str) -> &str {
    let marker = "  \"timings_ms\": {\n";
    let start = report.find(marker).expect("timings block");
    &report[..start]
}

struct ExportRun {
    stdout: String,
    step: String,
    report: String,
}

fn export_case(tag: &str, input_args: &[&str]) -> ExportRun {
    let dir = TempDir::new(tag);
    let step_path = dir.file("cell.step");
    let report_path = dir.file("cell.json");
    let mut args = input_args.to_vec();
    args.extend([
        "--step",
        step_path.as_str(),
        "--report",
        report_path.as_str(),
    ]);
    let output = run_cli(&args);
    assert_exit(&output, 0);
    let step = fs::read_to_string(&step_path).expect("read STEP output");
    let report = fs::read_to_string(&report_path).expect("read report output");
    ExportRun {
        stdout: stdout_text(&output),
        step,
        report,
    }
}

fn schwarz_p_baseline() -> &'static ExportRun {
    static BASELINE: OnceLock<ExportRun> = OnceLock::new();
    BASELINE.get_or_init(|| export_case("schwarz-p-baseline", &["--preset", "schwarz-p"]))
}

fn assert_gyroid_report(report: &str, step: &str, formula: &str) {
    assert_eq!(json_field(report, "schema"), "tpms-cli-report/1");
    assert_eq!(json_field(report, "source"), "formula");
    assert_eq!(json_field(report, "preset"), "null");
    assert_eq!(json_field(report, "formula"), formula);
    assert!(
        report.contains(
            "\"physical_expression\": \"sin(0.6283185307179586 * x) * \
             cos(0.6283185307179586 * y)"
        ),
        "physical expression missing or unexpected:\n{report}"
    );
    assert!(report.contains("\"parameters\": {}"));
    assert_eq!(json_field(report, "size_mm"), "10");
    assert_eq!(json_field(report, "phase_map"), "X = 2*pi*x/L");
    assert_eq!(
        json_field(report, "phase_scale_mm_per_radian"),
        "1.5915494309189535"
    );
    assert_eq!(json_field(report, "level"), "0");
    assert_eq!(json_field(report, "thickness"), "0.5");
    assert_eq!(json_field(report, "tolerance_mm"), "0.01");
    assert_eq!(json_field(report, "error_limit_mm"), "0.01");
    assert_eq!(json_field(report, "error_limit_formula"), "1e-3 * L");
    assert_eq!(json_field(report, "error_limit_met"), "true");
    let max_error: f64 = json_field(report, "max_error_mm")
        .parse()
        .expect("numeric max error");
    assert!(max_error > 0.0 && max_error <= 0.01, "{max_error}");
    assert_eq!(json_field(report, "shells"), "3");
    assert_eq!(json_field(report, "solid_bodies"), "3");
    assert_eq!(json_field(report, "single_solid"), "false");
    assert_eq!(json_field(report, "euler_characteristic"), "-2");
    assert_eq!(json_field(report, "genus"), "4");
    assert_eq!(json_field(report, "step_schema"), "ap242");
    assert_eq!(json_field(report, "grid_side"), "9");
    let face_count: usize = json_field(report, "face_count")
        .parse()
        .expect("numeric face count");
    let valid_samples: usize = json_field(report, "valid_samples")
        .parse()
        .expect("numeric valid samples");
    assert_eq!(valid_samples, face_count * 81);
    assert_eq!(json_field(report, "skipped_samples"), "0");
    let thickness_scope = &report[report
        .find("  \"thickness\": {\n")
        .expect("thickness block")..];
    let minimum: f64 = json_field(thickness_scope, "min_mm")
        .parse()
        .expect("numeric minimum thickness");
    let mean: f64 = json_field(thickness_scope, "mean_mm")
        .parse()
        .expect("numeric mean thickness");
    let maximum: f64 = json_field(thickness_scope, "max_mm")
        .parse()
        .expect("numeric maximum thickness");
    assert!(minimum > 0.0 && minimum <= mean && mean <= maximum);
    let recorded_bytes: usize = json_field(report, "step_bytes")
        .parse()
        .expect("numeric STEP byte count");
    assert_eq!(recorded_bytes, step.len());
    let sha = json_field(report, "step_sha256");
    assert_eq!(sha.len(), 64);
    assert!(sha.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(report.contains("  \"timings_ms\": {\n"));
    for key in [
        "field",
        "trace",
        "split",
        "fit",
        "thickness",
        "validate",
        "step",
        "total",
    ] {
        assert!(
            report.contains(&format!("    \"{key}\": ")),
            "missing timing {key}"
        );
    }
    assert!(step.starts_with("ISO-10303-21;\n"));
    assert!(step.contains("FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));"));
    assert_eq!(step.matches("MANIFOLD_SOLID_BREP").count(), 3);
}

#[test]
fn help_and_version_exit_zero() {
    let help = run_cli(&["--help"]);
    assert_exit(&help, 0);
    let help_text = stdout_text(&help);
    assert!(help_text.contains("Usage:"));
    assert!(help_text.contains("--formula <expr>"));
    assert!(help_text.contains("Exit codes:"));

    let short_help = run_cli(&["-h"]);
    assert_exit(&short_help, 0);
    assert_eq!(stdout_text(&short_help), help_text);

    let version = run_cli(&["--version"]);
    assert_exit(&version, 0);
    assert!(stdout_text(&version).starts_with("tpms-cli "));
    let short_version = run_cli(&["-V"]);
    assert_exit(&short_version, 0);
    assert_eq!(stdout_text(&short_version), stdout_text(&version));
}

fn assert_usage_errors(cases: &[(&[&str], &str)]) {
    for (case, expected) in cases {
        let output = run_cli(case);
        assert_exit(&output, 2);
        let stderr = stderr_text(&output);
        assert!(
            stderr.contains(expected),
            "case {case:?} stderr {stderr:?} missing {expected:?}"
        );
        assert_eq!(stdout_text(&output), "");
    }
}

#[test]
fn invalid_syntax_and_formula_bindings_exit_two() {
    let cases: &[(&[&str], &str)] = &[
        (&[], "one of --preset or --formula is required"),
        (
            &["--preset", "sphere", "--step", "x.step"],
            "unknown preset",
        ),
        (
            &["--preset", "gyroid", "--formula", "x", "--step", "x.step"],
            "mutually exclusive",
        ),
        (
            &["--formula", "sin(", "--step", "x.step"],
            "invalid formula",
        ),
        (
            &[
                "--formula",
                "a * sin(x) + b",
                "--param",
                "a=1",
                "--step",
                "x.step",
            ],
            "missing value for parameter `b`",
        ),
        (
            &["--formula", "sin(x)", "--param", "a=1", "--step", "x.step"],
            "unknown parameter `a`",
        ),
        (
            &[
                "--formula",
                "a * sin(x)",
                "--param",
                "a=1",
                "--param",
                "a=2",
                "--step",
                "x.step",
            ],
            "given more than once",
        ),
        (
            &[
                "--formula",
                "a * sin(x)",
                "--param",
                "a=NaN",
                "--step",
                "x.step",
            ],
            "must be finite",
        ),
    ];
    assert_usage_errors(cases);
}

#[test]
fn invalid_domains_and_paths_exit_two_without_outputs() {
    let dir = TempDir::new("usage");
    let step = dir.file("out.step");
    let report = dir.file("out.json");
    let cases: &[(&[&str], &str)] = &[
        (
            &["--preset", "gyroid", "--thickness", "0", "--step", "x.step"],
            "thickness must be positive",
        ),
        (
            &[
                "--preset",
                "gyroid",
                "--cell-size",
                "-1",
                "--step",
                "x.step",
            ],
            "cell-size must be positive",
        ),
        (
            &[
                "--preset",
                "gyroid",
                "--fit-tolerance",
                "0",
                "--step",
                "x.step",
            ],
            "fit-tolerance must be positive",
        ),
        (
            &[
                "--preset", "gyroid", "--schema", "ap203", "--step", "x.step",
            ],
            "invalid --schema",
        ),
        (&["--preset", "gyroid", "--step"], "requires a value"),
        (&["--preset", "gyroid", "--help=1"], "does not take a value"),
        (&["--preset", "gyroid", "--bogus"], "unknown argument"),
        (&["--preset", "gyroid", "--step", ""], "must not be empty"),
        (&["--preset", "gyroid"], "option --step <path> is required"),
    ];
    assert_usage_errors(cases);

    let same = run_cli(&["--preset", "gyroid", "--step", &step, "--report", &step]);
    assert_exit(&same, 2);
    assert!(stderr_text(&same).contains("must be different paths"));

    let extra = run_cli(&[
        "--preset", "gyroid", "--param", "a=1", "--step", &step, "--report", &report,
    ]);
    assert_exit(&extra, 2);
    assert!(stderr_text(&extra).contains("preset `gyroid` has no parameters"));
    assert!(!Path::new(&step).exists());
    assert!(!Path::new(&report).exists());
    assert_eq!(fs::read_dir(dir.path()).expect("list temp dir").count(), 0);
}

#[test]
fn gyroid_formula_exit_criteria_cell_exports_and_reports() {
    let dir = TempDir::new("gyroid");
    let step_path = dir.file("gyroid.step");
    let report_path = dir.file("gyroid.json");
    let output = run_cli(&[
        "--formula",
        GYROID_FORMULA,
        "--cell-size",
        "10",
        "--level",
        "0",
        "--thickness",
        "0.5",
        "--step",
        &step_path,
        "--report",
        &report_path,
    ]);
    assert_exit(&output, 0);
    let stdout = stdout_text(&output);
    assert!(stdout.contains("tpms-cli: export complete (formula)"));
    assert!(stdout.contains("max estimated error="));
    assert!(stdout.contains("limit 1e-3 * L="));
    assert!(stdout.contains("solid_bodies=3 single_solid=false"));
    assert!(stdout.contains("timings_ms: field="));
    assert!(stdout.contains("thickness (approximate field-offset)"));
    let step = fs::read_to_string(&step_path).expect("read gyroid STEP");
    let report = fs::read_to_string(&report_path).expect("read gyroid report");
    assert_gyroid_report(&report, &step, GYROID_FORMULA);
    assert!(report.ends_with("}\n"));
    let mut names = fs::read_dir(dir.path())
        .expect("list outputs")
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names,
        vec![String::from("gyroid.json"), String::from("gyroid.step")]
    );
}

#[test]
fn schwarz_p_exports_stl_and_csv_and_is_deterministic() {
    let dir = TempDir::new("schwarz-p-exchange");
    let step_path = dir.file("cell.step");
    let stl_path = dir.file("cell.stl");
    let csv_path = dir.file("cell.csv");
    let report_path = dir.file("cell.json");
    let args = [
        "--preset",
        "schwarz-p",
        "--step",
        &step_path,
        "--stl",
        &stl_path,
        "--stl-tolerance",
        "0.02",
        "--csv",
        &csv_path,
        "--csv-sections",
        "validation,parameters",
        "--report",
        &report_path,
    ];
    let output = run_cli(&args);
    assert_exit(&output, 0);
    let stdout = stdout_text(&output);
    assert!(stdout.contains("export STL: bytes="));
    assert!(stdout.contains("tolerance=0.020000 mm"));
    assert!(stdout.contains("export CSV: bytes="));
    assert!(stdout.contains("sections=Parameters,Validation"));
    assert!(stdout.contains("wrote STL:"));
    assert!(stdout.contains("wrote CSV:"));
    let report = fs::read_to_string(&report_path).expect("read report");
    let step = fs::read_to_string(&step_path).expect("read STEP");
    let stl = fs::read(&stl_path).expect("read STL");
    let csv = fs::read_to_string(&csv_path).expect("read CSV");
    assert_eq!(json_field(&report, "step_sha256").len(), 64);
    let recorded_bytes: usize = json_field(&report, "bytes")
        .parse()
        .expect("STL bytes in report");
    assert_eq!(recorded_bytes, stl.len());
    assert_eq!(json_field(&report, "chordal_tolerance_mm"), "0.02");
    let max_deviation: f64 = json_field(&report, "max_sampled_deviation_mm")
        .parse()
        .expect("sampled deviation");
    assert!(max_deviation <= 0.02, "{max_deviation}");
    let triangle_count: usize = json_field(&report, "triangle_count")
        .parse()
        .expect("triangle count");
    assert_eq!(stl.len(), 84 + 50 * triangle_count);
    assert_eq!(
        &stl[.."TPMS Workbench binary STL (mm)".len()],
        b"TPMS Workbench binary STL (mm)"
    );
    let recorded_stl_bytes: [u8; 4] = stl
        .get(80..84)
        .expect("STL triangle count")
        .try_into()
        .expect("four bytes");
    assert_eq!(
        usize::try_from(u32::from_le_bytes(recorded_stl_bytes)).expect("count fits usize"),
        triangle_count
    );
    // CSV: header, only Parameters then Validation, LF endings, finite values.
    assert!(csv.starts_with("version,section,scope,metric,value,unit,note\n"));
    assert!(csv.ends_with('\n'));
    assert!(!csv.contains('\r'));
    assert!(csv.contains("1,Parameters,specimen,thickness_mode,NominalFieldOffset,,"));
    assert!(csv.contains("1,Parameters,export,stl_tolerance_mm,0.020000000,mm,"));
    assert!(!csv.contains(",Metrics,"));
    assert!(
        csv.contains("1,Validation,\"cell[0,0,0]\",watertight,true,,every shell mesh"),
        "{csv}"
    );
    assert!(csv.contains("1,Validation,\"cell[0,0,0]\",chordal_tolerance_met,true,,sampled"));
    let lines: Vec<&str> = csv.lines().skip(1).collect();
    assert!(lines.iter().all(|line| line.starts_with("1,",)));
    let first_validation = lines
        .iter()
        .position(|line| line.contains(",Validation,"))
        .expect("validation row");
    let last_parameter = lines
        .iter()
        .rposition(|line| line.contains(",Parameters,"))
        .expect("parameter row");
    assert!(last_parameter < first_validation);
    assert!(report.contains("\"csv\": {"));
    assert!(report.contains("\"sections\": [\"Parameters\", \"Validation\"]"));
    assert!(report.contains("\"stl\": {"));
    assert!(step.contains("ISO-10303-21;"));

    assert_exchange_repeat_and_listing(&dir, &stl, &csv);
}

fn assert_exchange_repeat_and_listing(dir: &TempDir, stl: &[u8], csv: &str) {
    // A second run in a fresh directory produces identical STL and CSV bytes.
    let second = TempDir::new("schwarz-p-exchange-2");
    let step2 = second.file("cell.step");
    let stl2 = second.file("cell.stl");
    let csv2 = second.file("cell.csv");
    let output2 = run_cli(&[
        "--preset",
        "schwarz-p",
        "--step",
        &step2,
        "--stl",
        &stl2,
        "--stl-tolerance",
        "0.02",
        "--csv",
        &csv2,
        "--csv-sections",
        "validation,parameters",
    ]);
    assert_exit(&output2, 0);
    assert_eq!(fs::read(&stl2).expect("second STL"), stl);
    assert_eq!(fs::read_to_string(&csv2).expect("second CSV"), csv);
    let mut names = fs::read_dir(dir.path())
        .expect("list outputs")
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names,
        vec![
            String::from("cell.csv"),
            String::from("cell.json"),
            String::from("cell.step"),
            String::from("cell.stl"),
        ]
    );
}

#[test]
fn schwarz_p_preset_exports_single_solid_ap242() {
    let run = schwarz_p_baseline();
    assert!(run.stdout.contains("export complete (preset schwarz-p)"));
    assert!(run.stdout.contains("control_points minus=6 plus=6"));
    assert!(run.stdout.contains("solid_bodies=1 single_solid=true"));
    assert_eq!(json_field(&run.report, "source"), "preset");
    assert_eq!(json_field(&run.report, "preset"), "schwarz-p");
    assert_eq!(
        json_field(&run.report, "formula"),
        "cos(x) + cos(y) + cos(z)"
    );
    assert_eq!(json_field(&run.report, "error_limit_met"), "true");
    assert_eq!(json_field(&run.report, "shells"), "1");
    assert_eq!(json_field(&run.report, "solid_bodies"), "1");
    assert_eq!(json_field(&run.report, "single_solid"), "true");
    assert_eq!(json_field(&run.report, "genus"), "2");
    assert_eq!(json_field(&run.report, "euler_characteristic"), "-2");
    assert_eq!(json_field(&run.report, "step_schema"), "ap242");
    assert!(
        run.step
            .contains("FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));")
    );
    assert_eq!(run.step.matches("MANIFOLD_SOLID_BREP").count(), 1);
    assert_eq!(
        json_field(&run.report, "step_bytes")
            .parse::<usize>()
            .expect("numeric STEP byte count"),
        run.step.len()
    );
}

#[test]
fn schwarz_p_repeated_export_is_byte_deterministic() {
    let first = schwarz_p_baseline();
    let second = export_case("schwarz-p-repeat", &["--preset", "schwarz-p"]);
    assert_eq!(first.step, second.step);
    assert_eq!(strip_timings(&first.report), strip_timings(&second.report));
}

#[test]
fn ap214_formula_with_parameter_reports_binding_and_schema() {
    let run = export_case(
        "ap214",
        &[
            "--formula",
            AP214_FORMULA,
            "--param",
            "a=1",
            "--schema",
            "ap214",
        ],
    );
    assert!(run.stdout.contains("parameters: a=1"));
    assert!(run.stdout.contains("export: schema=ap214"));
    assert_eq!(json_field(&run.report, "source"), "formula");
    assert_eq!(json_field(&run.report, "preset"), "null");
    assert_eq!(json_field(&run.report, "formula"), AP214_FORMULA);
    assert!(
        run.report
            .contains("\"parameters\": {\n      \"a\": 1\n    }")
    );
    assert!(
        run.report
            .contains("cos(0.6283185307179586 * x) + cos(0.6283185307179586 * y)")
    );
    assert_eq!(json_field(&run.report, "step_schema"), "ap214");
    assert_eq!(
        json_field(&run.report, "phase_scale_mm_per_radian"),
        "1.5915494309189535"
    );
    assert_eq!(json_field(&run.report, "solid_bodies"), "1");
    assert_eq!(json_field(&run.report, "single_solid"), "true");
    assert!(run.step.contains("FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));"));
    assert!(
        run.step.contains(
            "APPLICATION_CONTEXT('core data for automotive mechanical design processes')"
        )
    );
    assert!(run.step.contains("'automotive_design',2000"));
    assert_eq!(run.step.matches("MANIFOLD_SOLID_BREP").count(), 1);
}

#[test]
fn schwarz_d_fails_with_typed_split_error_and_leaves_no_outputs() {
    let dir = TempDir::new("schwarz-d");
    let step = dir.file("schwarz-d.step");
    let report = dir.file("schwarz-d.json");
    let output = run_cli(&[
        "--preset",
        "schwarz-d",
        "--level",
        "0",
        "--thickness",
        "0.5",
        "--cell-size",
        "10",
        "--step",
        &step,
        "--report",
        &report,
    ]);
    assert_exit(&output, 1);
    let stderr = stderr_text(&output);
    assert!(stderr.contains("split layout for minus skin"), "{stderr}");
    assert!(stderr.contains("centre projection failed"), "{stderr}");
    assert!(stderr.contains("exceeds maximum"), "{stderr}");
    assert_eq!(stdout_text(&output), "");
    assert!(!Path::new(&step).exists());
    assert!(!Path::new(&report).exists());
    assert_eq!(fs::read_dir(dir.path()).expect("list temp dir").count(), 0);
}

#[test]
fn extra_positional_or_non_utf8_arguments_are_rejected() {
    let positional = run_cli(&["gyroid"]);
    assert_exit(&positional, 2);
    assert!(stderr_text(&positional).contains("unknown argument `gyroid`"));

    let mut command = Command::new(CLI);
    command.arg(OsStr::new("--preset"));
    command.arg(OsStr::new("gyroid"));
    command.arg(OsStr::new("--step"));
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        command.arg(std::ffi::OsString::from_vec(vec![0xff]));
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        command.arg(std::ffi::OsString::from_wide(&[0xd800]));
    }
    let output = command.output().expect("launch tpms-cli");
    assert_exit(&output, 2);
    assert!(stderr_text(&output).contains("valid UTF-8"));
}
