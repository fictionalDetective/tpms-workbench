// SPDX-License-Identifier: Apache-2.0

//! Embeds the Windows resources for `tpms-app` (P0-14): the icon, the application
//! manifest (`PerMonitorV2` DPI awareness, long paths, UTF-8 code page) and the version
//! resource.
//!
//! The resource script is generated into `OUT_DIR` so that the version fields come from
//! `CARGO_PKG_VERSION` and cannot drift from the crate. On non-Windows targets
//! `embed-resource` does nothing.
//!
//! It also emits the build identity (`TPMS_BUILD_*`, `TPMS_RUSTC`) that the diagnostics
//! panel (P0-17) shows, so a report pasted into an issue names the exact executable.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Human-readable product name, shared with the manifest and the About dialog.
const PRODUCT_NAME: &str = "TPMS Workbench";
/// Matches `NOTICE`.
const COPYRIGHT: &str = "Copyright 2026 the TPMS Workbench authors. Licensed under Apache-2.0.";

fn main() {
    for file in ["build.rs", "app.manifest", "assets/icon.ico"] {
        println!("cargo:rerun-if-changed={file}");
    }
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let manifest_dir = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    emit_build_identity(&manifest_dir);
    let out_dir = PathBuf::from(env("OUT_DIR"));
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| String::from("0.0.0"));

    let rc_path = out_dir.join("tpms-app.rc");
    let script = resource_script(&manifest_dir, &version);
    fs::write(&rc_path, script).expect("write the generated resource script");

    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("compile the Windows resource script (the Windows SDK's rc.exe is required)");
}

fn env(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is set by Cargo during the build"))
}

/// Emit the build identity the diagnostics panel reports. A missing `git`, a detached or
/// shallow checkout, and an unset `SOURCE_DATE_EPOCH` all degrade to an honest
/// `unknown`/empty value rather than failing the build.
fn emit_build_identity(manifest_dir: &Path) {
    println!("cargo:rustc-env=TPMS_BUILD_PROFILE={}", env("PROFILE"));
    println!("cargo:rustc-env=TPMS_BUILD_TARGET={}", env("TARGET"));

    let commit = git(manifest_dir, &["rev-parse", "--short=9", "HEAD"])
        .filter(|hash| !hash.is_empty())
        .unwrap_or_else(|| String::from("unknown"));
    let dirty = git(manifest_dir, &["status", "--porcelain"]).is_some_and(|out| !out.is_empty());
    let commit = if dirty && commit != "unknown" {
        format!("{commit}-dirty")
    } else {
        commit
    };
    println!("cargo:rustc-env=TPMS_BUILD_COMMIT={commit}");

    // `SOURCE_DATE_EPOCH` makes the embedded time reproducible; otherwise it is "now".
    let epoch = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|since| since.as_secs())
        });
    println!(
        "cargo:rustc-env=TPMS_BUILD_EPOCH={}",
        epoch.map_or_else(String::new, |secs| secs.to_string())
    );

    let rustc = env::var("RUSTC")
        .ok()
        .and_then(|rustc| Command::new(rustc).arg("--version").output().ok())
        .filter(|output| output.status.success())
        .map_or_else(
            || String::from("unknown"),
            |output| String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        );
    println!("cargo:rustc-env=TPMS_RUSTC={rustc}");

    // Re-run when the checkout changes, so the embedded commit is never stale.
    for name in ["HEAD", "index"] {
        if let Some(path) = git(manifest_dir, &["rev-parse", "--git-path", name]) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    if let Some(branch) = git(manifest_dir, &["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(manifest_dir, &["rev-parse", "--git-path", &branch])
    {
        println!("cargo:rerun-if-changed={path}");
    }
}

/// Run `git` in `dir` and return trimmed stdout, or `None` when git is absent or fails.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Resource paths in a `.rc` file use forward slashes in quoted strings.
fn rc_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `1.2.3-rc.1` -> `[1, 2, 3, 0]`; anything non-numeric counts as zero.
fn version_quad(version: &str) -> [u64; 4] {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let mut quad = [0_u64; 4];
    for (slot, part) in quad.iter_mut().zip(core.split('.')) {
        *slot = part.parse().unwrap_or(0);
    }
    quad
}

/// The complete `.rc` text: icon, manifest, and the `VERSIONINFO` block.
fn resource_script(manifest_dir: &Path, version: &str) -> String {
    let icon = rc_path(&manifest_dir.join("assets").join("icon.ico"));
    let manifest = rc_path(&manifest_dir.join("app.manifest"));
    let [major, minor, patch, build] = version_quad(version);
    format!(
        r#"// Generated by crates/tpms-app/build.rs - do not edit.
1 ICON "{icon}"
1 24 "{manifest}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},{build}
PRODUCTVERSION {major},{minor},{patch},{build}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "TPMS Workbench authors"
      VALUE "FileDescription", "{PRODUCT_NAME}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "tpms-app"
      VALUE "LegalCopyright", "{COPYRIGHT}"
      VALUE "OriginalFilename", "tpms-app.exe"
      VALUE "ProductName", "{PRODUCT_NAME}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    )
}
