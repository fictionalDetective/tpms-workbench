// SPDX-License-Identifier: Apache-2.0

//! Build automation for the workspace.
//!
//! The gate is `cargo xtask check`. Its output contract:
//!
//! - one `PASS <stage>` line per stage that passed;
//! - on failure `FAIL <stage>`, the first 40 lines of the problem, the log path,
//!   and exit code 1;
//! - the full text of every failure is written to `target/xtask/check.log`.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};

const LOG_DIR: &str = "target/xtask";
const CHECK_LOG: &str = "target/xtask/check.log";
const LAST_FAIL: &str = "target/xtask/last-fail.txt";
const HEAD_LINES: usize = 40;
const SPDX_HEADER: &str = "// SPDX-License-Identifier: Apache-2.0";
const SPDX_REPORT_LIMIT: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Fmt,
    Clippy,
    Test,
    Spdx,
    Deny,
    Doc,
}

impl Stage {
    const ALL: [Self; 6] = [
        Self::Fmt,
        Self::Clippy,
        Self::Test,
        Self::Spdx,
        Self::Deny,
        Self::Doc,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Fmt => "fmt",
            Self::Clippy => "clippy",
            Self::Test => "test",
            Self::Spdx => "spdx",
            Self::Deny => "deny",
            Self::Doc => "doc",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.name() == name)
    }

    fn command(self) -> Command {
        let cargo = env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
        let mut cmd = Command::new(cargo);
        match self {
            Self::Fmt => return rustfmt(true),
            Self::Clippy => {
                cmd.args([
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ]);
            }
            Self::Test => {
                if nextest_available() {
                    cmd.args(["nextest", "run", "--workspace", "--no-tests=pass"]);
                } else {
                    cmd.args(["test", "--workspace"]);
                }
                // Pipeline §18 (P1-21, D-030): the gate must never accept a
                // changed snapshot automatically; only a human review may.
                cmd.env("INSTA_UPDATE", "no");
            }
            Self::Deny => {
                cmd.args(["deny", "check"]);
            }
            Self::Doc => {
                cmd.args(["doc", "--workspace", "--no-deps"]);
            }
            Self::Spdx => {}
        }
        cmd
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Check,
    Quick,
    Full,
}

/// `cargo fmt --all`, with `--check` for the gate and without it for `xtask fix`.
///
/// The gate must never rewrite the tree, so the two callers differ only in this flag.
fn rustfmt(check: bool) -> Command {
    let cargo = env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    let mut cmd = Command::new(cargo);
    cmd.args(["fmt", "--all"]);
    if check {
        cmd.arg("--check");
    }
    cmd
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        print_usage();
        return ExitCode::from(2);
    };

    let flags: Vec<String> = args.collect();
    match command.as_str() {
        "ci" => gate(Mode::Full),
        "help" | "--help" | "-h" => {
            print_usage();
            ExitCode::SUCCESS
        }
        "check" => match parse_mode(&flags) {
            Ok(mode) => gate(mode),
            Err(message) => {
                eprintln!("{message}");
                ExitCode::from(2)
            }
        },
        "fix" => match rustfmt(false).status() {
            Ok(status) if status.success() => {
                println!("PASS fmt (rewritten; run `cargo xtask check` next)");
                ExitCode::SUCCESS
            }
            Ok(_) => {
                eprintln!("FAIL fmt");
                ExitCode::from(1)
            }
            Err(err) => {
                eprintln!("could not run cargo: {err}");
                ExitCode::from(1)
            }
        },
        "dist" => dist(&flags),
        "sandbox" => sandbox(&flags),
        "upgrade" => upgrade(&flags),
        "docs" => docs(&flags),
        other => {
            if let Some(stage) = Stage::parse(other) {
                gate_stages(&[stage])
            } else {
                eprintln!("unknown command: {other}");
                print_usage();
                ExitCode::from(2)
            }
        }
    }
}

fn print_usage() {
    println!("cargo xtask <command> [flags]");
    println!();
    println!("  check             fmt + clippy + test (the gate)");
    println!("  check --quick     re-run only the stage that failed last time");
    println!("  check --full      check + spdx + deny + doc");
    println!("  ci                alias for check --full");
    println!("  fix               apply rustfmt (the fmt stage only checks)");
    println!(
        "  dist [--version X.Y.Z]   release build + staged files + MSI + portable ZIP (P0-20)"
    );
    println!(
        "  sandbox           write target/dist/smoke-test.wsb for the clean-machine test (P0-22)"
    );
    println!(
        "  upgrade [--from X --to Y]  build build-N and build-N+1 MSIs + upgrade-test.wsb (P0-23)"
    );
    println!("  docs              build the mdBook site (docs/ -> docs/book) (P0-24)");
    println!("  fmt|clippy|test|spdx|deny|doc   run one stage");
    println!();
    println!("Failures print {HEAD_LINES} lines and are logged to {CHECK_LOG}.");
}

// ---------------------------------------------------------------------------
// `cargo xtask dist` (P0-20): release binary, staged files, MSI, portable ZIP.
//
// Outputs (all under target/dist/, which is git-ignored):
//   THIRD-PARTY-LICENSES.html
//   TPMS-Workbench-<version>-x64/              staged files (the portable folder)
//   TPMS-Workbench-<version>-x64.msi           WiX v7 installer
//   TPMS-Workbench-<version>-x64.msi.sha256    its SHA-256 checksum
//   TPMS-Workbench-<version>-x64-portable.zip  the staged folder zipped
//   TPMS-Workbench-<version>-x64-portable.zip.sha256  its SHA-256 checksum
// ---------------------------------------------------------------------------

