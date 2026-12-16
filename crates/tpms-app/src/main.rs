// SPDX-License-Identifier: Apache-2.0

//! The TPMS Workbench desktop application.
//!
//! Phase 0 shell: one window with a menu bar and a status bar. The viewport and the
//! dockable panels arrive in P0-12, the theme in P0-13.
//!
//! egui 0.38 gives the application a root `Ui` (`eframe::App::ui`) and merges the old
//! `TopBottomPanel`/`SidePanel` types into `egui::Panel`, so panels are added to that
//! `Ui` rather than to the `Context`.

// No console window behind the product. Debug builds keep it: until file logging lands
// in P0-18, stdout is the only place a panic trace appears.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

/// Shown in the title bar, the About dialog and the status bar.
const APP_NAME: &str = "TPMS Workbench";

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 640.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|_cc| Ok(Box::new(Workbench::default()))),
    )
}

#[derive(Debug, Default)]
struct Workbench {
    about_open: bool,
}

impl eframe::App for Workbench {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.menu_bar(ui);
        Self::status_bar(ui);
        Self::central_panel(ui);
        self.about_window(ui);
    }
}

impl Workbench {
    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("menu_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.add_enabled(false, egui::Button::new("No panels yet (P0-12)"));
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("About").clicked() {
                        self.about_open = true;
                        ui.close();
                    }
                });
            });
        });
    }

    fn status_bar(ui: &mut egui::Ui) {
        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(status_line());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                });
            });
        });
    }

    fn central_panel(ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.heading(APP_NAME);
                ui.label(
                    "Phase 0 shell. The geometry viewport arrives with the dock layout (P0-12).",
                );
            });
        });
    }

    fn about_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Window::new("About")
            .open(&mut self.about_open)
            .resizable(false)
            .collapsible(false)
            .show(&ctx, |ui| {
                ui.heading(APP_NAME);
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.label("Apache-2.0, no warranty.");
            });
    }
}

/// Status bar text. Pure, so it can be tested without opening a window.
fn status_line() -> String {
    format!("{APP_NAME} - Phase 0 - ready")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_names_the_app_and_the_phase() {
        let line = status_line();
        assert!(line.contains(APP_NAME), "{line}");
        assert!(line.contains("Phase 0"), "{line}");
    }
}
