// SPDX-License-Identifier: Apache-2.0

//! The application shell: menu bar, status bar and the dock area between them.
//!
//! P0-11 built the window, P0-12 fills it with the §27 panel arrangement and remembers
//! it. There is still nothing to compute: every panel is a placeholder that names the
//! task which will give it content.

use eframe::egui;
use egui_dock::DockState;

use crate::dock::{self, DOCK_KEY, DockTabs, Tab};

/// Shown in the title bar, the About dialog and the status bar.
pub const APP_NAME: &str = "TPMS Workbench";

/// The application state behind the window.
#[derive(Debug)]
pub struct Workbench {
    dock_state: DockState<Tab>,
    about_open: bool,
}

impl Workbench {
    /// Restore the dock layout, or start from the default one.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let saved = cc.storage.and_then(|storage| storage.get_string(DOCK_KEY));
        Self {
            dock_state: dock::load(saved.as_deref()),
            about_open: false,
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("menu_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("View", |ui| {
                    for tab in Tab::ALL {
                        let present = self.dock_state.main_surface().find_tab(&tab).is_some();
                        // A present panel is shown disabled rather than hidden: the menu
                        // doubles as an inventory of what the window can hold.
                        if ui
                            .add_enabled(!present, egui::Button::new(tab.title()))
                            .clicked()
                        {
                            dock::ensure(&mut self.dock_state, tab);
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Reset layout").clicked() {
                        self.dock_state = dock::default_state();
                        ui.close();
                    }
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

    fn dock_area(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let style = egui_dock::Style::from_egui(ui.style().as_ref());
            egui_dock::DockArea::new(&mut self.dock_state)
                .style(style)
                .show_close_buttons(true)
                .draggable_tabs(true)
                .show_inside(ui, &mut DockTabs);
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

impl eframe::App for Workbench {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.menu_bar(ui);
        Self::status_bar(ui);
        self.dock_area(ui);
        self.about_window(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // A serialization failure leaves the previous layout in place instead of
        // overwriting it with something half-written.
        if let Some(text) = dock::save(&self.dock_state) {
            storage.set_string(DOCK_KEY, text);
        }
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