const APP_MANIFEST: &str = "crates/tpms-app/Cargo.toml";
const DIST_DIR: &str = "target/dist";
const FONT_MARKER: &str = "<!-- FONT-LICENCE-TEXTS -->";
/// The four font licence texts D-002 requires in `THIRD-PARTY-LICENSES.html`:
/// `Ubuntu-Light` and `NotoEmoji` (epaint default fonts) plus `Inter` and
/// `JetBrains Mono`.
const FONT_LICENCES: [(&str, &str); 4] = [
    (
        "Ubuntu Light (Ubuntu Font Licence 1.0) - egui default font",
        "crates/tpms-app/assets/fonts/Ubuntu-Light-UFL.txt",
    ),
    (
        "Noto Emoji (SIL Open Font License 1.1) - egui default font",
        "crates/tpms-app/assets/fonts/NotoEmoji-OFL.txt",
    ),
    (
        "Inter (SIL Open Font License 1.1)",
        "crates/tpms-app/assets/fonts/Inter-LICENSE.txt",
    ),
    (
        "JetBrains Mono (SIL Open Font License 1.1)",
        "crates/tpms-app/assets/fonts/JetBrainsMono-OFL.txt",
    ),
];

fn cargo() -> String {
    env::var("CARGO").unwrap_or_else(|_| String::from("cargo"))
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn dist(flags: &[String]) -> ExitCode {
    match run_dist(flags) {
        Ok(()) => {
            println!("dist: PASS");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("dist: FAIL");
            for line in message.lines() {
                eprintln!("  {line}");
            }
            ExitCode::from(1)
        }
    }
}

fn run_dist(flags: &[String]) -> Result<(), String> {
    let root = workspace_root();
    let version = dist_version(&root, flags)?;
    let dist_dir = root.join(DIST_DIR);
    let staging = dist_dir.join(format!("TPMS-Workbench-{version}-x64"));
    let msi = dist_dir.join(format!("TPMS-Workbench-{version}-x64.msi"));
    let zip = dist_dir.join(format!("TPMS-Workbench-{version}-x64-portable.zip"));
    let html = dist_dir.join("THIRD-PARTY-LICENSES.html");
    fs::create_dir_all(&dist_dir)
        .map_err(|err| format!("cannot create {}: {err}", dist_dir.display()))?;

    println!("== building tpms-app (release)");
    let mut build = Command::new(cargo());
    build
        .args(["build", "--release", "--locked", "-p", "tpms-app"])
        .current_dir(&root);
    run_visible(&mut build, "cargo build --release")?;

    println!("== staging files in {}", staging.display());
    if staging.exists() {
        fs::remove_dir_all(&staging)
            .map_err(|err| format!("cannot clear {}: {err}", staging.display()))?;
    }
    fs::create_dir_all(&staging)
        .map_err(|err| format!("cannot create {}: {err}", staging.display()))?;
    copy_into(
        &root.join("target/release/tpms-app.exe"),
        &staging.join("tpms-app.exe"),
    )?;
    for doc in ["LICENSE", "NOTICE"] {
        copy_into(&root.join(doc), &staging.join(doc))?;
    }

    println!("== generating THIRD-PARTY-LICENSES.html (cargo-about + 4 font licences)");
    generate_licences(&root, &html)?;
    copy_into(&html, &staging.join("THIRD-PARTY-LICENSES.html"))?;

    println!("== building MSI with WiX");
    build_msi(&root, &version, &staging, &msi)?;

    println!("== packing portable ZIP");
    make_zip(&staging, &zip)?;

    println!("== writing SHA-256 checksum files");
    let msi_sha = write_checksum_for(&msi)?;
    let zip_sha = write_checksum_for(&zip)?;

    for (label, path) in [
        ("THIRD-PARTY-LICENSES.html", &html),
        ("staged folder", &staging),
        ("MSI", &msi),
        ("MSI SHA-256", &msi_sha),
        ("portable ZIP", &zip),
        ("portable ZIP SHA-256", &zip_sha),
    ] {
        println!("   {label}: {}", display_from(&root, path));
    }
    Ok(())
}

/// `--version X.Y.Z` overrides the version from `tpms-app`'s manifest (used by the
/// upgrade/downgrade tests in P0-23, which need two MSIs that differ only in version).
fn dist_version(root: &Path, flags: &[String]) -> Result<String, String> {
    let mut override_version: Option<String> = None;
    let mut iter = flags.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--version" => {
                let value = iter
                    .next()
                    .ok_or_else(|| String::from("--version needs a value, e.g. --version 0.1.0"))?;
                override_version = Some(value.clone());
            }
            other => return Err(format!("unknown flag: {other}")),
        }
    }
    let version = if let Some(value) = override_version {
        value
    } else {
        let text = fs::read_to_string(root.join(APP_MANIFEST))
            .map_err(|err| format!("cannot read {APP_MANIFEST}: {err}"))?;
        parse_manifest_version(&text)
            .ok_or_else(|| format!("no [package] version in {APP_MANIFEST}"))?
    };
    validate_msi_version(&version)?;
    Ok(version)
}

fn parse_manifest_version(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "version"
        {
            return Some(String::from(value.trim().trim_matches('"')));
        }
    }
    None
}

/// Windows Installer `ProductVersion` is 1-3 dot-separated numbers: major and minor
/// at most 255, build at most 65535.
fn validate_msi_version(version: &str) -> Result<(), String> {
    let fields: Vec<&str> = version.split('.').collect();
    let limits = [255_u32, 255, 65_535];
    if fields.is_empty() || fields.len() > limits.len() {
        return Err(format!(
            "invalid version '{version}': use major.minor.patch (1-3 numeric fields)"
        ));
    }
    for (index, field) in fields.iter().enumerate() {
        let limit = limits[index];
        if field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(format!(
                "invalid version '{version}': every field must be a number"
            ));
        }
        let value: u32 = field
            .parse()
            .map_err(|_| format!("invalid version '{version}': field out of range"))?;
        if value > limit {
            return Err(format!(
                "invalid version '{version}': field {} must be at most {limit}",
                index + 1
            ));
        }
    }
    Ok(())
}

fn display_from(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn copy_into(from: &Path, to: &Path) -> Result<(), String> {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|err| format!("cannot copy {} to {}: {err}", from.display(), to.display()))
}

fn run_visible(command: &mut Command, label: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|err| format!("could not run {label}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed ({status})"))
    }
}

fn run_captured(command: &mut Command, label: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|err| format!("could not run {label}: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} failed ({})\n{}",
            output.status,
            merged(&output)
        ))
    }
}

