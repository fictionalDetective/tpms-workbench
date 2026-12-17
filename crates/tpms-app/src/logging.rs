// SPDX-License-Identifier: Apache-2.0

//! File logging (P0-18): a `tracing` subscriber writing rolling daily log files to
//! `%LOCALAPPDATA%\TPMSWorkbench\logs`.
//!
//! The writer is the synchronous [`RollingFileAppender`], not the non-blocking wrapper:
//! every event reaches the file before the call that emitted it returns, so the panic hook
//! can log and then request a minidump without racing a background writer. Debug builds
//! also copy the same events to stderr; release builds write only the file.
//!
//! A missing or unwritable `%LOCALAPPDATA%` never stops the application: logging falls
//! back to stderr in debug builds and to nothing in release builds, and Diagnostics reports
//! file logging as disabled.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

/// Directory name under `%LOCALAPPDATA%` that holds all mutable app data.
pub const DATA_DIR_NAME: &str = "TPMSWorkbench";
/// Subdirectory for rolling log files.
pub const LOG_DIR_NAME: &str = "logs";
/// Subdirectory for crash minidumps.
pub const CRASH_DIR_NAME: &str = "crashes";
/// Subdirectory for per-session IPC endpoints (the crash monitor's socket).
pub const RUN_DIR_NAME: &str = "run";
/// Prefix of daily log files: `tpms-workbench.YYYY-MM-DD.log` (UTC date).
pub const LOG_FILE_PREFIX: &str = "tpms-workbench";
/// Suffix of daily log files.
pub const LOG_FILE_SUFFIX: &str = "log";
/// Daily log files kept on disk, the current one included.
pub const LOG_FILES_KEPT: usize = 7;
/// Filter used when [`FILTER_ENV`] is unset or empty.
pub const DEFAULT_FILTER: &str = "info";
/// Environment variable holding `tracing` filter directives (e.g. `debug`).
pub const FILTER_ENV: &str = "RUST_LOG";

/// Where logs, dumps and sockets live for one user, plus the tracing filter in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// `%LOCALAPPDATA%\TPMSWorkbench`, or `None` when `LOCALAPPDATA` is not set.
    pub data_dir: Option<PathBuf>,
    /// `...\TPMSWorkbench\logs`.
    pub log_dir: Option<PathBuf>,
    /// `...\TPMSWorkbench\crashes`.
    pub crash_dir: Option<PathBuf>,
    /// `...\TPMSWorkbench\run`.
    pub run_dir: Option<PathBuf>,
    /// Tracing filter directives (`RUST_LOG`, or [`DEFAULT_FILTER`]).
    pub filter: String,
    /// Whether the rolling log file could be opened.
    pub file_logging: bool,
}

impl Info {
    /// Resolve paths and filter from the given environment values without touching disk.
    pub fn resolve(local_app_data: Option<&OsStr>, rust_log: Option<&str>) -> Self {
        let data_dir = data_dir_from(local_app_data);
        Self {
            log_dir: data_dir.as_ref().map(|dir| dir.join(LOG_DIR_NAME)),
            crash_dir: data_dir.as_ref().map(|dir| dir.join(CRASH_DIR_NAME)),
            run_dir: data_dir.as_ref().map(|dir| dir.join(RUN_DIR_NAME)),
            data_dir,
            filter: filter_directives(rust_log),
            file_logging: false,
        }
    }

    /// The process environment's view.
    pub fn from_env() -> Self {
        let local_app_data = std::env::var_os("LOCALAPPDATA");
        let rust_log = std::env::var(FILTER_ENV).ok();
        Self::resolve(local_app_data.as_deref(), rust_log.as_deref())
    }

    /// The log directory as a placeholder path for the public diagnostics report, so the
    /// user's name never appears: `%LOCALAPPDATA%\TPMSWorkbench\logs`, or `-`.
    pub fn log_dir_placeholder(&self) -> String {
        if self.data_dir.is_some() {
            placeholder(LOG_DIR_NAME)
        } else {
            "-".to_owned()
        }
    }

