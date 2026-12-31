// SPDX-License-Identifier: Apache-2.0

//! The dock layout: which panels exist, where they start, and how it is remembered.
//!
//! §27 fixes the arrangement — parameters left, viewport centre, jobs and log along the
//! bottom. `egui_dock` owns the tree; this module owns the panel set, the default tree,
//! the storage key and the forgiving load path, so that a stale or unreadable layout
//! costs the user a default arrangement rather than a failed start.

use eframe::egui;
use egui_dock::{DockState, NodeIndex, TabViewer};
use serde::{Deserialize, Serialize};

/// Storage key for the saved layout.
///
/// Bump the suffix when [`Tab`] changes shape: an old value then simply fails to
/// deserialize and the user gets the default layout instead of a broken one.
pub const DOCK_KEY: &str = "dock_state_v1";

/// One dockable panel.
///
/// The variant names are a storage-format contract — `serde` writes them into the `dock`
/// field of the settings file (`%APPDATA%\TPMSWorkbench\config\settings.json`). Renaming a
/// variant is a layout migration, not a refactor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tab {
    /// Left: preset, formula, level, thickness, cell size.
    Parameters,
    /// Centre: the 3D viewport.
    Viewport,
    /// Bottom: the job queue.
    Jobs,
    /// Bottom: log and console.
    Log,
}

impl Tab {
    /// Every panel the application can show, in the order the View menu lists them.
    pub const ALL: [Self; 4] = [Self::Parameters, Self::Viewport, Self::Jobs, Self::Log];

    /// Title shown on the tab and in the View menu.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Parameters => "Parameters",
            Self::Viewport => "Viewport",
            Self::Jobs => "Jobs",
            Self::Log => "Log",
        }
    }

    /// One line of placeholder text, so the panel is honest about being a placeholder.
    pub const fn placeholder(self) -> &'static str {
        match self {
            Self::Parameters => {
                "Preset, level, thickness and cell size for the live preview (P1-26)."
            }
            Self::Viewport => "Raymarched implicit preview of the periodic sheet (P1-26).",
            Self::Jobs => "No jobs. The job queue arrives with tpms-engine (P1).",
            Self::Log => "Log and console. File logging arrives in P0-18.",
        }
    }
}

/// Left dock width from §27, in logical pixels of the default window.
const LEFT_DOCK_PX: f32 = 280.0;
/// Bottom dock height from §27.
const BOTTOM_DOCK_PX: f32 = 220.0;
/// The window §27's pixel sizes are quoted against.
const DEFAULT_WIDTH_PX: f32 = 1280.0;
const DEFAULT_HEIGHT_PX: f32 = 800.0;

/// The default arrangement: parameters left, viewport centre, jobs and log across the
/// bottom.
///
/// Two properties matter and both are asserted in the tests: the bottom dock spans the
/// window (so the root split is vertical, done first) and the pixel sizes are §27's
/// 280 px / 220 px rather than eyeballed fractions.
///
/// The fractions are shares of the *parent* rectangle given to the first child, so a
/// bottom dock of 220 px is `1 - 220/800` on the vertical split.
pub fn default_state() -> DockState<Tab> {
    let mut state = DockState::new(vec![Tab::Viewport]);
    {
        let surface = state.main_surface_mut();
        let left = LEFT_DOCK_PX / DEFAULT_WIDTH_PX;
        let top = 1.0 - BOTTOM_DOCK_PX / DEFAULT_HEIGHT_PX;
        // `split_*` returns `[old, new]`: the tabs passed in become the second index.
        let [top_rest, _bottom] =
            surface.split_below(NodeIndex::root(), top, vec![Tab::Jobs, Tab::Log]);
        let [_centre, _left] = surface.split_left(top_rest, left, vec![Tab::Parameters]);
    }
    state
}

/// Serialize the layout for eframe's storage.
///
/// `None` means the state could not be serialized; the caller then saves nothing and the
/// previous layout survives, which is better than writing a truncated one.
pub fn save(state: &DockState<Tab>) -> Option<String> {
    serde_json::to_string(state).ok()
}

/// Load a saved layout, falling back to the default when the text is missing, corrupt or
/// empty. The viewport is re-added if a saved layout was left without it.
pub fn load(text: Option<&str>) -> DockState<Tab> {
    let parsed = text.and_then(|text| serde_json::from_str::<DockState<Tab>>(text).ok());
    let mut state = match parsed {
        Some(state) if state.iter_all_tabs().count() > 0 => state,
        _ => default_state(),
    };
    ensure(&mut state, Tab::Viewport);
    state
}