/// Run `cargo about generate` with `installer/licenses.hbs`, then fill the template's
/// font marker with the four licence texts D-002 requires.
fn generate_licences(root: &Path, output: &Path) -> Result<(), String> {
    let template = root.join("installer").join("licenses.hbs");
    let mut cmd = Command::new(cargo());
    cmd.args(["about", "generate", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .arg("--config")
        .arg(root.join("about.toml"))
        .args(["--locked", "--output-file"])
        .arg(output)
        .arg(&template)
        .current_dir(root);
    let result = run_captured(&mut cmd, "cargo about generate");
    if let Err(message) = result {
        return Err(format!(
            "{message}\n(cargo-about must be installed, see docs/guide/07-first-day-machine-setup.md)"
        ));
    }
    let text = fs::read_to_string(output)
        .map_err(|err| format!("cannot read {}: {err}", output.display()))?;
    if !text.contains(FONT_MARKER) {
        return Err(format!(
            "installer/licenses.hbs no longer contains the {FONT_MARKER} marker"
        ));
    }
    let section = font_licences_html(root)?;
    fs::write(output, text.replacen(FONT_MARKER, &section, 1))
        .map_err(|err| format!("cannot write {}: {err}", output.display()))
}

fn font_licences_html(root: &Path) -> Result<String, String> {
    let mut html = String::new();
    for (title, relative) in FONT_LICENCES {
        let text = fs::read_to_string(root.join(relative))
            .map_err(|err| format!("cannot read font licence {relative}: {err}"))?;
        html.push_str("        <h3>");
        html.push_str(title);
        html.push_str("</h3>\n        <pre class=\"license-text\">");
        html.push_str(&escape_html(&text));
        html.push_str("</pre>\n");
    }
    Ok(html)
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

fn build_msi(root: &Path, version: &str, staging: &Path, msi: &Path) -> Result<(), String> {
    let wix = env::var("WIX").unwrap_or_else(|_| String::from("wix"));
    let staging = staging
        .to_str()
        .ok_or_else(|| String::from("staging path is not valid UTF-8"))?;
    let mut cmd = Command::new(wix);
    cmd.args([
        "build",
        "installer/tpms-workbench.wxs",
        "-arch",
        "x64",
        "-ext",
        "WixToolset.UI.wixext",
        "-d",
        &format!("Version={version}"),
        "-d",
        &format!("StagingDir={staging}"),
        "-o",
    ])
    .arg(msi)
    .current_dir(root);
    run_captured(&mut cmd, "wix build").map_err(|message| {
        format!(
            "{message}\n(WiX v7 with the UI extension is required: `wix eula accept wix7` and `wix extension add WixToolset.UI.wixext`; see installer/README.md)"
        )
    })
}

fn make_zip(staging: &Path, zip: &Path) -> Result<(), String> {
    // Zip the staging folder itself, so extracting gives TPMS-Workbench-<ver>-x64\
    // with the exe and licence files inside rather than scattering them in the cwd.
    let script = format!(
        "Compress-Archive -Path '{}' -DestinationPath '{}' -Force",
        staging.display().to_string().replace('\'', "''"),
        zip.display().to_string().replace('\'', "''")
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    run_captured(&mut cmd, "Compress-Archive")
}

/// SHA-256 of a file as 64 lowercase hex digits, via PowerShell + .NET
/// (`SHA256` directly, no extra crate and no module autoload; `Compress-Archive`
/// already requires PowerShell).
fn sha256_file(path: &Path) -> Result<String, String> {
    let script = format!(
        "$s = [IO.File]::OpenRead('{}'); try {{ ([BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($s))).Replace('-', '') }} finally {{ $s.Dispose() }}",
        path.display().to_string().replace('\'', "''")
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    let output = cmd
        .output()
        .map_err(|err| format!("could not run SHA-256 PowerShell: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "SHA-256 PowerShell failed ({})\n{}",
            output.status,
            merged(&output)
        ));
    }
    parse_sha256(&String::from_utf8_lossy(&output.stdout))
}

/// Accepts exactly 64 hex digits (any case, surrounding whitespace/newline allowed)
/// and returns them lowercase.
fn parse_sha256(text: &str) -> Result<String, String> {
    let hash = text.trim().to_ascii_lowercase();
    if hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(hash)
    } else {
        Err(format!("unexpected SHA-256 output: {text:?}"))
    }
}

/// One line in `sha256sum` format (`<hex>  <name>\n`), so both `sha256sum -c` and a
/// PowerShell hash comparison can check an artifact.
fn checksum_line(file_name: &str, hash: &str) -> String {
    format!("{hash}  {file_name}\n")
}

/// Writes `<artifact>.sha256` beside the artifact in `sha256sum` format and returns
/// the sidecar's path.
fn write_checksum_for(artifact: &Path) -> Result<PathBuf, String> {
    let name = artifact
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no UTF-8 file name", artifact.display()))?;
    let hash = sha256_file(artifact)?;
    let mut sidecar_name = artifact.as_os_str().to_os_string();
    sidecar_name.push(".sha256");
    let sidecar = PathBuf::from(sidecar_name);
    fs::write(&sidecar, checksum_line(name, &hash))
        .map_err(|err| format!("cannot write {}: {err}", sidecar.display()))?;
    Ok(sidecar)
}

// ---------------------------------------------------------------------------
// `cargo xtask sandbox` (P0-22): Windows Sandbox configuration for the clean-machine
// lifecycle test. Fills `installer/smoke-test.wsb.template` with absolute host paths
// and writes `target/dist/smoke-test.wsb`; `installer/smoke-test.ps1` runs inside.
// ---------------------------------------------------------------------------

const WSB_TEMPLATE: &str = "installer/smoke-test.wsb.template";
const UPGRADE_WSB_TEMPLATE: &str = "installer/upgrade-test.wsb.template";
const UPGRADE_DEFAULT_FROM: &str = "0.1.0";
const UPGRADE_DEFAULT_TO: &str = "0.2.0";

fn sandbox(flags: &[String]) -> ExitCode {
    match run_sandbox(flags) {
        Ok(()) => {
            println!("sandbox: PASS");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("sandbox: FAIL");
            for line in message.lines() {
                eprintln!("  {line}");
            }
            ExitCode::from(1)
        }
    }
}

fn run_sandbox(flags: &[String]) -> Result<(), String> {
    if let Some(flag) = flags.first() {
        return Err(format!("unknown flag: {flag}"));
    }
    let root = workspace_root();
    // Same folder as DIST_DIR, joined with backslashes so `<HostFolder>` gets a native path.
    let dist = root.join("target").join("dist");
    let msis = msi_names(&dist)?;
    if msis.len() != 1 {
        return Err(if msis.is_empty() {
            format!(
                "no TPMS-Workbench-*-x64.msi in {} (run `cargo xtask dist` first)",
                dist.display()
            )
        } else {
            format!(
                "{} MSIs in {} ({}): the lifecycle test installs one — keep one MSI in {}",
                msis.len(),
                dist.display(),
                msis.join(", "),
                dist.display()
            )
        });
    }
    let template_path = root.join(WSB_TEMPLATE);
    let template = fs::read_to_string(&template_path)
        .map_err(|err| format!("cannot read {}: {err}", template_path.display()))?;
    println!("== self-test of installer/smoke-test.ps1");
    run_script_selftest(&root, "installer/smoke-test.ps1")?;
    let script_dir = root.join("installer");
    let xml = render_wsb(&template, &script_dir, &dist)?;
    let wsb = dist.join("smoke-test.wsb");
    fs::write(&wsb, xml).map_err(|err| format!("cannot write {}: {err}", wsb.display()))?;
    let out_dir = dist.join("sandbox");
    println!("== Windows Sandbox configuration for the P0-22 lifecycle test");
    println!("   MSI installed inside the sandbox: {}", msis[0]);
    println!("   wrote {}", display_from(&root, &wsb));
    println!(
        "   report and logs will be written to {}",
        display_from(&root, &out_dir)
    );
    println!(
        "   open {} to run it (Windows Pro/Enterprise with Windows Sandbox enabled)",
        display_from(&root, &wsb)
    );
    Ok(())
}

/// Names of `TPMS-Workbench-<version>-x64.msi` files in `dist`, sorted.
fn msi_names(dist: &Path) -> Result<Vec<String>, String> {
    let entries =
        fs::read_dir(dist).map_err(|err| format!("cannot read {}: {err}", dist.display()))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("cannot read {}: {err}", dist.display()))?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if let Some(rest) = name.strip_prefix("TPMS-Workbench-")
            && rest.strip_suffix("-x64.msi").is_some()
        {
            names.push(String::from(name));
        }
    }
    names.sort();
    Ok(names)
}

/// Fill a Sandbox template's `{{...}}` markers with XML-escaped values.
fn render_wsb_template(
    template: &str,
    template_name: &str,
    replacements: &[(&str, &str)],
) -> Result<String, String> {
    let mut xml = String::from(template);
    for (marker, value) in replacements {
        if !template.contains(marker) {
            return Err(format!("{template_name} must contain {marker}"));
        }
        xml = xml.replace(marker, &escape_html(value));
    }
    if xml.contains("{{") || xml.contains("}}") {
        return Err(format!(
            "{template_name} still contains an unreplaced marker"
        ));
    }
    Ok(xml)
}

/// Fill the smoke-test template's `{{SCRIPT_DIR}}` and `{{DIST_DIR}}` markers with
/// XML-escaped absolute host paths.
fn render_wsb(template: &str, script_dir: &Path, dist_dir: &Path) -> Result<String, String> {
    render_wsb_template(
        template,
        WSB_TEMPLATE,
        &[
            ("{{SCRIPT_DIR}}", &script_dir.display().to_string()),
            ("{{DIST_DIR}}", &dist_dir.display().to_string()),
        ],
    )
}

/// Fill the upgrade-test template's path and version markers.
fn render_upgrade_wsb(
    template: &str,
    script_dir: &Path,
    dist_dir: &Path,
    from: &str,
    to: &str,
) -> Result<String, String> {
    render_wsb_template(
        template,
        UPGRADE_WSB_TEMPLATE,
        &[
            ("{{SCRIPT_DIR}}", &script_dir.display().to_string()),
            ("{{DIST_DIR}}", &dist_dir.display().to_string()),
            ("{{FROM_VERSION}}", from),
            ("{{TO_VERSION}}", to),
        ],
    )
}

/// Run a lifecycle script's `-SelfTest` (its machine-safe helper checks) so a broken
/// script is reported before the user opens the Sandbox file.
fn run_script_selftest(root: &Path, script_name: &str) -> Result<(), String> {
    let script = root
        .join("installer")
        .join(script_name.replace("installer/", ""));
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&script)
    .arg("-SelfTest")
    .current_dir(root);
    let output = cmd
        .output()
        .map_err(|err| format!("could not run PowerShell: {err}"))?;
    for line in merged(&output).lines() {
        println!("   {line}");
    }
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{script_name} -SelfTest failed ({})",
            output.status
        ))
    }
}