    /// The crash dump directory as a placeholder path for the diagnostics report.
    pub fn crash_dir_placeholder(&self) -> String {
        if self.data_dir.is_some() {
            placeholder(CRASH_DIR_NAME)
        } else {
            "-".to_owned()
        }
    }
}

/// `%LOCALAPPDATA%\TPMSWorkbench\<sub>` - the env-var form, free of user names.
fn placeholder(sub: &str) -> String {
    format!("%LOCALAPPDATA%\\{DATA_DIR_NAME}\\{sub}")
}

/// `%LOCALAPPDATA%\TPMSWorkbench` from a `LOCALAPPDATA` value; an unset or empty value
/// means the platform gave us nowhere to write.
fn data_dir_from(local_app_data: Option<&OsStr>) -> Option<PathBuf> {
    let base = local_app_data?;
    if base.is_empty() {
        return None;
    }
    Some(Path::new(base).join(DATA_DIR_NAME))
}

/// Filter directives for the subscriber: trimmed `RUST_LOG`, or [`DEFAULT_FILTER`].
fn filter_directives(rust_log: Option<&str>) -> String {
    match rust_log.map(str::trim) {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => DEFAULT_FILTER.to_owned(),
    }
}

/// Daily rolling appender for the log directory. The builder creates the directory and
/// prunes files beyond [`LOG_FILES_KEPT`]; errors are returned rather than panicking so
/// the caller can fall back to stderr.
fn file_appender(dir: &Path) -> Result<RollingFileAppender, InitError> {
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(LOG_FILES_KEPT)
        .build(dir)
}

/// Install the global subscriber and open the rolling log file. Call once, first thing in
/// `main` after the hidden crash-monitor branch.
pub fn init() -> Info {
    let mut info = Info::from_env();
    let env_filter = if let Ok(parsed) = EnvFilter::try_new(&info.filter) {
        parsed
    } else {
        DEFAULT_FILTER.clone_into(&mut info.filter);
        EnvFilter::new(DEFAULT_FILTER)
    };
    let appender = info
        .log_dir
        .as_deref()
        .and_then(|dir| file_appender(dir).ok());
    if let Some(appender) = appender {
        info.file_logging = true;
        install_file(appender, env_filter);
    } else {
        #[cfg(debug_assertions)]
        eprintln!(
            "[logging] file logging unavailable (log dir {:?}); writing to stderr only",
            info.log_dir
        );
        install_fallback(env_filter);
    }
    info
}

#[cfg(debug_assertions)]
fn install_file(appender: RollingFileAppender, filter: EnvFilter) {
    use tracing_subscriber::fmt::writer::MakeWriterExt as _;

    let _ = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(appender.and(std::io::stderr))
                .with_ansi(false),
        )
        .with(filter)
        .try_init();
}

#[cfg(not(debug_assertions))]
fn install_file(appender: RollingFileAppender, filter: EnvFilter) {
    let _ = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(appender)
                .with_ansi(false),
        )
        .with(filter)
        .try_init();
}

#[cfg(debug_assertions)]
fn install_fallback(filter: EnvFilter) {
    let _ = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false),
        )
        .with(filter)
        .try_init();
}

