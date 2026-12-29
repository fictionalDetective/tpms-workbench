// SPDX-License-Identifier: Apache-2.0

//! Uniform packing for the raymarched preview.
//!
//! The shader takes four `vec4<f32>` values (64 bytes). Packing is done by hand so
//! the crate needs no extra serialization dependency, and the layout is asserted in
//! the tests below against the field names in `shader.wgsl`.

/// Built-in field families the preview can draw.
///
/// The indices and formulas match `tpms_field::Preset`; the render crate keeps its
/// own copy so the dependency graph (guide section 10) does not gain an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PreviewPreset {
    /// Schoen's gyroid.
    Gyroid,
    /// Schwarz P (primitive).
    SchwarzP,
    /// Schwarz D (diamond).
    SchwarzD,
    /// Neovius.
    Neovius,
}

impl PreviewPreset {
    /// Every preset in the order the UI lists them.
    pub const ALL: [Self; 4] = [Self::Gyroid, Self::SchwarzP, Self::SchwarzD, Self::Neovius];

    /// Display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gyroid => "Gyroid",
            Self::SchwarzP => "Schwarz P",
            Self::SchwarzD => "Schwarz D",
            Self::Neovius => "Neovius",
        }
    }

    /// Index passed to the shader.
    pub const fn index(self) -> u32 {
        match self {
            Self::Gyroid => 0,
            Self::SchwarzP => 1,
            Self::SchwarzD => 2,
            Self::Neovius => 3,
        }
    }

    /// Index passed to the shader as a float for the uniform block.
    pub const fn index_f32(self) -> f32 {
        match self {
            Self::Gyroid => 0.0,
            Self::SchwarzP => 1.0,
            Self::SchwarzD => 2.0,
            Self::Neovius => 3.0,
        }
    }

    /// Conservative upper bound on the phase-coordinate gradient norm.
    ///
    /// A step `d / (K * 2*pi/L)` with `K` at least the true bound cannot cross the
    /// sheet, because `|f(p + step) - f(p)| <= |grad_phase f| * (2*pi/L) * step`.
    /// The bounds are analytic maxima with headroom:
    /// gyroid `<= 2*sqrt(3) ~ 3.47`, Schwarz P `<= sqrt(3) ~ 1.73`,
    /// Schwarz D `<= 4*sqrt(3) ~ 6.93`, Neovius `<= 7*sqrt(3) ~ 12.12`.
    pub const fn gradient_bound_phase(self) -> f32 {
        match self {
            Self::Gyroid => 4.5,
            Self::SchwarzP => 2.0,
            Self::SchwarzD => 7.5,
            Self::Neovius => 13.0,
        }
    }
}

/// Orbit camera around the cell centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewCamera {
    /// Azimuth in radians.
    pub yaw: f32,
    /// Elevation in radians, clamped by the UI and the shader.
    pub pitch: f32,
    /// Distance from the cell centre in cell lengths.
    pub distance: f32,
}

impl Default for PreviewCamera {
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.42,
            distance: 2.9,
        }
    }
}

impl PreviewCamera {
    /// Restore the default three-quarter view.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Everything one preview frame needs. Changing any field rewrites the uniform
/// buffer only; the shader and pipeline are never rebuilt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewParams {
    /// Field family drawn.
    pub preset: PreviewPreset,
    /// Level constant `c`: the sheet is `|f - c| = t`.
    pub level: f32,
    /// Half-thickness offset `t` in field units (guide section 22).
    pub thickness_offset: f32,
    /// Cell size `L` in millimetres.
    pub cell_size_mm: f32,
    /// Orbit camera.
    pub camera: PreviewCamera,
    /// Colour pixels by raymarch step count.
    pub debug_steps: bool,
}

impl Default for PreviewParams {
    fn default() -> Self {
        Self {
            preset: PreviewPreset::Gyroid,
            level: 0.0,
            thickness_offset: 0.3,
            cell_size_mm: 10.0,
            camera: PreviewCamera::default(),
            debug_steps: false,
        }
    }
}

/// Vertical field of view in radians.
const FIELD_OF_VIEW: f32 = 0.85;
/// Raymarch step limit.
pub const MAX_STEPS: u32 = 256;
/// [`MAX_STEPS`] in the float form the uniform block stores.
const MAX_STEPS_F32: f32 = 256.0;
/// Step relaxation factor (guide section 22: 0.7 to 0.9).
const RELAXATION: f32 = 0.8;
/// Field residual at which a ray counts as having hit the sheet.
const HIT_EPSILON: f32 = 0.001;
/// Bytes in one uniform block.
pub const UNIFORM_BYTES: usize = 64;

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn write_f32(out: &mut [u8], slot: usize, value: f32) {
    let offset = slot * 4;
    if let Some(target) = out.get_mut(offset..offset + 4) {
        target.copy_from_slice(&value.to_le_bytes());
    }
}