// ---------------------------------------------------------------------------
// `cargo xtask upgrade` (P0-23): builds build N and build N+1 MSIs (`cargo xtask
// dist --version ...` for each) and writes `target/dist/upgrade-test.wsb`;
// `installer/upgrade-test.ps1` runs inside the Sandbox.
// ---------------------------------------------------------------------------

fn upgrade(flags: &[String]) -> ExitCode {
    match run_upgrade(flags) {
        Ok(()) => {
            println!("upgrade: PASS");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("upgrade: FAIL");
            for line in message.lines() {
                eprintln!("  {line}");
            }
            ExitCode::from(1)
        }
    }
}

fn run_upgrade(flags: &[String]) -> Result<(), String> {
    let (from, to) = upgrade_versions(flags)?;
    let root = workspace_root();
    for version in [&from, &to] {
        println!("== building build {version} for the upgrade test");
        run_dist(&[String::from("--version"), version.clone()])?;
    }
    let dist = root.join("target").join("dist");
    let from_msi = dist.join(format!("TPMS-Workbench-{from}-x64.msi"));
    let to_msi = dist.join(format!("TPMS-Workbench-{to}-x64.msi"));
    for path in [&from_msi, &to_msi] {
        if !path.is_file() {
            return Err(format!("missing {}", path.display()));
        }
    }
    let template_path = root.join(UPGRADE_WSB_TEMPLATE);
    let template = fs::read_to_string(&template_path)
        .map_err(|err| format!("cannot read {}: {err}", template_path.display()))?;
    println!("== self-test of installer/upgrade-test.ps1");
    run_script_selftest(&root, "installer/upgrade-test.ps1")?;
    let script_dir = root.join("installer");
    let xml = render_upgrade_wsb(&template, &script_dir, &dist, &from, &to)?;
    let wsb = dist.join("upgrade-test.wsb");
    fs::write(&wsb, xml).map_err(|err| format!("cannot write {}: {err}", wsb.display()))?;
    let out_dir = dist.join("sandbox").join("upgrade");
    println!("== Windows Sandbox configuration for the P0-23 upgrade/downgrade test");
    println!("   N     (older) MSI: {from}");
    println!("   N+1   (newer) MSI: {to}");
    println!("   wrote {}", display_from(&root, &wsb));
    println!(
        "   report and logs will be written to {}",
        display_from(&root, &out_dir)
    );
    println!(
        "   open {} to run it (Windows Pro/Enterprise with Windows Sandbox enabled)",
        display_from(&root, &wsb)
    );
    Ok(())
}