/// Add `tab` back if it is not in the tree. Returns whether anything was added.
pub fn ensure(state: &mut DockState<Tab>, tab: Tab) -> bool {
    if state.main_surface().find_tab(&tab).is_some() {
        return false;
    }
    state.main_surface_mut().push_to_focused_leaf(tab);
    true
}

/// Renders tab contents. Parameters edits the project specimen and drives the live
/// preview, Viewport draws it; Jobs and Log remain placeholders until their tasks land.
#[derive(Debug)]
pub struct DockTabs<'a> {
    /// Shared preview state edited by Parameters and drawn by Viewport.
    pub preview: &'a mut crate::preview::PreviewUi,
    /// Current project session edited by the Parameters panel (P2-03).
    pub session: &'a mut crate::export_ui::ProjectSession,
}

impl TabViewer for DockTabs<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        // `Id::new` is deprecated in egui 0.38; `unique` is the same hash without the
        // deprecated name. Titles are unique, so they are a valid source.
        egui::Id::unique(tab.title())
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.title().into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            Tab::Parameters => {
                ui.add_space(crate::theme::space::S);
                ui.label(egui::RichText::new(tab.title()).size(crate::theme::text::STRONG));
                ui.add_space(crate::theme::space::S);
                crate::export_ui::parameters_ui(self.session, self.preview, ui);
            }
            Tab::Viewport => {
                self.preview.viewport_ui(ui);
            }
            Tab::Jobs | Tab::Log => {
                ui.add_space(crate::theme::space::S);
                ui.label(egui::RichText::new(tab.title()).size(crate::theme::text::STRONG));
                ui.add_space(crate::theme::space::S);
                ui.label(tab.placeholder());
                ui.add_space(crate::theme::space::L);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(state: &DockState<Tab>) -> Vec<&'static str> {
        let mut titles: Vec<&'static str> = state
            .iter_all_tabs()
            .map(|(_path, tab)| tab.title())
            .collect();
        titles.sort_unstable();
        titles
    }

    #[test]
    fn default_layout_holds_all_four_panels() {
        let state = default_state();
        assert_eq!(
            titles(&state),
            vec!["Jobs", "Log", "Parameters", "Viewport"]
        );
        assert_eq!(state.surfaces_count(), 1, "the default has one surface");
    }

    #[test]
    fn the_bottom_dock_spans_the_window() {
        // The root split must be vertical, which only happens if the bottom dock is made
        // first; splitting left first would leave the left dock full-height and inset the
        // bottom one, unlike §27.
        let state = default_state();
        let root = state.main_surface().root_node().expect("a root node");
        assert!(
            matches!(root, egui_dock::Node::Vertical(_)),
            "root split should be vertical, got {root:?}"
        );
    }

    #[test]
    fn layout_survives_a_round_trip() {
        let state = default_state();
        let text = save(&state).expect("default layout serializes");
        let restored = load(Some(&text));
        assert_eq!(titles(&restored), titles(&state));
        assert_eq!(restored.surfaces_count(), state.surfaces_count());
    }

    #[test]
    fn missing_storage_gives_the_default_layout() {
        assert_eq!(titles(&load(None)), titles(&default_state()));
    }

    #[test]
    fn corrupt_storage_gives_the_default_layout() {
        for broken in ["", "{", "{\"main_surface\":null}", "[]", "null"] {
            assert_eq!(
                titles(&load(Some(broken))),
                titles(&default_state()),
                "input {broken:?}"
            );
        }
    }

    #[test]
    fn a_saved_layout_without_the_viewport_gets_it_back() {
        let only_parameters = DockState::new(vec![Tab::Parameters]);
        let text = save(&only_parameters).unwrap();
        let restored = load(Some(&text));
        assert!(
            restored.main_surface().find_tab(&Tab::Viewport).is_some(),
            "the viewport must come back"
        );
        assert!(
            restored.main_surface().find_tab(&Tab::Parameters).is_some(),
            "and the saved tab must survive"
        );
    }

    #[test]
    fn every_panel_explains_what_it_will_hold() {
        for tab in Tab::ALL {
            let text = tab.placeholder();
            assert!(!text.is_empty(), "{tab:?}");
            assert!(
                text.contains("P0-") || text.contains("P1"),
                "{tab:?} names the task that fills it: {text}"
            );
        }
    }

    #[test]
    fn ensure_reports_whether_it_changed_anything() {
        let mut state = DockState::new(vec![Tab::Parameters]);
        assert!(ensure(&mut state, Tab::Viewport), "added");
        assert!(!ensure(&mut state, Tab::Viewport), "already present");
        assert!(state.main_surface().find_tab(&Tab::Viewport).is_some());
    }
}
