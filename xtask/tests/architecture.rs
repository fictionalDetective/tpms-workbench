// SPDX-License-Identifier: Apache-2.0

//! P0-10: the one-way dependency rule, expressed as a test instead of a diagram.
//!
//! Allowed local edges (guide §10): field depends on nothing local, trace on field,
//! fit on trace, brep on fit and trace, step on brep, engine on everything beneath it, app on
//! engine and render. Crates not listed as keys (proto, backend, render, worker) may
//! depend on anything except the binaries.

use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[(&str, &[&str])] = &[
    ("tpms-field", &[]),
    ("tpms-trace", &["tpms-field"]),
    ("tpms-fit", &["tpms-trace"]),
    ("tpms-brep", &["tpms-fit", "tpms-trace"]),
    ("tpms-step", &["tpms-brep"]),
    (
        "tpms-cli",
        &[
            "tpms-brep",
            "tpms-field",
            "tpms-fit",
            "tpms-step",
            "tpms-trace",
        ],
    ),
    (
        "tpms-engine",
        &[
            "tpms-backend",
            "tpms-brep",
            "tpms-field",
            "tpms-fit",
            "tpms-proto",
            "tpms-step",
            "tpms-trace",
        ],
    ),
    ("tpms-app", &["tpms-engine", "tpms-render"]),
    ("xtask", &[]),
];

const NONE_MAY_DEPEND_ON: &[&str] = &["tpms-app", "tpms-cli", "tpms-worker", "xtask"];

const EXPECTED_CRATES: usize = 13;

fn unquote(text: &str) -> &str {
    text.trim().trim_matches(|c| c == '"' || c == '\'')
}

fn package_name(manifest: &str) -> Option<String> {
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
            && key.trim() == "name"
        {
            return Some(String::from(unquote(value)));
        }
    }
    None
}

/// Production local (workspace) dependencies of one manifest, in either
/// spelling: `tpms-field = { path = ".." }` or `[dependencies.tpms-field]`.
/// Dev-dependencies are excluded: tests may use internal fixture crates
/// without making them architecture dependencies of the production crate.
fn local_deps(manifest: &str) -> Vec<String> {
    let mut deps: Vec<String> = Vec::new();
    let mut in_dependencies = false;

    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            in_dependencies =
                header.contains("dependencies") && !header.starts_with("dev-dependencies");
            if in_dependencies && let Some(name) = header.strip_prefix("dependencies.") {
                extend_unique(&mut deps, name);
            }
            continue;
        }
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            let name = unquote(key);
            if name.starts_with("tpms-") {
                extend_unique(&mut deps, name);
            }
        }
    }
    deps
}

fn extend_unique(deps: &mut Vec<String>, name: &str) {
    if !deps.iter().any(|existing| existing == name) {
        deps.push(String::from(name));
    }
}

fn allowed(name: &str) -> Option<&'static [&'static str]> {
    ALLOWED
        .iter()
        .find(|(crate_name, _)| *crate_name == name)
        .map(|(_, list)| *list)
}

/// Every rule violation, each naming both sides. A bare assertion is useless here:
/// the message is the whole value of the test.
fn violations(edges: &[(String, Vec<String>)]) -> Vec<String> {
    let mut found = Vec::new();
    for (name, deps) in edges {
        if let Some(list) = allowed(name) {
            for dep in deps {
                if !list.contains(&dep.as_str()) {
                    let allowed_text = if list.is_empty() {
                        String::from("none")
                    } else {
                        list.join(", ")
                    };
                    found.push(format!(
                        "{name} must not depend on {dep} (allowed: {allowed_text})"
                    ));
                }
            }
        }
        for dep in deps {
            if NONE_MAY_DEPEND_ON.contains(&dep.as_str()) {
                found.push(format!("{name} must not depend on {dep}: it is a binary"));
            }
        }
    }
    found
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the workspace root")
        .to_path_buf()
}

fn manifests(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if manifest.is_file() {
                found.push(manifest);
            }
        }
    }
    let xtask = root.join("xtask").join("Cargo.toml");
    if xtask.is_file() {
        found.push(xtask);
    }
    found.sort();
    found
}

fn workspace_edges() -> Vec<(String, Vec<String>)> {
    let root = workspace_root();
    let mut edges = Vec::new();
    for manifest in manifests(&root) {
        let text = fs::read_to_string(&manifest)
            .unwrap_or_else(|err| panic!("cannot read {}: {err}", manifest.display()));
        let name = package_name(&text)
            .unwrap_or_else(|| panic!("no [package] name in {}", manifest.display()));
        edges.push((name, local_deps(&text)));
    }
    edges
}

#[test]
fn every_workspace_crate_is_checked() {
    let edges = workspace_edges();
    assert_eq!(
        edges.len(),
        EXPECTED_CRATES,
        "expected {EXPECTED_CRATES} manifests, found {:?}",
        edges
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn crates_only_depend_on_allowed_local_crates() {
    let found = violations(&workspace_edges());
    assert!(
        found.is_empty(),
        "dependency direction violated:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_cycle_is_reported_with_both_crate_names() {
    let edges = vec![(
        String::from("tpms-field"),
        vec![String::from("tpms-engine")],
    )];
    let found = violations(&edges);
    assert_eq!(
        found,
        vec![String::from(
            "tpms-field must not depend on tpms-engine (allowed: none)"
        )]
    );
}

#[test]
fn depending_on_a_binary_is_reported() {
    let edges = vec![(String::from("tpms-engine"), vec![String::from("tpms-app")])];
    let found = violations(&edges);
    assert!(
        found
            .iter()
            .any(|message| message.contains("tpms-engine must not depend on tpms-app")),
        "{found:?}"
    );
}

#[test]
fn manifest_parsing_handles_both_dependency_spellings() {
    let inline = "[package]\nname = \"tpms-trace\"\n\n[dependencies]\ntpms-field = { path = \"../tpms-field\" }\nserde = \"1\"\n";
    assert_eq!(local_deps(inline), vec![String::from("tpms-field")]);

    let table =
        "[package]\nname = \"tpms-fit\"\n\n[dependencies.tpms-trace]\npath = \"../tpms-trace\"\n";
    assert_eq!(local_deps(table), vec![String::from("tpms-trace")]);

    let none = "[package]\nname = \"tpms-field\"\n\n[lints]\nworkspace = true\n";
    assert!(local_deps(none).is_empty(), "{:?}", local_deps(none));

    let dev = "[package]\nname = \"tpms-brep\"\n\n[dependencies]\ntpms-fit = { path = \"../tpms-fit\" }\n\n[dev-dependencies]\ntpms-field = { path = \"../tpms-field\" }\n";
    assert_eq!(local_deps(dev), vec![String::from("tpms-fit")]);

    let dev_table = "[package]\nname = \"tpms-brep\"\n\n[dev-dependencies.tpms-field]\npath = \"../tpms-field\"\n";
    assert_eq!(local_deps(dev_table), Vec::<String>::new());
}

#[test]
fn package_name_ignores_dependency_keys() {
    let text = "[workspace]\nmembers = [\"crates/*\"]\n\n[package]\nname = \"xtask\"\n";
    assert_eq!(package_name(text), Some(String::from("xtask")));
}
