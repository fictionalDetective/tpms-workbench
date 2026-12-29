// SPDX-License-Identifier: Apache-2.0

//! The application shell: menu bar, status bar and the dock area between them.
//!
//! P0-11 built the window, P0-12 fills it with the 27 panel arrangement and remembers
//! it, P0-13 adds the design tokens and theme, P0-16 chooses the wgpu adapter and shows
//! a banner when the session runs on the software rasterizer, P0-17 adds the diagnostics
//! window under Help. There is still nothing to compute: every dock panel is a
//! placeholder that names the task which will give it content.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;
use eframe::wgpu::AdapterInfo;
use egui_dock::DockState;

use crate::adapter::{self, SoftwareReason};
use crate::diagnostics;
use crate::dock::{self, DOCK_KEY, DockTabs, Tab};
use crate::preview;
use crate::settings;
use crate::theme;

/// Shown in the title bar, the About dialog and the status bar.
pub const APP_NAME: &str = "TPMS Workbench";

/// Set when the user asks for a restart with a changed renderer preference. `main` reads
/// it after `eframe::run_native` returns (storage saved, window destroyed) and relaunches.
static RESTART_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Set by a `--smoke-test` run once both frames have painted with a wgpu adapter open.
/// `main` reads it after the event loop returns to choose the process exit code.
static SMOKE_PASSED: AtomicBool = AtomicBool::new(false);

/// Whether the `--smoke-test` run painted its frames with a wgpu adapter open.
pub fn smoke_passed() -> bool {
    SMOKE_PASSED.load(Ordering::SeqCst)
}

/// Frames a `--smoke-test` run paints before asking the window to close: the first proves
/// the UI tree builds, the second that the event loop repaints with the context open.
const SMOKE_FRAMES: u32 = 2;

/// State of a `--smoke-test` run (P0-22).
#[derive(Debug, Default)]
struct SmokeTest {
    frames: u32,
    passed: bool,
}

impl SmokeTest {
    /// Record one painted frame; returns `true` when the window should close now.
    fn on_frame(&mut self, adapter_present: bool) -> bool {
        self.frames += 1;
        if self.frames > SMOKE_FRAMES {
            return true;
        }
        tracing::info!(
            target: "app.smoke",
            "smoke test: frame {} rendered (wgpu adapter present: {adapter_present})",
            self.frames
        );
        if self.frames == SMOKE_FRAMES {
            self.passed = adapter_present;
            true
        } else {
            false
        }
    }
}

/// Ask `main` to relaunch the process once the window has closed.
pub fn request_restart() {
    RESTART_REQUESTED.store(true, Ordering::SeqCst);
}

/// Take the restart request, clearing it.
pub fn take_restart_request() -> bool {
    RESTART_REQUESTED.swap(false, Ordering::SeqCst)
}

/// What `main` decided before eframe created the window or the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Startup {
    /// `--cpu-only` was passed for this run.
    pub cpu_only: bool,
    /// `--smoke-test` was passed: paint two frames, close and exit 0 if an adapter opened.
    pub smoke_test: bool,
    /// The renderer preference found in storage (what the Renderer menu edits).
    pub saved_renderer: adapter::Preference,
    /// The preference the adapter was actually chosen with (`--cpu-only` included).
    pub active_renderer: adapter::Preference,
    /// Logging and crash-reporter state for the diagnostics report (P0-18).
    pub logging: diagnostics::LoggingInfo,
    /// The versioned settings file loaded before the window (P0-19).
    pub settings: settings::Loaded,
}

/// The application state behind the window.
#[derive(Debug)]
pub struct Workbench {
    dock_state: DockState<Tab>,
    theme: theme::Preference,
    about_open: bool,
    startup: Startup,
    /// Renderer preference being edited; saved on exit and applied on the next launch.
    renderer: adapter::Preference,
    /// The adapter wgpu is actually rendering with (name, backend, device type, driver).
    adapter_info: Option<AdapterInfo>,
    /// Facts shown in Help > Diagnostics, captured once at startup.
    diagnostics: diagnostics::Snapshot,
    /// The versioned settings file loaded before the window (P0-19).
    settings: settings::Loaded,
    /// Whether the Diagnostics window is open.
    diagnostics_open: bool,
    /// Whether the report has been copied since the window was opened.
    diagnostics_copied: bool,
    /// Incremented each time the window is opened, so its scroll area starts at the top
    /// rather than where egui remembered it from the previous opening.
    diagnostics_views: u64,
    /// Present only on a `--smoke-test` run (P0-22).
    smoke: Option<SmokeTest>,
    /// Live raymarch preview state shared by the Parameters and Viewport tabs (P1-26).
    preview: preview::PreviewUi,
}

