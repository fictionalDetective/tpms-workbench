// SPDX-License-Identifier: Apache-2.0

//! The TPMS Workbench desktop application.
//!
//! Phase 0 shell: one window, a menu bar, a status bar and the §27 dock layout. The
//! geometry itself arrives in Phase 1.

// No console window behind the product. Debug builds keep it: until file logging lands
// in P0-18, stdout is the only place a panic trace appears.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dock;
mod theme;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1100.0, 700.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(app::Workbench::new(cc)))),
    )
}
