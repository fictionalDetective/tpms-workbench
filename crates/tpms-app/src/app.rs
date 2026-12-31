// SPDX-License-Identifier: Apache-2.0

//! The application shell: menu bar, status bar and the dock area between them.
//!
//! P0-11 built the window, P0-12 fills it with the 27 panel arrangement and remembers
//! it, P0-13 adds the design tokens and theme, P0-16 chooses the wgpu adapter and shows
//! a banner when the session runs on the software rasterizer, P0-17 adds the diagnostics
//! window under Help. There is still nothing to compute: every dock panel is a
//! placeholder that names the task which will give it content.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use eframe::egui;
use eframe::wgpu::AdapterInfo;
use egui_dock::DockState;

use crate::adapter::{self, SoftwareReason};
use crate::diagnostics;
use crate::dock::{self, DOCK_KEY, DockTabs, Tab};
use crate::export_ui::{self, ExportUi, OpenOutcome, PathPrompt, PathPromptKind, ProjectSession};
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
    /// Current project session: `.tpms` project, path, dirty and read-only state (P2-03).
    session: ProjectSession,
    /// Export dialog state and worker channel (P2-03).
    export: ExportUi,
    /// Autosave timer for the recovery file (P2-03).
    autosave: export_ui::Autosave,
    /// Recovery offer shown at launch when a recovery file exists (P2-03).
    recovery_offer: Option<export_ui::RecoveryOffer>,
    /// Recent-project entries persisted in the settings file (P2-03).
    recents: Vec<settings::RecentEntry>,
    /// Pending Open/Save As path prompt (P2-03, no native file dialog crate).
    path_prompt: Option<PathPrompt>,
    /// One-line notice shown for project-session errors (P2-03).
    notice: Option<String>,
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
        let mut preview = preview::PreviewUi::install(cc);
        let session = ProjectSession::new();
        export_ui::sync_preview(&session.project.specimen, &mut preview.params);
        let recents = settings.settings.recent_projects.clone();
        let recovery_offer = export_ui::read_recovery();
        if let Some(offer) = &recovery_offer {
            tracing::info!(
                target: "app.project",
                "recovery file found: {}",
                offer.label
            );
        }
        Self {
            preview,
            session,
            export: ExportUi::new(),
            autosave: export_ui::Autosave::new(),
            recovery_offer,
            recents,
            path_prompt: None,
            notice: None,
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

    /// Push the current project specimen into the live preview parameters.
    fn sync_preview(&mut self) {
        export_ui::sync_preview(&self.session.project.specimen, &mut self.preview.params);
    }

    /// File > New: discard the current session for a fresh default project.
    fn new_project(&mut self) {
        self.session = ProjectSession::new();
        self.sync_preview();
        self.autosave.reset();
        self.export.close();
        export_ui::remove_recovery();
        tracing::info!(target: "app.project", "new project");
    }

    /// File > Save: save to the current path, or report that Save As is needed.
    fn save_current(&mut self) {
        match self.session.save() {
            Ok(path) => {
                tracing::info!(target: "app.project", "saved project to {}", path.display());
                self.after_save(&path);
            }
            Err(message) => self.notice = Some(message),
        }
    }

    /// Shared post-save bookkeeping: clear recovery and refresh the recent list.
    fn after_save(&mut self, path: &Path) {
        self.autosave.reset();
        export_ui::remove_recovery();
        let saved_unix = export_ui::modified_unix(path);
        let entry = export_ui::recent_entry(&self.session, path, saved_unix);
        export_ui::remember_recent(&mut self.recents, entry);
    }

    /// Open a project from the recent list; failures keep the current project.
    fn open_recent_path(&mut self, path: &Path) {
        match self.session.open(path) {
            Ok(OpenOutcome::Editable) => {
                self.sync_preview();
                self.autosave.reset();
                export_ui::remove_recovery();
                tracing::info!(target: "app.project", "opened project {}", path.display());
            }
            Ok(OpenOutcome::ReadOnly(summary)) => {
                self.notice = Some(summary);
                tracing::warn!(
                    target: "app.project",
                    "opened newer-version project read-only: {}",
                    path.display()
                );
            }
            Err(message) => {
                tracing::warn!(target: "app.project", "could not open project: {message}");
                self.notice = Some(message);
            }
        }
    }

    /// Poll the export worker and fold its outcome into the session.
    fn poll_export(&mut self) {
        let Some(outcome) = self.export.poll() else {
            return;
        };
        match outcome {
            Ok(success) => {
                self.session.project.last_report = Some(success.last_report.clone());
                self.session.note_edit();
                self.autosave.reset();
                tracing::info!(
                    target: "app.export",
                    "export wrote {} file(s) and {} archive in {:.1} ms",
                    success.written.len(),
                    if success.archive.is_some() { "1" } else { "0" },
                    success.report.elapsed_ms
                );
            }
            Err(message) => {
                tracing::warn!(target: "app.export", "export failed: {message}");
            }
        }
    }

    /// Write the recovery file when the project is dirty and the timer is due.
    fn autosave_tick(&mut self) {
        if !self.autosave.due(
            Instant::now(),
            self.session.dirty,
            self.session.is_read_only(),
        ) {
            return;
        }
        match export_ui::write_recovery(&self.session.project, self.session.path.as_deref()) {
            Ok(path) => tracing::info!(
                target: "app.project",
                "autosaved recovery file to {}",
                path.display()
            ),
            Err(message) => tracing::warn!(target: "app.project", "autosave failed: {message}"),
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

    /// File menu: New, Open, Save, Save As, Export, recent projects and Quit (P2-03).
    fn file_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("File", |ui| {
            let busy = self.export.is_running();
            if ui.add_enabled(!busy, egui::Button::new("New")).clicked() {
                self.new_project();
                ui.close();
            }
            if ui
                .add_enabled(!busy, egui::Button::new("Open..."))
                .clicked()
            {
                self.path_prompt = Some(PathPrompt::open());
                ui.close();
            }
            let read_only = self.session.is_read_only();
            let has_path = self.session.path.is_some();
            if ui
                .add_enabled(!busy && !read_only && has_path, egui::Button::new("Save"))
                .clicked()
            {
                self.save_current();
                ui.close();
            }
            if ui
                .add_enabled(!busy && !read_only, egui::Button::new("Save As..."))
                .clicked()
            {
                self.path_prompt = Some(PathPrompt::save_as(&self.session));
                ui.close();
            }
            ui.separator();
            if ui.button("Export...").clicked() {
                self.export.open(&self.session);
                ui.close();
            }
            if !self.recents.is_empty() && !busy {
                let entries = self.recents.clone();
                let mut chosen: Option<String> = None;
                ui.menu_button("Recent projects", |ui| {
                    for entry in &entries {
                        if ui.button(export_ui::recent_label(entry)).clicked() {
                            chosen = Some(entry.path.clone());
                            ui.close();
                        }
                    }
                });
                if let Some(path) = chosen {
                    self.open_recent_path(Path::new(&path));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Quit").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("menu_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                self.file_menu(ui);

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

    fn status_bar(&self, ui: &mut egui::Ui) {
        let project = self.session.status_text();
        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(theme::space::M);
                ui.label(status_line());
                ui.separator();
                ui.label(project);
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
                session: &mut self.session,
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

    /// Open/Save As path entry window (no native file dialog crate).
    fn path_prompt_window(&mut self, ctx: &egui::Context) {
        let Some(mut prompt) = self.path_prompt.take() else {
            return;
        };
        let mut window_open = true;
        let mut submit = false;
        let mut cancelled = false;
        let title = match prompt.kind {
            PathPromptKind::Open => "Open project",
            PathPromptKind::SaveAs => "Save project as",
        };
        egui::Window::new(title)
            .open(&mut window_open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.label("Project file path (.tpms):");
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut prompt.path)
                        .desired_width(f32::INFINITY)
                        .hint_text("C:\\Projects\\lattice.tpms"),
                );
                if edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if let Some(error) = &prompt.error {
                    ui.colored_label(theme::active_palette(ui.ctx()).danger, error);
                }
                ui.horizontal(|ui| {
                    let action = match prompt.kind {
                        PathPromptKind::Open => "Open",
                        PathPromptKind::SaveAs => "Save",
                    };
                    if ui.button(action).clicked() {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancelled = true;
                    }
                });
            });
        if !window_open || cancelled {
            return;
        }
        if !submit {
            self.path_prompt = Some(prompt);
            return;
        }
        let path = PathBuf::from(prompt.path.trim());
        match prompt.kind {
            PathPromptKind::Open => {
                if path.as_os_str().is_empty() {
                    prompt.error = Some(String::from("Enter a project file path before opening."));
                    self.path_prompt = Some(prompt);
                    return;
                }
                match self.session.open(&path) {
                    Ok(OpenOutcome::Editable) => {
                        self.sync_preview();
                        self.autosave.reset();
                        export_ui::remove_recovery();
                        tracing::info!(
                            target: "app.project",
                            "opened project {}",
                            path.display()
                        );
                    }
                    Ok(OpenOutcome::ReadOnly(summary)) => {
                        tracing::warn!(
                            target: "app.project",
                            "opened newer-version project read-only: {}",
                            path.display()
                        );
                        self.notice = Some(summary);
                    }
                    Err(message) => {
                        prompt.error = Some(message);
                        self.path_prompt = Some(prompt);
                    }
                }
            }
            PathPromptKind::SaveAs => match self.session.save_as(&path) {
                Ok(saved) => {
                    tracing::info!(target: "app.project", "saved project to {}", saved.display());
                    self.after_save(&saved);
                }
                Err(message) => {
                    prompt.error = Some(message);
                    self.path_prompt = Some(prompt);
                }
            },
        }
    }

    /// One-line notice window for project-session errors and read-only messages.
    fn notice_window(&mut self, ctx: &egui::Context) {
        let Some(message) = self.notice.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new("TPMS Workbench")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(message);
                ui.add_space(theme::space::S);
                if ui.button("OK").clicked() {
                    self.notice = None;
                }
            });
        if !open {
            self.notice = None;
        }
    }

    /// Launch recovery offer: recover the autosaved project or discard the file.
    fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(offer) = self.recovery_offer.take() else {
            return;
        };
        let mut keep_open = true;
        let mut recover = false;
        let mut discard = false;
        egui::Window::new("Recover unsaved project")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label("An autosaved recovery file exists from a previous session:");
                ui.label(
                    egui::RichText::new(&offer.label)
                        .strong()
                        .color(theme::active_palette(ui.ctx()).warning),
                );
                ui.label("Recover it into the editor, or discard the recovery file.");
                ui.horizontal(|ui| {
                    if ui.button("Recover").clicked() {
                        recover = true;
                    }
                    if ui.button("Discard").clicked() {
                        discard = true;
                    }
                });
            });
        if recover {
            self.session
                .load(offer.project.clone(), offer.source_path.clone(), true);
            self.sync_preview();
            self.autosave.reset();
            export_ui::remove_recovery();
            tracing::info!(target: "app.project", "recovered {}", offer.label);
        } else if discard {
            export_ui::remove_recovery();
            tracing::info!(target: "app.project", "discarded recovery {}", offer.label);
        } else if keep_open {
            self.recovery_offer = Some(offer);
        }
    }
}

impl eframe::App for Workbench {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_export();
        self.menu_bar(ui);
        self.software_banner(ui);
        self.status_bar(ui);
        self.dock_area(ui);
        self.about_window(ui);
        self.diagnostics_window(ui);
        self.export.window(&ctx, &mut self.session);
        self.path_prompt_window(&ctx);
        self.recovery_window(&ctx);
        self.notice_window(&ctx);
        if self.export.is_running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.autosave_tick();
        self.smoke_frame(&ctx);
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
            recent_projects: self.recents.clone(),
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