/// `--from X --to Y` for the upgrade test (defaults `0.1.0` -> `0.2.0`).
fn upgrade_versions(flags: &[String]) -> Result<(String, String), String> {
    let mut from = String::from(UPGRADE_DEFAULT_FROM);
    let mut to = String::from(UPGRADE_DEFAULT_TO);
    let mut iter = flags.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--from" => {
                let value = iter
                    .next()
                    .ok_or_else(|| String::from("--from needs a version, e.g. --from 0.1.0"))?;
                from.clone_from(value);
            }
            "--to" => {
                let value = iter
                    .next()
                    .ok_or_else(|| String::from("--to needs a version, e.g. --to 0.2.0"))?;
                to.clone_from(value);
            }
            other => return Err(format!("unknown flag: {other}")),
        }
    }
    validate_msi_version(&from)?;
    validate_msi_version(&to)?;
    if version_tuple(&from) >= version_tuple(&to) {
        return Err(format!("--from {from} must be older than --to {to}"));
    }
    Ok((from, to))
}

/// Numeric `[major, minor, build]` of an already-validated MSI version.
fn version_tuple(version: &str) -> [u32; 3] {
    let mut parts = [0_u32; 3];
    for (slot, field) in parts.iter_mut().zip(version.split('.')) {
        *slot = field.parse().unwrap_or(0);
    }
    parts
}

// ---------------------------------------------------------------------------
// `cargo xtask docs` (P0-24): build the mdBook site from `docs/`. The GitHub
// Pages workflow runs the same `mdbook build docs`; this target exists so the
// book is buildable from a local checkout without remembering the path.
// ---------------------------------------------------------------------------

fn docs(flags: &[String]) -> ExitCode {
    match run_docs(flags) {
        Ok(()) => {
            println!("docs: PASS");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("docs: FAIL");
            for line in message.lines() {
                eprintln!("  {line}");
            }
            ExitCode::from(1)
        }
    }
}

fn run_docs(flags: &[String]) -> Result<(), String> {
    if let Some(flag) = flags.first() {
        return Err(format!("unknown flag: {flag}"));
    }
    let root = workspace_root();
    let mut cmd = Command::new("mdbook");
    cmd.arg("build").arg(root.join("docs")).current_dir(&root);
    let output = cmd.output().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            String::from("mdbook is not on PATH; install it with `cargo install mdbook --locked`")
        } else {
            format!("could not run mdbook: {err}")
        }
    })?;
    for line in merged(&output).lines() {
        println!("   {line}");
    }
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("mdbook build docs failed ({})", output.status))
    }
}

fn parse_mode(flags: &[String]) -> Result<Mode, String> {
    flags
        .iter()
        .try_fold(Mode::Check, |_mode, flag| match flag.as_str() {
            "--quick" => Ok(Mode::Quick),
            "--full" => Ok(Mode::Full),
            other => Err(format!("unknown flag: {other}")),
        })
}

fn gate(mode: Mode) -> ExitCode {
    let stages = match mode {
        Mode::Check => vec![Stage::Fmt, Stage::Clippy, Stage::Test],
        Mode::Full => Stage::ALL.to_vec(),
        Mode::Quick => {
            let recorded = read_last_fail();
            if recorded.is_empty() {
                vec![Stage::Fmt, Stage::Clippy, Stage::Test]
            } else {
                recorded
            }
        }
    };
    gate_stages(&stages)
}

fn gate_stages(stages: &[Stage]) -> ExitCode {
    let log_path = PathBuf::from(CHECK_LOG);
    let mut failures: Vec<(Stage, String)> = Vec::new();

    for stage in stages {
        let (passed, text) = run_stage(*stage);
        if passed {
            let detail = pass_detail(*stage, &text);
            println!("PASS {}{}", stage.name(), render_detail(detail));
        } else {
            failures.push((*stage, text));
        }
    }

    if failures.is_empty() {
        if let Err(err) = clear_last_fail() {
            eprintln!("could not clear {LAST_FAIL}: {err}");
        }
        // A stale failure log after a green run is a trap for whoever reads it next:
        // the point of the file is that its presence means the last run failed.
        if let Err(err) = fs::remove_file(&log_path)
            && err.kind() != io::ErrorKind::NotFound
        {
            eprintln!("could not remove {}: {err}", log_path.display());
        }
        println!("gate: PASS ({})", plural(stages.len()));
        return ExitCode::SUCCESS;
    }

    print!("{}", render_failures(&failures, stages.len(), &log_path));
    if let Err(err) = write_log(&failures, &log_path) {
        eprintln!("could not write {}: {err}", log_path.display());
    }
    if let Err(err) = record_last_fail(&failures) {
        eprintln!("could not write {LAST_FAIL}: {err}");
    }
    ExitCode::from(1)
}

/// Run one stage. `spdx` runs in-process; everything else is a cargo subprocess.
fn run_stage(stage: Stage) -> (bool, String) {
    if stage == Stage::Spdx {
        return spdx_check();
    }
    match stage.command().output() {
        Ok(output) if output.status.success() => (true, merged(&output)),
        Ok(output) => (false, merged(&output)),
        Err(err) => (false, format!("could not run cargo: {err}")),
    }
}

