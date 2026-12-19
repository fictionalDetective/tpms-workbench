## 35. UI architecture in egui

- **State management:** one `AppState` owned by the UI thread, mutated only through commands (which gives undo and redo for free). The engine sends events over channels; the UI drains them at the start of each frame. No computation, file I/O, or blocking lock on the UI thread.

- **Repaint policy:** repaint on input or when an engine event arrives, not continuously, to save power; run continuously only while an animation or live preview is active.


- **UI kit crate (** **`tpms-ui-kit` ):** the theme module plus custom widgets (scrubbable number field, labelled slider with unit, section header with collapse, status chip, heatmap legend, tier badge, toast host). Application panels use only these widgets, so a visual change happens in one place.

- **Viewport:** an `egui_wgpu` paint callback that records into the shared device (Section 22); input handling is a small state machine mapping the chosen navigation preset to camera operations.

- **Layout persistence:** the dock state and workspaces serialise with `serde` into the settings file, with a version number and a reset-to-default command.

- **Testing:** unit tests for command and undo logic; screenshot (snapshot) tests of key panels in light and dark themes at two scales using egui’s testing support (verify the current crate, for example `egui_kittest` ); a contrast test over all token pairs; and a scripted "golden path" smoke test (open, choose mode, set specimen, target thickness and relative density, preview, fit, export STEP/STL/CSV, save and reopen the `.tpms` project) run in the sandbox lifecycle test.
