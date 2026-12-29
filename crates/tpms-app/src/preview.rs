// SPDX-License-Identifier: Apache-2.0

//! The live preview panels (P1-26): field controls and the raymarched viewport.
//!
//! Everything the preview needs is one [`PreviewParams`] value. The Parameters
//! panel edits it, the Viewport panel draws it through a single egui-wgpu callback
//! and turns drag/scroll gestures into orbit-camera changes. A parameter change
//! only rewrites the 64-byte uniform on the next frame; the shader is already
//! compiled and is never rebuilt.

use eframe::egui;
use tpms_render::{PreviewCamera, PreviewParams, PreviewPreset};

use crate::theme;

/// Minimum and maximum zoom distance in cell lengths.
const MIN_DISTANCE: f32 = 1.35;
const MAX_DISTANCE: f32 = 8.0;
/// Radians of orbit per logical pixel dragged.
const ORBIT_SPEED: f32 = 0.009;
/// Zoom exponent per scroll unit; positive scroll (up) moves the camera closer.
const ZOOM_SPEED: f32 = 0.0015;
/// Pitch clamp in radians, just short of the poles so the camera basis stays stable.
const PITCH_LIMIT: f32 = 1.45;

/// Turn a viewport drag into orbit-camera changes, clamping the pitch.
fn apply_orbit(camera: &mut PreviewCamera, delta: egui::Vec2) {
    camera.yaw -= delta.x * ORBIT_SPEED;
    camera.pitch = (camera.pitch + delta.y * ORBIT_SPEED).clamp(-PITCH_LIMIT, PITCH_LIMIT);
}

/// Turn a scroll delta into a zoom change, clamping the distance.
fn apply_zoom(camera: &mut PreviewCamera, scroll: f32) {
    camera.distance =
        (camera.distance * (-scroll * ZOOM_SPEED).exp()).clamp(MIN_DISTANCE, MAX_DISTANCE);
}

/// State of the Parameters and Viewport panels.
#[derive(Debug)]
pub(crate) struct PreviewUi {
    /// Field, camera and debug settings sent to the shader each frame.
    pub(crate) params: PreviewParams,
    /// Why the preview pipeline is unavailable, if installation failed.
    error: Option<String>,
    /// Smoothed frame interval for the heads-up display, in milliseconds.
    frame_ms: f32,
}

impl PreviewUi {
    /// Install the preview pipeline into eframe's renderer, if one exists.
    pub(crate) fn install(cc: &eframe::CreationContext<'_>) -> Self {
        let error = if let Some(render_state) = cc.wgpu_render_state.as_ref() {
            match tpms_render::install(render_state) {
                Ok(()) => {
                    tracing::info!(
                        target: "app.preview",
                        "raymarch preview pipeline installed ({} step limit)",
                        tpms_render::MAX_STEPS
                    );
                    None
                }
                Err(err) => {
                    tracing::error!(
                        target: "app.preview",
                        "raymarch preview pipeline failed to install: {err}"
                    );
                    Some(format!("The raymarch pipeline failed to install: {err}"))
                }
            }
        } else {
            tracing::error!(
                target: "app.preview",
                "raymarch preview unavailable: eframe has no wgpu render state"
            );
            Some(String::from(
                "The preview needs the wgpu renderer, but no render state is available.",
            ))
        };
        Self {
            params: PreviewParams::default(),
            error,
            frame_ms: 0.0,
        }
    }

    /// Reset the orbit camera to the default three-quarter view.
    pub(crate) fn reset_camera(&mut self) {
        self.params.camera.reset();
    }

    /// Draw the Parameters panel content.
    pub(crate) fn parameters_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Surface").strong());
        ui.horizontal_wrapped(|ui| {
            for preset in PreviewPreset::ALL {
                ui.selectable_value(&mut self.params.preset, preset, preset.name());
            }
        });
        ui.add_space(theme::space::S);

        ui.label(egui::RichText::new("Sheet").strong());
        ui.spacing_mut().slider_width = (ui.available_width() - 76.0).max(80.0);
        ui.label("Level c");
        ui.add(egui::Slider::new(&mut self.params.level, -1.5..=1.8).fixed_decimals(3));
        ui.add_space(theme::space::XS);
        ui.label("Half-thickness t (field units)");
        ui.add(egui::Slider::new(&mut self.params.thickness_offset, 0.02..=0.9).fixed_decimals(3));
        ui.add_space(theme::space::XS);
        ui.horizontal(|ui| {
            ui.label("Cell size L");
            ui.add(
                egui::DragValue::new(&mut self.params.cell_size_mm)
                    .speed(0.1)
                    .range(1.0..=200.0)
                    .suffix(" mm"),
            );
        });
        ui.checkbox(&mut self.params.debug_steps, "Colour by step count");
        if ui.button("Reset camera").clicked() {
            self.reset_camera();
        }

