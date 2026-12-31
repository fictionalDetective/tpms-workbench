// SPDX-License-Identifier: Apache-2.0

//! The versioned settings file (P0-19): theme, renderer preference and dock layout in one
//! JSON document under `%APPDATA%\TPMSWorkbench\config\settings.json`.
//!
//! `directories` resolves the roaming profile directory and `serde` reads and writes the
//! document. Every field has a default, so an older or partial file never stops the app,
//! and the document carries a `version`: a file written by a newer version is left
//! untouched and the defaults are used, so running an older build never destroys settings
//! it does not understand.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// Name of the settings file inside the project's config directory.
pub const FILE_NAME: &str = "settings.json";
/// Format version written to every file and the newest version this build understands.
pub const SETTINGS_VERSION: u32 = 1;

/// One entry of the recent-projects list (guide section 29.8).
///
/// Additive and defaulted so settings files written before P2-03 still load.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentEntry {
    /// Path of the `.tpms` project.
    pub path: String,
    /// Modelling mode label at the time it was saved.
    pub mode: String,
    /// Short specimen summary at the time it was saved.
    pub specimen: String,
    /// File modification time in seconds since the Unix epoch.
    pub saved_unix: u64,
}

/// The persisted preferences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Format version; always [`SETTINGS_VERSION`] when written.
    pub version: u32,
    /// Theme token: `system`, `light` or `dark`.
    pub theme: String,
    /// Renderer preference token: `auto`, `low-power` or `software`.
    pub renderer: String,
    /// Dock layout JSON from `dock::save`, if one has been saved.
    pub dock: Option<String>,
    /// Recently saved or opened project files, newest first (P2-03).
    pub recent_projects: Vec<RecentEntry>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            theme: "system".to_owned(),
            renderer: "auto".to_owned(),
            dock: None,
            recent_projects: Vec::new(),
        }
    }
}

/// What was found at the settings path at startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// A supported file was read.
    Loaded,
    /// No file yet: defaults apply and the first save creates it.
    Missing,
    /// The file was written by a newer version; it is left untouched.
    Newer(u64),
    /// The file could not be read or parsed; defaults apply and the next save replaces it.
    Corrupt,
    /// The platform gave us no config directory; nothing is read or saved.
    Unavailable,
}

impl State {
    /// One line for the log and the diagnostics report.
    pub fn description(&self) -> String {
        match self {
            Self::Loaded => format!("loaded (version {SETTINGS_VERSION})"),
            Self::Missing => "not created yet; defaults in use".to_owned(),
            Self::Newer(version) => format!(
                "version {version} is newer than {SETTINGS_VERSION}; defaults in use, file left untouched"
            ),
            Self::Corrupt => "unreadable; defaults in use, replaced on the next save".to_owned(),
            Self::Unavailable => "no settings directory; settings are not saved".to_owned(),
        }
    }
}

/// The settings in force at startup and where they came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// Path of the settings file, or `None` without a config directory.
    pub path: Option<PathBuf>,
    /// The values to start with: the file's, or the defaults.
    pub settings: Settings,
    /// What was found at `path`.
    pub state: State,
}

impl Loaded {
    /// Read the settings file for this user.
    pub fn open() -> Self {
        Self::from_path(path())
    }

