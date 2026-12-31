// SPDX-License-Identifier: Apache-2.0

//! The TPMS Workbench desktop application.
//!
//! Phase 0 shell: one window, a menu bar, a status bar and the 27 dock layout. The
//! geometry itself arrives in Phase 1.

// No console window behind the product. Debug builds keep it: there the log is copied to
// stderr as well as the rolling file, and the previous panic hook still prints there.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adapter;
mod app;
mod crash;
mod diagnostics;
mod dock;
mod export_ui;
mod logging;
mod preview;
mod settings;
mod theme;

use std::process::Command;

use eframe::egui;

/// 64x64 RGBA pixels of the application icon, for the window and taskbar button. The
/// same artwork is embedded as a Windows icon resource by `build.rs` (P0-14).
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon-64.rgba");
/// Width and height of [`ICON_RGBA`].
const ICON_SIZE: u32 = 64;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Hidden monitor mode for the crash reporter (P0-18): a copy of this executable that
    // only listens for a minidump request. It runs before logging so it never opens the
    // app's log file, and it never creates a window.
    if let Some(monitor) = crash::monitor_from_args(&args) {
        std::process::exit(crash::run_monitor(&monitor));
    }

    let log_info = logging::init();
    let reporter =
        crash::Reporter::start(log_info.crash_dir.as_deref(), log_info.run_dir.as_deref());
    log_startup(&log_info, &reporter);

    // Hidden live check for P0-18: a forced panic must leave a log entry and a .dmp.
    if args.iter().any(|arg| arg == crash::PANIC_TEST_FLAG) {
        tracing::warn!(
            target: "app",
            "{} passed: forcing a panic",
            crash::PANIC_TEST_FLAG
        );
        crash::force_panic();
    }

    // The adapter has to be chosen before eframe builds the window, so the renderer
    // preference is resolved here: `--cpu-only` wins, then the saved setting. The settings
    // file (P0-19) is read first: the preference has to be known before the wgpu instance.
    let launch = adapter::parse_args(args.iter().cloned());
    let smoke_test = launch.smoke_test;
    let (settings_file, saved_renderer) = load_renderer_preference();
    let active_renderer = adapter::effective(launch.cpu_only, saved_renderer);
    tracing::info!(
        target: "app",
        "renderer preference: saved {}, active {} (--cpu-only: {})",
        saved_renderer.token(),
        active_renderer.token(),
        if launch.cpu_only { "yes" } else { "no" }
    );
    let logging_info = diagnostics::LoggingInfo {
        log_dir: log_info.log_dir_placeholder(),
        file_logging: log_info.file_logging,
        filter: log_info.filter.clone(),
        crash_dir: log_info.crash_dir_placeholder(),
        crash_monitor: reporter.attached(),
    };
    let startup = app::Startup {
        cpu_only: launch.cpu_only,
        smoke_test,
        saved_renderer,
        active_renderer,
        logging: logging_info,
        settings: settings_file,
    };

    let icon = egui::IconData {
        rgba: ICON_RGBA.to_vec(),
        width: ICON_SIZE,
        height: ICON_SIZE,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1100.0, 700.0])
            .with_icon(icon),
        wgpu_options: adapter::wgpu_configuration(active_renderer),
        ..eframe::NativeOptions::default()
    };
    let result = eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(app::Workbench::new(cc, startup)))),
    );

    // "Restart now" in the Renderer menu closed the window so eframe could save the new
    // preference; relaunch without --cpu-only so that saved preference takes effect.
    if app::take_restart_request() {
        tracing::info!(target: "app", "restarting to apply the renderer preference");
        relaunch();
    }
    match &result {
        Ok(()) => tracing::info!(target: "app", "event loop finished"),
        Err(err) => tracing::error!(target: "app", "event loop failed: {err}"),
    }
    // P0-22: `--smoke-test` exits 0 only if the event loop succeeded and the app painted
    // its frames with a wgpu adapter open; every other outcome is a non-zero exit.
    if smoke_test {
        if result.is_ok() && app::smoke_passed() {
            tracing::info!(
                target: "app",
                "smoke test passed: window opened, frames rendered with a wgpu adapter, closed cleanly"
            );
        } else {
            let reason = match &result {
                Ok(()) => String::from("the window closed without a wgpu adapter"),
                Err(err) => format!("event loop error: {err}"),
            };
            tracing::error!(target: "app", "smoke test failed: {reason}");
            drop(reporter);
            std::process::exit(1);
        }
    }
    result
}

/// Log the facts every session needs for triage: build identity, log sink, crash monitor.
fn log_startup(log_info: &logging::Info, reporter: &crash::Reporter) {
    let build = diagnostics::BuildInfo::current();
    tracing::info!(
        target: "app",
        "TPMS Workbench {} ({}) starting, pid {}",
        build.version,
        build.build_id(),
        std::process::id()
    );
    match &log_info.log_dir {
        Some(dir) if log_info.file_logging => {
            tracing::info!(
                target: "app",
                "logging to {} (filter {})",
                dir.display(),
                log_info.filter
            );
        }
        _ => tracing::warn!(
            target: "app",
            "file logging disabled (filter {})",
            log_info.filter
        ),
    }
    tracing::info!(
        target: "app",
        "crash monitor: {}",
        if reporter.attached() {
            "attached"
        } else {
            "not attached"
        }
    );
}

/// Load the versioned settings file (P0-19) and the renderer preference saved in it. On
/// the first run after P0-19 the preference is carried over from eframe's old key/value
/// store; a file from a newer version or an unreadable one leaves the default in force.
fn load_renderer_preference() -> (settings::Loaded, adapter::Preference) {
    let settings_file = settings::Loaded::open();
    tracing::info!(
        target: "app",
        "settings: {} ({})",
        settings_file.state.description(),
        settings_file
            .path
            .as_deref()
            .map_or_else(|| "-".to_owned(), |path| path.display().to_string())
    );
    let renderer = if matches!(settings_file.state, settings::State::Missing) {
        adapter::load_preference(app::APP_NAME)
    } else {
        adapter::Preference::from_token(&settings_file.settings.renderer)
    };
    (settings_file, renderer)
}

/// Start a fresh instance of this executable after a renderer preference change.
fn relaunch() {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            tracing::error!(
                target: "app",
                "restart failed: cannot locate the executable: {err}"
            );
            return;
        }
    };
    if let Err(err) = Command::new(exe).spawn() {
        tracing::error!(target: "app", "restart failed: {err}");
    }
}