        ui.add_space(theme::space::M);
        ui.separator();
        ui.add_space(theme::space::S);
        ui.label(
            egui::RichText::new(
                "Live preview: changes rewrite the uniform buffer and redraw immediately. \
                 Drag the viewport to orbit, scroll to zoom, double-click to reset.",
            )
            .size(theme::text::CAPTION)
            .color(theme::active_palette(ui.ctx()).text_secondary),
        );
    }

    /// Draw the raymarched viewport and its heads-up display.
    pub(crate) fn viewport_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.vertical_centered(|ui| {
                ui.add_space(theme::space::XL);
                ui.label(egui::RichText::new("Live preview unavailable").strong());
                ui.label(error);
            });
            return;
        }

        let size = ui.available_size();
        if size.x < 2.0 || size.y < 2.0 {
            return;
        }
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());

        // Smoothed frame interval for the HUD; egui reports the interval it is
        // targeting between repaints, which is what the user feels while dragging.
        let dt_ms = (ui.input(|input| input.stable_dt) * 1000.0).clamp(0.01, 1000.0);
        self.frame_ms = if self.frame_ms <= 0.0 {
            dt_ms
        } else {
            self.frame_ms * 0.9 + dt_ms * 0.1
        };

        if response.dragged() {
            apply_orbit(&mut self.params.camera, response.drag_delta());
        }
        if response.double_clicked() {
            self.reset_camera();
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                apply_zoom(&mut self.params.camera, scroll);
            }
        }

        ui.painter()
            .add(tpms_render::paint_callback(rect, self.params));

        let status = format!("Live - tier 0 - {:.1} ms", self.frame_ms);
        let summary = format!(
            "{}  c = {:.3}  t = {:.3}  L = {:.1} mm",
            self.params.preset.name(),
            self.params.level,
            self.params.thickness_offset,
            self.params.cell_size_mm
        );
        let painter = ui.painter_at(rect);
        Self::hud(&painter, rect, egui::Align2::LEFT_TOP, status);
        Self::hud(&painter, rect, egui::Align2::LEFT_BOTTOM, summary);
        Self::hud(
            &painter,
            rect,
            egui::Align2::RIGHT_BOTTOM,
            String::from("drag: orbit - scroll: zoom - double-click: reset"),
        );
    }

    /// One non-interactive HUD chip anchored to a corner of the viewport.
    fn hud(painter: &egui::Painter, rect: egui::Rect, align: egui::Align2, text: String) {
        let text_color = egui::Color32::from_rgb(0xE8, 0xEB, 0xF0);
        let galley = painter.layout_no_wrap(
            text,
            egui::FontId::proportional(theme::text::SMALL),
            text_color,
        );
        let padding = egui::vec2(8.0, 4.0);
        let chip = galley.size() + padding * 2.0;
        let margin = 8.0;
        let origin = match align {
            egui::Align2::LEFT_BOTTOM => {
                egui::pos2(rect.left() + margin, rect.bottom() - margin - chip.y)
            }
            egui::Align2::RIGHT_BOTTOM => egui::pos2(
                rect.right() - margin - chip.x,
                rect.bottom() - margin - chip.y,
            ),
            _ => egui::pos2(rect.left() + margin, rect.top() + margin),
        };
        let chip_rect = egui::Rect::from_min_size(origin, chip);
        painter.rect_filled(
            chip_rect,
            egui::CornerRadius::same(theme::radius::CONTROL),
            egui::Color32::from_black_alpha(160),
        );
        painter.galley(origin + padding, galley, text_color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_preview_is_the_gyroid_with_a_visible_sheet() {
        let params = PreviewParams::default();
        assert_eq!(params.preset, PreviewPreset::Gyroid);
        assert!(params.thickness_offset > 0.0);
        assert!(params.cell_size_mm > 0.0);
    }

    #[test]
    fn orbit_drag_updates_yaw_and_clamps_pitch_at_the_poles() {
        let mut camera = PreviewCamera::default();
        let (yaw, pitch) = (camera.yaw, camera.pitch);
        apply_orbit(&mut camera, egui::vec2(20.0, 10.0));
        assert!((camera.yaw - (yaw - 20.0 * ORBIT_SPEED)).abs() < 1e-6);
        assert!((camera.pitch - (pitch + 10.0 * ORBIT_SPEED)).abs() < 1e-6);

        apply_orbit(&mut camera, egui::vec2(0.0, 10_000.0));
        assert!((camera.pitch - PITCH_LIMIT).abs() < 1e-6);
        apply_orbit(&mut camera, egui::vec2(0.0, -10_000.0));
        assert!((camera.pitch + PITCH_LIMIT).abs() < 1e-6);
    }

    #[test]
    fn scroll_zoom_is_exponential_and_clamped() {
        let mut camera = PreviewCamera::default();
        let before = camera.distance;
        apply_zoom(&mut camera, 100.0);
        assert!(camera.distance < before, "scrolling up moves closer");
        apply_zoom(&mut camera, -100.0);
        assert!(
            (camera.distance - before).abs() < 1e-5,
            "zoom is reversible"
        );

        apply_zoom(&mut camera, 100_000.0);
        assert!((camera.distance - MIN_DISTANCE).abs() < 1e-6);
        apply_zoom(&mut camera, -100_000.0);
        assert!((camera.distance - MAX_DISTANCE).abs() < 1e-6);
    }

    #[test]
    fn reset_camera_restores_the_default_view() {
        let mut ui_params = PreviewParams {
            camera: PreviewCamera {
                yaw: 2.0,
                pitch: -0.5,
                distance: 5.0,
            },
            ..PreviewParams::default()
        };
        ui_params.camera.reset();
        assert_eq!(ui_params.camera, PreviewCamera::default());
    }
}