#[cfg(not(debug_assertions))]
fn install_fallback(filter: EnvFilter) {
    let _ = tracing_subscriber::registry().with(filter).try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write as _;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tpms-workbench-logging-{name}-{}",
            std::process::id()
        ))
    }

    #[test]
    fn the_data_directory_sits_under_local_app_data() {
        let info = Info::resolve(Some(OsStr::new("C:\\Users\\someone\\AppData\\Local")), None);
        let base = PathBuf::from("C:\\Users\\someone\\AppData\\Local\\TPMSWorkbench");
        assert_eq!(info.data_dir.as_deref(), Some(base.as_path()));
        assert_eq!(info.log_dir, Some(base.join("logs")));
        assert_eq!(info.crash_dir, Some(base.join("crashes")));
        assert_eq!(info.run_dir, Some(base.join("run")));
        assert!(!info.file_logging);
    }

    #[test]
    fn a_missing_or_empty_local_app_data_disables_the_paths() {
        for value in [None, Some(OsStr::new(""))] {
            let info = Info::resolve(value, None);
            assert_eq!(info.data_dir, None);
            assert_eq!(info.log_dir, None);
            assert_eq!(info.crash_dir, None);
            assert_eq!(info.run_dir, None);
            assert_eq!(info.log_dir_placeholder(), "-");
            assert_eq!(info.crash_dir_placeholder(), "-");
        }
    }

    #[test]
    fn the_placeholders_name_the_env_var_not_the_users_path() {
        let info = Info::resolve(Some(OsStr::new("C:\\Users\\someone\\AppData\\Local")), None);
        assert_eq!(
            info.log_dir_placeholder(),
            "%LOCALAPPDATA%\\TPMSWorkbench\\logs"
        );
        assert_eq!(
            info.crash_dir_placeholder(),
            "%LOCALAPPDATA%\\TPMSWorkbench\\crashes"
        );
        let placeholders = format!(
            "{}{}",
            info.log_dir_placeholder(),
            info.crash_dir_placeholder()
        );
        assert!(!placeholders.contains("someone"), "{placeholders}");
        assert!(!placeholders.contains("C:\\"), "{placeholders}");
    }

    #[test]
    fn the_filter_falls_back_to_info_when_rust_log_is_unset_or_blank() {
        assert_eq!(filter_directives(None), "info");
        assert_eq!(filter_directives(Some("")), "info");
        assert_eq!(filter_directives(Some("   ")), "info");
        assert_eq!(filter_directives(Some("debug")), "debug");
        assert_eq!(
            filter_directives(Some(" tpms_app=trace ")),
            "tpms_app=trace"
        );
    }

    #[test]
    fn the_appender_creates_a_daily_file_and_writes_to_it() {
        let dir = temp_dir("daily");
        let _ = fs::remove_dir_all(&dir);
        let mut appender = file_appender(&dir).expect("appender");
        appender.write_all(b"first line\n").expect("write");
        drop(appender);

        let names: Vec<String> = fs::read_dir(&dir)
            .expect("log dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        let name = &names[0];
        let parts: Vec<&str> = name.split('.').collect();
        assert_eq!(parts.len(), 3, "{name}");
        assert_eq!(parts[0], "tpms-workbench", "{name}");
        assert_eq!(parts[2], "log", "{name}");
        let date = parts[1];
        assert_eq!(date.len(), 10, "{name}");
        assert!(
            date.chars().all(|c| c.is_ascii_digit() || c == '-'),
            "{name}"
        );
        let content = fs::read_to_string(dir.join(name)).expect("read log");
        assert!(content.contains("first line"), "{content}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_log_files_beyond_the_keep_limit_are_pruned() {
        let dir = temp_dir("prune");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("log dir");
        for day in 1..=10 {
            let old = dir.join(format!("tpms-workbench.2020-01-{day:02}.log"));
            fs::write(&old, "old\n").expect("old log");
        }
        let appender = file_appender(&dir).expect("appender");
        drop(appender);
        let count = fs::read_dir(&dir).expect("log dir").count();
        assert_eq!(count, LOG_FILES_KEPT, "kept {count} files");
        let remaining: Vec<String> = fs::read_dir(&dir)
            .expect("log dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        // The newest of the old files survive; the earliest ones are gone.
        assert!(remaining.iter().any(|name| name.contains("2020-01-10")));
        assert!(!remaining.iter().any(|name| name.contains("2020-01-01")));
        let _ = fs::remove_dir_all(&dir);
    }
}