impl Workbench {
    /// Restore the dock layout and preferences, or start from the defaults.
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        // P0-19: the versioned settings file is authoritative. When it does not exist yet,
        // the values eframe's old key/value store wrote are carried over once.
        let migrating = matches!(startup.settings.state, settings::State::Missing);
        let theme = if migrating {
            cc.storage
                .and_then(|storage| storage.get_string(theme::PREFERENCE_KEY))
                .map_or_else(
                    || theme::Preference::from_token(&startup.settings.settings.theme),
                    |token| theme::Preference::from_token(&token),
                )
        } else {
            theme::Preference::from_token(&startup.settings.settings.theme)
        };
        let dock_text = if migrating {
            cc.storage.and_then(|storage| storage.get_string(DOCK_KEY))
        } else {
            startup.settings.settings.dock.clone()
        };
        theme::install(&cc.egui_ctx, theme);
        let diagnostics = diagnostics::Snapshot::capture(
            cc.wgpu_render_state.as_ref(),
            diagnostics::RendererInfo {
                saved: startup.saved_renderer,
                active: startup.active_renderer,
                cpu_only: startup.cpu_only,
            },
            startup.logging.clone(),
            diagnostics::SettingsInfo {
                file: startup.settings.report_path(),
                state: startup.settings.state.description(),
            },
        );
        let adapter_info = diagnostics.gpu.as_ref().map(|gpu| gpu.adapter.clone());
        let renderer = startup.saved_renderer;
        let settings = startup.settings.clone();
        let smoke = startup.smoke_test.then(SmokeTest::default);
        let preview = preview::PreviewUi::install(cc);
        Self {
            preview,
            dock_state: dock::load(dock_text.as_deref()),
            theme,
            about_open: false,
            startup,
            renderer,
            adapter_info,
            diagnostics,
            diagnostics_open: false,
            diagnostics_copied: false,
            diagnostics_views: 0,
            smoke,
            settings,
        }
    }

    /// P0-22: on a `--smoke-test` run, count painted frames and close the window after
    /// [`SMOKE_FRAMES`]; record the pass once an adapter was open for the second frame.
    fn smoke_frame(&mut self, ctx: &egui::Context) {
        let Some(smoke) = self.smoke.as_mut() else {
            return;
        };
        let close = smoke.on_frame(self.adapter_info.is_some());
        if smoke.passed {
            SMOKE_PASSED.store(true, Ordering::SeqCst);
        }
        if close {
            if smoke.frames == SMOKE_FRAMES {
                tracing::info!(
                    target: "app.smoke",
                    "smoke test: closing after {} frame(s)",
                    smoke.frames
                );
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            ctx.request_repaint();
        }
    }

    /// Why this session is on the software adapter, if it is.
    fn software_reason(&self) -> Option<(SoftwareReason, &AdapterInfo)> {
        let info = self.adapter_info.as_ref()?;
        adapter::software_reason(
            self.startup.active_renderer,
            info.device_type,
            self.startup.cpu_only,
        )
        .map(|reason| (reason, info))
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

                ui.menu_button("Theme", |ui| {
                    for preference in [
                        theme::Preference::System,
                        theme::Preference::Light,
                        theme::Preference::Dark,
                    ] {
                        if ui
                            .radio(self.theme == preference, preference.label())
                            .clicked()
                        {
                            self.theme = preference;
                            ui.ctx().set_theme(preference.to_egui());
                            ui.close();
                        }
                    }
                });

                ui.menu_button("Renderer", |ui| {
                    for preference in adapter::Preference::ALL {
                        if ui
                            .radio(self.renderer == preference, preference.label())
                            .clicked()
                        {
                            self.renderer = preference;
                            ui.close();
                        }
                    }
                    ui.separator();
                    if self.startup.cpu_only {
                        ui.label("--cpu-only overrides the saved setting for this run.");
                    } else if self.renderer != self.startup.active_renderer {
                        ui.label("Restart to apply the new renderer.");
                        if ui.button("Restart now").clicked() {
                            tracing::info!(
                                target: "app",
                                "renderer preference changed to {}; restarting",
                                self.renderer.token()
                            );
                            request_restart();
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    if let Some(info) = &self.adapter_info {
                        ui.separator();
                        ui.small(format!(
                            "Active: {} - {} - {}",
                            info.name,
                            adapter::backend_label(info.backend),
                            adapter::device_type_label(info.device_type)
                        ));
                    }
                });

                ui.menu_button("Help", |ui| {
                    if ui.button("Diagnostics").clicked() {
                        self.diagnostics_open = true;
                        self.diagnostics_copied = false;
                        self.diagnostics_views = self.diagnostics_views.wrapping_add(1);
                        ui.close();
                    }
                    if ui.button("About").clicked() {
                        self.about_open = true;
                        ui.close();
                    }
                });
            });
        });
    }

    /// Non-blocking strip shown while the session renders on the software adapter.
    fn software_banner(&self, ui: &mut egui::Ui) {
        let Some((reason, info)) = self.software_reason() else {
            return;
        };
        let palette = theme::active_palette(ui.ctx());
        egui::Panel::top("software_banner")
            .frame(
                egui::Frame::new()
                    .fill(palette.surface_raised)
                    .inner_margin(theme::margin(theme::space::M)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Software rendering")
                            .strong()
                            .color(palette.warning),
                    );
                    ui.label(adapter::software_banner_text(
                        reason,
                        &info.name,
                        info.backend,
                    ));
                });
            });
    }

    fn status_bar(ui: &mut egui::Ui) {
        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(theme::space::M);
                ui.label(status_line());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(theme::space::M);
                    ui.small(format!("v{}", env!("CARGO_PKG_VERSION")));
                });
            });
        });
    }

    fn dock_area(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let style = egui_dock::Style::from_egui(ui.style().as_ref());
            let mut tabs = DockTabs {
                preview: &mut self.preview,
            };
            egui_dock::DockArea::new(&mut self.dock_state)
                .style(style)
                .show_close_buttons(true)
                .draggable_tabs(true)
                .show_inside(ui, &mut tabs);
        });
    }

    fn about_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Window::new("About")
            .open(&mut self.about_open)
            .resizable(false)
            .collapsible(false)
            .show(&ctx, |ui| {
                ui.add_space(theme::space::XXL);
                ui.label(
                    egui::RichText::new(APP_NAME)
                        .size(theme::text::TITLE)
                        .strong(),
                );
                ui.add_space(theme::space::S);
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.label("Apache-2.0, no warranty.");
            });
    }

    /// Help > Diagnostics: the triage report with a button that copies it to the clipboard.
    fn diagnostics_window(&mut self, ui: &mut egui::Ui) {
        if !self.diagnostics_open {
            return;
        }
        let ctx = ui.ctx().clone();
        let mut open = self.diagnostics_open;
        egui::Window::new("Diagnostics")
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .default_size([760.0, 560.0])
            .min_size([420.0, 260.0])
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Copy to clipboard").clicked() {
                        ui.ctx().copy_text(self.diagnostics.report());
                        self.diagnostics_copied = true;
                    }
                    if self.diagnostics_copied {
                        let palette = theme::active_palette(ui.ctx());
                        ui.label(egui::RichText::new("Copied to clipboard").color(palette.success));
                    }
                });
                ui.add_space(theme::space::S);
                ui.separator();
                ui.add_space(theme::space::S);
                egui::ScrollArea::both()
                    .id_salt(("diagnostics_report", self.diagnostics_views))
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(self.diagnostics.report()).font(
                                egui::FontId::new(theme::text::SMALL, egui::FontFamily::Monospace),
                            ))
                            .selectable(true)
                            .wrap(),
                        );
                    });
            });
        self.diagnostics_open = open;
        if !open {
            self.diagnostics_copied = false;
        }
    }
}