fn merged(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text
}

/// Licence provenance is a property of the tree, so the file list comes from git:
/// `target/` and untracked files can never enter the walk.
fn spdx_check() -> (bool, String) {
    let files = match tracked_rust_files() {
        Ok(files) => files,
        Err(err) => return (false, format!("could not list tracked files: {err}")),
    };
    if files.is_empty() {
        return (false, String::from("no tracked .rs files"));
    }

    let mut missing: Vec<String> = Vec::new();
    for path in &files {
        match fs::read_to_string(path) {
            Ok(text) if has_header(&text) => {}
            _ => missing.push(path.clone()),
        }
    }

    if missing.is_empty() {
        return (true, format!("{} files", files.len()));
    }
    (false, render_missing(&missing))
}

fn has_header(text: &str) -> bool {
    text.lines()
        .next()
        .is_some_and(|line| line.trim_end() == SPDX_HEADER)
}

fn tracked_rust_files() -> io::Result<Vec<String>> {
    let output = Command::new("git").args(["ls-files", "-z"]).output()?;
    if !output.status.success() {
        return Err(io::Error::other("git ls-files failed"));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        })
        .map(str::to_string)
        .collect())
}

fn render_missing(missing: &[String]) -> String {
    let mut report = format!("missing `{SPDX_HEADER}` on the first line:\n");
    for path in missing.iter().take(SPDX_REPORT_LIMIT) {
        report.push_str(path);
        report.push('\n');
    }
    let omitted = missing.len().saturating_sub(SPDX_REPORT_LIMIT);
    if omitted > 0 {
        report.push_str("... ");
        report.push_str(&omitted.to_string());
        report.push_str(" more\n");
    }
    report
}

/// A short, honest detail line for a passing stage: the test count, so that
/// "six tests passed" and "nothing ran" never look the same.
fn pass_detail(stage: Stage, output: &str) -> Option<String> {
    match stage {
        Stage::Spdx => Some(output.trim().to_string()),
        Stage::Test => output.lines().map(str::trim).find_map(|line| {
            if let Some((_, rest)) = line.split_once(']') {
                let rest = rest.trim();
                if rest.contains("tests run:") {
                    return Some(rest.to_string());
                }
            }
            line.starts_with("test result:").then(|| line.to_string())
        }),
        _ => None,
    }
}

fn render_detail(detail: Option<String>) -> String {
    detail.map_or_else(String::new, |text| format!(" ({text})"))
}

fn plural(stages: usize) -> String {
    if stages == 1 {
        String::from("1 stage")
    } else {
        format!("{stages} stages")
    }
}

fn render_failures(failures: &[(Stage, String)], total: usize, log: &Path) -> String {
    let blocks: String = failures
        .iter()
        .map(|(stage, text)| render_failure(*stage, text, log))
        .collect();
    format!(
        "{blocks}gate: FAIL ({} of {})\n",
        failures.len(),
        plural(total)
    )
}

fn render_failure(stage: Stage, output: &str, log: &Path) -> String {
    let lines: Vec<&str> = output.lines().collect();
    let kept = lines.len().min(HEAD_LINES);
    let omitted = lines.len() - kept;

    let mut head = String::new();
    for line in &lines[..kept] {
        head.push_str("  ");
        head.push_str(line);
        head.push('\n');
    }
    let tail = if omitted == 0 {
        String::new()
    } else {
        format!("  ... {omitted} more lines\n")
    };
    format!(
        "FAIL {}\n{head}{tail}  log: {}\n",
        stage.name(),
        log.display()
    )
}

fn write_log(failures: &[(Stage, String)], log: &Path) -> io::Result<()> {
    fs::create_dir_all(LOG_DIR)?;
    let mut text = String::new();
    for (stage, body) in failures {
        text.push_str("===== FAIL ");
        text.push_str(stage.name());
        text.push_str(" =====\n");
        text.push_str(body);
        text.push_str(if body.ends_with('\n') { "\n" } else { "\n\n" });
    }
    fs::write(log, text)
}

fn record_last_fail(failures: &[(Stage, String)]) -> io::Result<()> {
    fs::create_dir_all(LOG_DIR)?;
    let names: Vec<&str> = failures.iter().map(|(stage, _)| stage.name()).collect();
    fs::write(LAST_FAIL, names.join("\n"))
}

