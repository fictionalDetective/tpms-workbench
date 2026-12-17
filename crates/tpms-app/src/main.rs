// SPDX-License-Identifier: Apache-2.0

//! The TPMS Workbench desktop application.
//!
//! Phase 0 shell: one window, a menu bar, a status bar and the 27 dock layout. The
//! geometry itself arrives in Phase 1.

// No console window behind the product. Debug builds keep it: until file logging lands
// in P0-18, stdout is the only place a panic trace appears.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adapter;
mod app;
mod diagnostics;
mod dock;
mod theme;

use std::process::Command;

use eframe::egui;

/// 64x64 RGBA pixels of the application icon, for the window and taskbar button. The
/// same artwork is embedded as a Windows icon resource by `build.rs` (P0-14).
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon-64.rgba");
/// Width and height of [`ICON_RGBA`].
const ICON_SIZE: u32 = 64;

fn main() -> eframe::Result {
    // The adapter has to be chosen before eframe builds the window, so the renderer
    // preference is resolved here: `--cpu-only` wins, then the saved setting.
    let launch = adapter::parse_args(std::env::args().skip(1));
    let saved_renderer = adapter::load_preference(app::APP_NAME);
    let active_renderer = adapter::effective(launch.cpu_only, saved_renderer);
    let startup = app::Startup {
        cpu_only: launch.cpu_only,
        saved_renderer,
        active_renderer,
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
        relaunch();
    }
    result
}

/// Start a fresh instance of this executable after a renderer preference change.
fn relaunch() {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            eprintln!("[app] restart failed: cannot locate the executable: {err}");
            return;
        }
    };
    if let Err(err) = Command::new(exe).spawn() {
        eprintln!("[app] restart failed: {err}");
    }
}