impl eframe::App for Workbench {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.menu_bar(ui);
        self.software_banner(ui);
        Self::status_bar(ui);
        self.dock_area(ui);
        self.about_window(ui);
        self.diagnostics_window(ui);
        self.smoke_frame(ui.ctx());
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        // Window geometry stays in eframe's own key/value store; the app's preferences are
        // written to the versioned settings file (P0-19). A newer file is never overwritten.
        if !self.settings.writable() {
            return;
        }
        let Some(path) = self.settings.path.as_deref() else {
            return;
        };
        let next = settings::Settings {
            version: settings::SETTINGS_VERSION,
            theme: self.theme.token().to_owned(),
            renderer: self.renderer.token().to_owned(),
            dock: dock::save(&self.dock_state),
        };
        if let Err(err) = settings::save(path, &next) {
            tracing::error!(
                target: "app",
                "could not save settings to {}: {err}",
                path.display()
            );
        }
    }
}

/// Status bar text. Pure, so it can be tested without opening a window.
fn status_line() -> String {
    format!("{APP_NAME} - Phase 1 preview - ready")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_names_the_app_and_the_phase() {
        let line = status_line();
        assert!(line.contains(APP_NAME), "{line}");
        assert!(line.contains("Phase 1"), "{line}");
    }

    #[test]
    fn the_restart_request_is_consumed_once() {
        assert!(!take_restart_request());
        request_restart();
        assert!(take_restart_request());
        assert!(!take_restart_request());
    }

    #[test]
    fn smoke_test_paints_two_frames_and_passes_only_with_an_adapter() {
        let mut passed = SmokeTest::default();
        assert!(!passed.on_frame(true));
        assert!(!passed.passed);
        assert!(passed.on_frame(true));
        assert!(passed.passed);
        assert!(passed.on_frame(true), "stays closed once requested");

        let mut failed = SmokeTest::default();
        assert!(!failed.on_frame(true));
        assert!(failed.on_frame(false), "still closes without an adapter");
        assert!(!failed.passed);

        let mut missing_then_present = SmokeTest::default();
        assert!(!missing_then_present.on_frame(false));
        assert!(missing_then_present.on_frame(true));
        assert!(missing_then_present.passed, "the second frame decides");
    }
}