impl PreviewParams {
    /// Pack the uniform block for a viewport of `width_px` by `height_px` pixels.
    pub fn uniform_bytes(&self, width_px: f32, height_px: f32) -> [u8; UNIFORM_BYTES] {
        let defaults = Self::default();
        let cell = finite_or(self.cell_size_mm, defaults.cell_size_mm).clamp(0.001, 1.0e6);
        let aspect = (finite_or(width_px, 1.0) / finite_or(height_px, 1.0).max(1.0)).max(0.001);
        let camera = PreviewCamera {
            yaw: finite_or(self.camera.yaw, defaults.camera.yaw),
            pitch: finite_or(self.camera.pitch, defaults.camera.pitch).clamp(-1.5, 1.5),
            distance: finite_or(self.camera.distance, defaults.camera.distance).clamp(0.2, 64.0),
        };
        let level = finite_or(self.level, defaults.level);
        let offset = finite_or(self.thickness_offset, defaults.thickness_offset).max(0.0);

        let mut out = [0_u8; UNIFORM_BYTES];
        // params
        write_f32(&mut out, 0, level);
        write_f32(&mut out, 1, offset);
        write_f32(&mut out, 2, cell);
        write_f32(&mut out, 3, self.preset.index_f32());
        // camera
        write_f32(&mut out, 4, camera.yaw);
        write_f32(&mut out, 5, camera.pitch);
        write_f32(&mut out, 6, camera.distance);
        write_f32(&mut out, 7, FIELD_OF_VIEW);
        // viewport
        write_f32(&mut out, 8, aspect);
        write_f32(&mut out, 9, if self.debug_steps { 1.0 } else { 0.0 });
        write_f32(&mut out, 10, MAX_STEPS_F32);
        write_f32(&mut out, 11, RELAXATION);
        // bounds
        write_f32(&mut out, 12, self.preset.gradient_bound_phase());
        write_f32(&mut out, 13, HIT_EPSILON);
        write_f32(&mut out, 14, 0.0);
        write_f32(&mut out, 15, 0.0);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_f32(bytes: &[u8; UNIFORM_BYTES], slot: usize) -> f32 {
        let offset = slot * 4;
        let mut raw = [0_u8; 4];
        raw.copy_from_slice(&bytes[offset..offset + 4]);
        f32::from_le_bytes(raw)
    }

    /// CPU mirror of `field_value` in `shader.wgsl`, used only to check the
    /// conservative gradient bounds below against the actual preset fields.
    fn field_value(preset: PreviewPreset, [x, y, z]: [f32; 3]) -> f32 {
        let (sx, cx) = x.sin_cos();
        let (sy, cy) = y.sin_cos();
        let (sz, cz) = z.sin_cos();
        match preset {
            PreviewPreset::Gyroid => sx * cy + sy * cz + sz * cx,
            PreviewPreset::SchwarzP => cx + cy + cz,
            PreviewPreset::SchwarzD => sx * sy * sz + sx * cy * cz + cx * sy * cz + cx * cy * sz,
            PreviewPreset::Neovius => 3.0 * (cx + cy + cz) + 4.0 * cx * cy * cz,
        }
    }

    fn finite_difference_gradient_norm(preset: PreviewPreset, p: [f32; 3]) -> f32 {
        const H: f32 = 1e-3;
        let mut norm_sq = 0.0;
        for axis in 0..3 {
            let mut plus = p;
            let mut minus = p;
            plus[axis] += H;
            minus[axis] -= H;
            let d = (field_value(preset, plus) - field_value(preset, minus)) / (2.0 * H);
            norm_sq += d * d;
        }
        norm_sq.sqrt()
    }

    #[test]
    fn gradient_bounds_stay_above_sampled_field_gradients() {
        // 16^3 interior samples avoid the coordinate axes where some presets'
        // gradients vanish or are flat. The finite-difference norm never exceeds
        // the analytic bound, with margin for the sampling.
        const N: u16 = 16;
        for preset in PreviewPreset::ALL {
            let mut worst = 0.0_f32;
            for ix in 0..N {
                for iy in 0..N {
                    for iz in 0..N {
                        let point = [
                            std::f32::consts::TAU * (f32::from(ix) + 0.5) / f32::from(N),
                            std::f32::consts::TAU * (f32::from(iy) + 0.5) / f32::from(N),
                            std::f32::consts::TAU * (f32::from(iz) + 0.5) / f32::from(N),
                        ];
                        worst = worst.max(finite_difference_gradient_norm(preset, point));
                    }
                }
            }
            let bound = preset.gradient_bound_phase();
            assert!(
                worst <= bound * 0.95,
                "{}: sampled |grad f| = {worst} leaves no margin under bound {bound}",
                preset.name()
            );
        }
    }

    #[test]
    fn defaults_pack_the_gyroid_sheet() {
        let bytes = PreviewParams::default().uniform_bytes(800.0, 600.0);
        assert_eq!(bytes.len(), 64);
        assert!((read_f32(&bytes, 0) - 0.0).abs() < f32::EPSILON, "level");
        assert!((read_f32(&bytes, 1) - 0.3).abs() < 1e-6, "half thickness");
        assert!((read_f32(&bytes, 2) - 10.0).abs() < 1e-6, "cell size");
        assert!((read_f32(&bytes, 3) - 0.0).abs() < f32::EPSILON, "gyroid");
        assert!((read_f32(&bytes, 8) - 800.0 / 600.0).abs() < 1e-6, "aspect");
        assert!(
            (read_f32(&bytes, 9) - 0.0).abs() < f32::EPSILON,
            "debug off"
        );
        assert!(
            (read_f32(&bytes, 12) - 4.5).abs() < f32::EPSILON,
            "gradient bound"
        );
    }

    #[test]
    fn changing_the_level_rewrites_only_the_level_slot() {
        let before = PreviewParams::default().uniform_bytes(640.0, 480.0);
        let after = PreviewParams {
            level: 0.25,
            ..PreviewParams::default()
        }
        .uniform_bytes(640.0, 480.0);
        assert!((read_f32(&after, 0) - 0.25).abs() < f32::EPSILON);
        for slot in 1..16 {
            assert_eq!(
                before[slot * 4..slot * 4 + 4],
                after[slot * 4..slot * 4 + 4],
                "slot {slot} must not change"
            );
        }
    }

    #[test]
    fn preset_indices_and_bounds_are_distinct_and_positive() {
        let mut indices: Vec<u32> = PreviewPreset::ALL.iter().map(|p| p.index()).collect();
        indices.sort_unstable();
        assert_eq!(indices, vec![0, 1, 2, 3]);
        for preset in PreviewPreset::ALL {
            assert!(preset.gradient_bound_phase() >= 1.0, "{}", preset.name());
            let params = PreviewParams {
                preset,
                debug_steps: true,
                ..PreviewParams::default()
            };
            let bytes = params.uniform_bytes(100.0, 100.0);
            assert!((read_f32(&bytes, 3) - preset.index_f32()).abs() < f32::EPSILON);
            assert!((read_f32(&bytes, 9) - 1.0).abs() < f32::EPSILON);
            assert!((read_f32(&bytes, 12) - preset.gradient_bound_phase()).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn non_finite_inputs_fall_back_to_defaults() {
        let params = PreviewParams {
            level: f32::NAN,
            thickness_offset: f32::INFINITY,
            cell_size_mm: f32::NAN,
            camera: PreviewCamera {
                yaw: f32::NAN,
                pitch: f32::INFINITY,
                distance: f32::NAN,
            },
            ..PreviewParams::default()
        };
        let bytes = params.uniform_bytes(f32::NAN, 0.0);
        let defaults = PreviewParams::default();
        assert!((read_f32(&bytes, 0) - defaults.level).abs() < f32::EPSILON);
        assert!((read_f32(&bytes, 1) - defaults.thickness_offset).abs() < f32::EPSILON);
        assert!((read_f32(&bytes, 2) - defaults.cell_size_mm).abs() < f32::EPSILON);
        assert!((read_f32(&bytes, 4) - defaults.camera.yaw).abs() < f32::EPSILON);
        assert!((read_f32(&bytes, 5) - defaults.camera.pitch).abs() < f32::EPSILON);
        assert!((read_f32(&bytes, 6) - defaults.camera.distance).abs() < f32::EPSILON);
        assert!(read_f32(&bytes, 8).is_finite() && read_f32(&bytes, 8) > 0.0);
    }

    #[test]
    fn camera_reset_restores_the_default_view() {
        let mut camera = PreviewCamera {
            yaw: 2.0,
            pitch: -0.5,
            distance: 5.0,
        };
        camera.reset();
        assert_eq!(camera, PreviewCamera::default());
    }
}