    /// [`Loaded::open`] for an explicit path (`None` means no config directory).
    pub fn from_path(path: Option<PathBuf>) -> Self {
        let Some(path) = path else {
            return Self {
                path: None,
                settings: Settings::default(),
                state: State::Unavailable,
            };
        };
        match fs::read_to_string(&path) {
            Ok(text) => Self::from_text(Some(path), &text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Self {
                path: Some(path),
                settings: Settings::default(),
                state: State::Missing,
            },
            Err(_) => Self {
                path: Some(path),
                settings: Settings::default(),
                state: State::Corrupt,
            },
        }
    }

    /// Parse settings text as if it were the file at `path`.
    pub fn from_text(path: Option<PathBuf>, text: &str) -> Self {
        let (settings, state) = parse(text);
        Self {
            path,
            settings,
            state,
        }
    }

    /// Whether saving will write the file: false when there is nowhere to write or when a
    /// newer version owns the file.
    pub fn writable(&self) -> bool {
        self.path.is_some() && !matches!(self.state, State::Newer(_))
    }

    /// The file path as a placeholder for the public diagnostics report.
    pub fn report_path(&self) -> String {
        if self.path.is_some() {
            report_path()
        } else {
            "-".to_owned()
        }
    }
}

/// The settings file for this user: `%APPDATA%\TPMSWorkbench\config\settings.json` on
/// Windows, the platform's equivalent elsewhere.
pub fn path() -> Option<PathBuf> {
    ProjectDirs::from("", "", crate::logging::DATA_DIR_NAME)
        .map(|dirs| dirs.config_dir().join(FILE_NAME))
}

/// The settings file location without the user's name, for the public diagnostics report:
/// `%APPDATA%\TPMSWorkbench\config\settings.json`.
pub fn report_path() -> String {
    format!(
        "%APPDATA%\\{}\\config\\{FILE_NAME}",
        crate::logging::DATA_DIR_NAME
    )
}

/// Parse the document. Returns the settings in force and what was found.
fn parse(text: &str) -> (Settings, State) {
    let Ok(serde_json::Value::Object(object)) = serde_json::from_str(text) else {
        return (Settings::default(), State::Corrupt);
    };
    let version = match object.get("version") {
        None => 1,
        Some(raw) => match raw.as_u64() {
            Some(version) => version,
            None => return (Settings::default(), State::Corrupt),
        },
    };
    if version > u64::from(SETTINGS_VERSION) {
        return (Settings::default(), State::Newer(version));
    }
    match serde_json::from_value::<Settings>(serde_json::Value::Object(object)) {
        Ok(mut settings) => {
            settings.version = SETTINGS_VERSION;
            (settings, State::Loaded)
        }
        Err(_) => (Settings::default(), State::Corrupt),
    }
}

/// Write `settings` to `path`, creating the directory if needed. The document is written
/// beside the target and renamed over it, so a crash mid-write leaves the previous file
/// intact and at worst a stale temporary file behind.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text)?;
    if let Err(err) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "tpms-workbench-settings-{name}-{}",
                std::process::id()
            ))
            .join(FILE_NAME)
    }

    #[test]
    fn defaults_use_the_supported_version_and_plain_tokens() {
        let defaults = Settings::default();
        assert_eq!(defaults.version, SETTINGS_VERSION);
        assert_eq!(defaults.theme, "system");
        assert_eq!(defaults.renderer, "auto");
        assert_eq!(defaults.dock, None);
        assert_eq!(defaults.recent_projects, Vec::new());
    }

    #[test]
    fn older_files_without_recent_projects_gain_an_empty_list() {
        let loaded = Loaded::from_text(
            Some(temp_path("older")),
            "{\"version\":1,\"theme\":\"dark\",\"renderer\":\"auto\",\"dock\":null}",
        );
        assert_eq!(loaded.state, State::Loaded);
        assert_eq!(loaded.settings.recent_projects, Vec::new());
        let text = "{\"version\":1,\"recent_projects\":[{\"path\":\"C:\\\\a.tpms\"}]}";
        let partial = Loaded::from_text(Some(temp_path("partial-recent")), text);
        assert_eq!(partial.state, State::Loaded);
        assert_eq!(partial.settings.recent_projects.len(), 1);
        assert_eq!(partial.settings.recent_projects[0].path, "C:\\a.tpms");
        assert_eq!(partial.settings.recent_projects[0].mode, "");
    }

    #[test]
    fn settings_survive_a_round_trip_through_the_file() {
        let path = temp_path("roundtrip");
        let _ = fs::remove_dir_all(path.parent().unwrap());
        let saved = Settings {
            version: SETTINGS_VERSION,
            theme: "dark".to_owned(),
            renderer: "software".to_owned(),
            dock: Some("{\"main_surface\":{}}".to_owned()),
            recent_projects: vec![RecentEntry {
                path: "C:\\Projects\\lattice.tpms".to_owned(),
                mode: "Uniform".to_owned(),
                specimen: "Gyroid".to_owned(),
                saved_unix: 1_767_225_600,
            }],
        };
        save(&path, &saved).expect("save");
        let loaded = Loaded::from_path(Some(path.clone()));
        assert_eq!(loaded.state, State::Loaded);
        assert_eq!(loaded.settings, saved);
        assert!(loaded.writable());
        // The file really is JSON with a top-level version field.
        let text = fs::read_to_string(&path).expect("read");
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert_eq!(value["version"], 1);
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["renderer"], "software");
        // No temporary file is left behind.
        assert!(!path.with_extension("json.tmp").exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_second_save_replaces_the_file_and_creates_missing_directories() {
        let path = temp_path("replace").join("nested").join(FILE_NAME);
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
        let first = Settings::default();
        save(&path, &first).expect("first save");
        let second = Settings {
            theme: "light".to_owned(),
            ..Settings::default()
        };
        save(&path, &second).expect("second save");
        let loaded = Loaded::from_path(Some(path.clone()));
        assert_eq!(loaded.state, State::Loaded);
        assert_eq!(loaded.settings.theme, "light");
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn a_missing_file_means_defaults_and_is_writable() {
        let path = temp_path("missing");
        let _ = fs::remove_dir_all(path.parent().unwrap());
        let loaded = Loaded::from_path(Some(path.clone()));
        assert_eq!(loaded.state, State::Missing);
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.writable());
        assert!(loaded.report_path().contains("settings.json"));
    }

    #[test]
    fn a_newer_version_fails_gracefully_and_is_never_overwritten() {
        for version in [2_u64, 99, u64::from(u32::MAX) + 7] {
            let text = format!(
                "{{\"version\":{version},\"theme\":\"dark\",\"renderer\":\"software\",\"dock\":null}}"
            );
            let loaded = Loaded::from_text(Some(temp_path("future")), &text);
            assert_eq!(loaded.state, State::Newer(version), "version {version}");
            assert_eq!(loaded.settings, Settings::default(), "version {version}");
            assert!(!loaded.writable(), "version {version} must stay untouched");
            let description = loaded.state.description();
            assert!(description.contains(&version.to_string()), "{description}");
            assert!(description.contains("left untouched"), "{description}");
        }
    }

    #[test]
    fn a_corrupt_file_means_defaults_and_may_be_replaced() {
        let inputs = [
            "",
            "{",
            "[]",
            "null",
            "{\"theme\": 5}",
            "{\"version\": \"one\"}",
            "{\"version\": -1}",
        ];
        for text in inputs {
            let loaded = Loaded::from_text(Some(temp_path("corrupt")), text);
            assert_eq!(loaded.state, State::Corrupt, "input {text:?}");
            assert_eq!(loaded.settings, Settings::default(), "input {text:?}");
            assert!(loaded.writable(), "input {text:?}");
        }
    }

    #[test]
    fn a_partial_or_older_file_keeps_what_it_has_and_defaults_the_rest() {
        let loaded = Loaded::from_text(Some(temp_path("partial")), "{\"theme\":\"light\"}");
        assert_eq!(loaded.state, State::Loaded);
        assert_eq!(loaded.settings.version, SETTINGS_VERSION);
        assert_eq!(loaded.settings.theme, "light");
        assert_eq!(loaded.settings.renderer, "auto");
        assert_eq!(loaded.settings.dock, None);
    }

    #[test]
    fn unknown_tokens_and_future_fields_do_not_break_loading() {
        let text = "{\"version\":1,\"theme\":\"neon\",\"renderer\":\"quantum\",\
                    \"dock\":\"{}\\u0000\",\"workspaces\":[1,2,3]}";
        let loaded = Loaded::from_text(Some(temp_path("unknown")), text);
        assert_eq!(loaded.state, State::Loaded);
        assert_eq!(loaded.settings.theme, "neon");
        assert_eq!(loaded.settings.renderer, "quantum");
        assert!(loaded.writable());
    }

    #[test]
    fn no_config_directory_means_nothing_is_read_or_saved() {
        let loaded = Loaded::from_path(None);
        assert_eq!(loaded.state, State::Unavailable);
        assert_eq!(loaded.settings, Settings::default());
        assert!(!loaded.writable());
        assert_eq!(loaded.report_path(), "-");
        assert!(loaded.state.description().contains("not saved"));
    }

    #[test]
    fn the_report_path_names_the_env_var_not_the_user() {
        let shown = report_path();
        assert_eq!(shown, "%APPDATA%\\TPMSWorkbench\\config\\settings.json");
        assert!(!shown.contains("Users"), "{shown}");
        assert!(!shown.contains("Roaming"), "{shown}");
    }

    #[test]
    fn every_state_has_a_plain_description() {
        let states = [
            State::Loaded,
            State::Missing,
            State::Newer(7),
            State::Corrupt,
            State::Unavailable,
        ];
        for state in states {
            let description = state.description();
            assert_ne!(description, "", "{state:?}");
            assert!(description.len() < 80, "{state:?}: {description}");
        }
        assert!(State::Loaded.description().contains("version 1"));
        assert!(State::Newer(7).description().contains("newer than 1"));
    }
}