fn clear_last_fail() -> io::Result<()> {
    match fs::remove_file(LAST_FAIL) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

fn read_last_fail() -> Vec<Stage> {
    fs::read_to_string(LAST_FAIL).map_or_else(
        |_| Vec::new(),
        |text| text.lines().filter_map(Stage::parse).collect(),
    )
}

fn nextest_available() -> bool {
    let cargo = env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    Command::new(cargo)
        .args(["nextest", "--version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_line_is_exact() {
        assert_eq!(format!("PASS {}", Stage::Clippy.name()), "PASS clippy");
    }

    #[test]
    fn failures_render_head_and_log_path() {
        let body = (1..=50)
            .map(|n| format!("error line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let log = Path::new("target/xtask/check.log");
        let rendered = render_failure(Stage::Test, &body, log);

        assert!(rendered.starts_with("FAIL test\n"), "{rendered}");
        assert!(rendered.contains("  error line 1\n"), "{rendered}");
        assert!(rendered.contains("  error line 40\n"), "{rendered}");
        assert!(!rendered.contains("error line 41"), "{rendered}");
        assert!(rendered.contains("  ... 10 more lines\n"), "{rendered}");
        assert!(
            rendered.contains("  log: target/xtask/check.log\n"),
            "{rendered}"
        );
    }

    #[test]
    fn short_failures_are_not_truncated() {
        let rendered = render_failure(Stage::Fmt, "a\nb", Path::new("l"));
        assert!(rendered.contains("  a\n  b\n"), "{rendered}");
        assert!(!rendered.contains("more lines"), "{rendered}");
    }

    #[test]
    fn summary_reports_the_failing_fraction() {
        let failures = vec![(Stage::Clippy, String::from("boom"))];
        let rendered = render_failures(&failures, 3, Path::new("l"));
        assert!(
            rendered.ends_with("gate: FAIL (1 of 3 stages)\n"),
            "{rendered}"
        );
    }

    #[test]
    fn pass_detail_reports_nextest_counts() {
        let output =
            "   Compiling xtask\n     Summary [   0.1s] 6 tests run: 6 passed, 0 skipped\n";
        assert_eq!(
            pass_detail(Stage::Test, output),
            Some(String::from("6 tests run: 6 passed, 0 skipped"))
        );
    }

    #[test]
    fn pass_detail_reports_cargo_test_counts() {
        let output = "test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured\n";
        assert_eq!(
            pass_detail(Stage::Test, output),
            Some(String::from(
                "test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured"
            ))
        );
    }

    #[test]
    fn pass_detail_is_only_for_stages_that_have_one() {
        assert_eq!(pass_detail(Stage::Fmt, "6 tests run: 6 passed"), None);
        assert_eq!(
            pass_detail(Stage::Spdx, "14 files"),
            Some(String::from("14 files"))
        );
        assert_eq!(render_detail(None), "");
        assert_eq!(
            render_detail(Some(String::from("1 test run: 1 passed"))),
            " (1 test run: 1 passed)"
        );
    }

    #[test]
    fn plural_agrees_with_the_count() {
        assert_eq!(plural(1), "1 stage");
        assert_eq!(plural(3), "3 stages");
    }

    #[test]
    fn header_must_be_the_first_line() {
        assert!(has_header(
            "// SPDX-License-Identifier: Apache-2.0\n\nfn main() {}\n"
        ));
        assert!(has_header("// SPDX-License-Identifier: Apache-2.0  \n"));
        assert!(!has_header("\n// SPDX-License-Identifier: Apache-2.0\n"));
        assert!(!has_header("// SPDX-License-Identifier: MIT\n"));
        assert!(!has_header(""));
    }

    #[test]
    fn missing_list_is_capped() {
        let missing: Vec<String> = (1..=25).map(|n| format!("crates/c{n}.rs")).collect();
        let report = render_missing(&missing);
        assert!(report.contains("crates/c20.rs"), "{report}");
        assert!(!report.contains("crates/c21.rs"), "{report}");
        assert!(report.contains("... 5 more\n"), "{report}");
    }

    #[test]
    fn stage_names_round_trip() {
        for stage in Stage::ALL {
            assert_eq!(Stage::parse(stage.name()), Some(stage));
        }
        assert_eq!(Stage::parse("nope"), None);
    }

    fn disables_snapshot_update(command: &Command) -> bool {
        command
            .get_envs()
            .any(|(key, value)| key == "INSTA_UPDATE" && value == Some(std::ffi::OsStr::new("no")))
    }

    #[test]
    fn test_stage_disables_automatic_snapshot_updates() {
        assert!(
            disables_snapshot_update(&Stage::Test.command()),
            "the test stage must set INSTA_UPDATE=no (pipeline §18, D-030)"
        );
        for stage in [
            Stage::Fmt,
            Stage::Clippy,
            Stage::Spdx,
            Stage::Deny,
            Stage::Doc,
        ] {
            assert!(
                !disables_snapshot_update(&stage.command()),
                "only the test stage should set INSTA_UPDATE={}",
                stage.name()
            );
        }
    }

    #[test]
    fn modes_parse_and_reject_unknown_flags() {
        assert_eq!(parse_mode(&[]), Ok(Mode::Check));
        assert_eq!(parse_mode(&[String::from("--quick")]), Ok(Mode::Quick));
        assert_eq!(parse_mode(&[String::from("--full")]), Ok(Mode::Full));
        assert!(parse_mode(&[String::from("--wat")]).is_err());
    }

    #[test]
    fn manifest_version_reads_package_version_only() {
        let manifest = "[package]\nname = \"tpms-app\"\nversion = \"1.2.3\"\n\n[dependencies]\nserde = \"1\"\n";
        assert_eq!(
            parse_manifest_version(manifest),
            Some(String::from("1.2.3"))
        );
        assert_eq!(
            parse_manifest_version("[dependencies]\nversion = \"9\"\n"),
            None
        );
        assert_eq!(parse_manifest_version("[package]\nname = \"x\"\n"), None);
    }

    #[test]
    fn msi_version_accepts_installer_versions_within_limits() {
        for ok in ["0.0.0", "1", "1.2", "1.2.3", "255.255.65535"] {
            assert!(validate_msi_version(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "1.2.3.4",
            "1.x",
            "256.0.0",
            "1.256.0",
            "1.0.65536",
            "1..2",
            "-1.0.0",
        ] {
            assert!(validate_msi_version(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn html_escape_covers_markup_characters() {
        assert_eq!(
            escape_html("a < b && c > \"d\""),
            "a &lt; b &amp;&amp; c &gt; &quot;d&quot;"
        );
    }

    #[test]
    fn checksum_sidecar_is_sha256sum_compatible() {
        assert_eq!(
            checksum_line("TPMS-Workbench-0.0.0-x64.msi", "0123456789abcdef"),
            "0123456789abcdef  TPMS-Workbench-0.0.0-x64.msi\n"
        );
    }

    #[test]
    fn parse_sha256_accepts_64_hex_digits_and_normalizes_case() {
        let upper = "AB".repeat(32);
        let lower = "ab".repeat(32);
        assert_eq!(parse_sha256(&format!("{upper}\r\n")), Ok(lower));
        for bad in [
            String::new(),
            String::from("abc"),
            "a".repeat(63),
            "g".repeat(64),
            format!("{}{}", "a".repeat(64), "a"),
        ] {
            assert!(parse_sha256(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn render_wsb_fills_xml_escaped_absolute_paths() {
        let template = "<A>{{SCRIPT_DIR}}</A><B>{{DIST_DIR}}</B>";
        let xml = render_wsb(
            template,
            Path::new(r"D:\a&b\installer"),
            Path::new(r"D:\a&b\target\dist"),
        )
        .expect("render");
        assert_eq!(
            xml,
            r"<A>D:\a&amp;b\installer</A><B>D:\a&amp;b\target\dist</B>"
        );
        assert!(render_wsb("<A>{{SCRIPT_DIR}}</A>", Path::new("x"), Path::new("y")).is_err());
        assert!(
            render_wsb(
                "<A>{{SCRIPT_DIR}}</A><B>{{DIST_DIR}}</B>{{EXTRA}}",
                Path::new("x"),
                Path::new("y")
            )
            .is_err()
        );
    }

    #[test]
    fn msi_names_lists_only_release_installers_sorted() {
        let dir = env::temp_dir().join(format!("tpms-xtask-msi-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        for name in [
            "TPMS-Workbench-0.2.0-x64.msi",
            "TPMS-Workbench-0.0.0-x64.msi",
            "TPMS-Workbench-0.0.0-x64.msi.sha256",
            "TPMS-Workbench-0.0.0-x64-portable.zip",
            "other.msi",
        ] {
            fs::write(dir.join(name), b"x").expect("fixture");
        }
        assert_eq!(
            msi_names(&dir),
            Ok(vec![
                String::from("TPMS-Workbench-0.0.0-x64.msi"),
                String::from("TPMS-Workbench-0.2.0-x64.msi"),
            ])
        );
        fs::remove_dir_all(&dir).expect("cleanup");
        assert!(
            msi_names(&dir).is_err(),
            "a missing dist folder is an error"
        );
    }

    #[test]
    fn the_sandbox_template_maps_the_installer_and_dist_folders() {
        let template = include_str!("../../installer/smoke-test.wsb.template");
        let xml = render_wsb(
            template,
            Path::new(r"C:\work\installer"),
            Path::new(r"C:\work\target\dist"),
        )
        .expect("render");
        assert!(xml.contains(r"<HostFolder>C:\work\installer</HostFolder>"));
        assert!(xml.contains(r"<HostFolder>C:\work\target\dist</HostFolder>"));
        assert!(
            xml.contains(r"smoke-test.ps1 -ArtifactsDir C:\TPMS\dist -OutDir C:\TPMS\dist\sandbox")
        );
        assert!(xml.contains("<LogonCommand>"));
        assert!(xml.contains("<vGPU>Disable</vGPU>"));
        assert!(xml.contains("<Networking>Disable</Networking>"));
        assert!(xml.contains("<MemoryInMB>2048</MemoryInMB>"));
        assert!(!xml.contains("{{"));
    }

    #[test]
    fn upgrade_versions_default_and_accept_explicit_pairs() {
        assert_eq!(
            upgrade_versions(&[]),
            Ok((String::from("0.1.0"), String::from("0.2.0")))
        );
        assert_eq!(
            upgrade_versions(&[
                String::from("--from"),
                String::from("1.9.0"),
                String::from("--to"),
                String::from("1.10.0"),
            ]),
            Ok((String::from("1.9.0"), String::from("1.10.0")))
        );
        for bad in [
            vec![String::from("--from"), String::from("0.2.0")],
            vec![String::from("--to"), String::from("0.1.0")],
            vec![
                String::from("--from"),
                String::from("0.2.0"),
                String::from("--to"),
                String::from("0.2.0"),
            ],
            vec![
                String::from("--from"),
                String::from("beta"),
                String::from("--to"),
                String::from("0.2.0"),
            ],
            vec![String::from("--from")],
            vec![String::from("--to")],
            vec![String::from("--bogus")],
        ] {
            assert!(upgrade_versions(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_upgrade_template_maps_paths_and_versions() {
        let template = include_str!("../../installer/upgrade-test.wsb.template");
        let xml = render_upgrade_wsb(
            template,
            Path::new(r"C:\work\installer"),
            Path::new(r"C:\work\target\dist"),
            "0.1.0",
            "0.2.0",
        )
        .expect("render");
        assert!(xml.contains(r"<HostFolder>C:\work\installer</HostFolder>"));
        assert!(xml.contains(r"<HostFolder>C:\work\target\dist</HostFolder>"));
        assert!(xml.contains(
            r"upgrade-test.ps1 -ArtifactsDir C:\TPMS\dist -OutDir C:\TPMS\dist\sandbox\upgrade -FromVersion 0.1.0 -ToVersion 0.2.0"
        ));
        assert!(xml.contains("<vGPU>Disable</vGPU>"));
        assert!(xml.contains("<Networking>Disable</Networking>"));
        assert!(xml.contains("<MemoryInMB>2048</MemoryInMB>"));
        assert!(!xml.contains("{{"));
        assert!(
            render_upgrade_wsb(
                "<Configuration>{{SCRIPT_DIR}}</Configuration>",
                Path::new("x"),
                Path::new("y"),
                "0.1.0",
                "0.2.0"
            )
            .is_err()
        );
    }

    #[test]
    fn the_summary_links_every_decision_record_and_every_target_resolves() {
        let root = workspace_root();
        let docs = root.join("docs");
        let summary = fs::read_to_string(docs.join("SUMMARY.md")).expect("SUMMARY.md");
        let mut linked: Vec<String> = Vec::new();
        for line in summary.lines() {
            let Some(start) = line.find("](") else {
                continue;
            };
            let rest = &line[start + 2..];
            let Some(end) = rest.find(')') else {
                continue;
            };
            let target = &rest[..end];
            if target.starts_with("http") || target.starts_with('#') {
                continue;
            }
            assert!(
                docs.join(target).is_file(),
                "SUMMARY.md link does not resolve under docs/: {target}"
            );
            assert!(
                !linked.iter().any(|seen| seen == target),
                "SUMMARY.md lists {target} twice"
            );
            linked.push(target.to_owned());
        }
        assert!(linked.iter().any(|t| t == "README.md"));
        assert!(linked.iter().any(|t| t == "PROGRESS.md"));
        for entry in fs::read_dir(docs.join("decisions")).expect("docs/decisions") {
            let path = entry.expect("entry").path();
            let Some(file_name) = path.file_name() else {
                continue;
            };
            let name = file_name.to_string_lossy();
            let is_markdown = path.extension().is_some_and(|ext| ext == "md");
            if name.starts_with("D-") && is_markdown {
                let expected = format!("decisions/{name}");
                assert!(
                    linked.contains(&expected),
                    "decision record {name} is not linked from docs/SUMMARY.md"
                );
            }
        }
        assert!(
            docs.join("book.toml").is_file(),
            "docs/book.toml must configure the mdBook build"
        );
    }
}
