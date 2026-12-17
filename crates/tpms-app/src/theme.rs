// SPDX-License-Identifier: Apache-2.0

//! Design tokens (§31) and the egui wiring that applies them.
//!
//! Everything visual the application decides — colour roles, the 4 px spacing grid, the
//! two corner radii, the type scale, the bundled fonts — lives here. Panels ask for a
//! role (`text_secondary`), never for a colour, so switching light/dark or restyling the
//! product is a change to this file and nothing else.
//!
//! The palette is not eyeballed: `tests` computes WCAG contrast for every text and
//! control-boundary pair in both themes and fails below §31's floors.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

/// Storage key for the theme preference.
pub const PREFERENCE_KEY: &str = "theme_preference_v1";

/// Name registered with egui for the bundled UI font.
const UI_FONT: &str = "inter";
/// Name registered with egui for the bundled monospace font.
const MONO_FONT: &str = "jetbrains-mono";

/// Inter, variable weight (OFL-1.1). See `assets/fonts/README.md`.
const UI_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/InterVariable.ttf");
/// `JetBrains Mono` Regular (OFL-1.1).
const MONO_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");

/// The 4 px spacing grid (§31): 4, 8, 12, 16, 24, 32.
pub mod space {
    /// 4 px.
    pub const XS: f32 = 4.0;
    /// 8 px.
    pub const S: f32 = 8.0;
    /// 12 px.
    pub const M: f32 = 12.0;
    /// 16 px.
    pub const L: f32 = 16.0;
    /// 24 px.
    pub const XL: f32 = 24.0;
    /// 32 px.
    pub const XXL: f32 = 32.0;

    /// Every step, for the grid test.
    #[cfg(test)]
    pub const STEPS: [f32; 6] = [XS, S, M, L, XL, XXL];
}

/// Corner radii (§31): 4 px for controls, 8 px for cards and popups.
pub mod radius {
    /// Controls.
    pub const CONTROL: u8 = 4;
    /// Cards and popups.
    pub const CARD: u8 = 8;
}

/// Hairline border width (§31: 1 px borders, not shadows).
pub const BORDER_WIDTH: f32 = 1.0;

/// A spacing token as the integer form egui's margins require.
///
/// The grid is whole pixels by construction (4, 8, 12, 16, 24, 32), so the cast cannot
/// truncate; the grid test asserts the integer and float forms agree.
#[expect(
    clippy::cast_possible_truncation,
    reason = "grid steps are whole pixels"
)]
pub(crate) fn margin(step: f32) -> i8 {
    step as i8
}

/// Type scale at 100 percent (§31): 11, 12, 13, 15, 18, 24 px.
pub mod text {
    /// Captions and hints.
    pub const CAPTION: f32 = 11.0;
    /// Secondary rows and log lines.
    pub const SMALL: f32 = 12.0;
    /// Body text.
    pub const BODY: f32 = 13.0;
    /// Emphasised body text.
    pub const STRONG: f32 = 15.0;
    /// Panel headings.
    pub const HEADING: f32 = 18.0;
    /// Section titles.
    pub const TITLE: f32 = 24.0;

    /// The full scale, for the test that keeps it fixed.
    #[cfg(test)]
    pub const SCALE: [f32; 6] = [CAPTION, SMALL, BODY, STRONG, HEADING, TITLE];
}

/// A complete set of colour roles for one theme.
///
/// Roles, not colours: a panel asks for `text_secondary`, so a palette swap is a change
/// here rather than a search through the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Whether this is the dark set. Used only to pick egui's base visuals.
    pub dark: bool,
    /// Window background, behind the docks.
    pub background: Color32,
    /// Panel background.
    pub surface: Color32,
    /// Raised panel: menus, popups, cards.
    pub surface_raised: Color32,
    /// Decorative 1 px separation. Not a control boundary, so exempt from the 3:1 floor.
    pub border: Color32,
    /// Outline of interactive controls. Must clear 3:1 against every surface.
    pub control_border: Color32,
    /// Primary text.
    pub text_primary: Color32,
    /// Secondary text, labels and hints. Must clear 4.5:1.
    pub text_secondary: Color32,
    /// Accent: primary action and selection.
    pub accent: Color32,
    /// Success state.
    pub success: Color32,
    /// Warning state.
    pub warning: Color32,
    /// Error and danger state.
    pub danger: Color32,
    /// Keyboard focus ring.
    pub focus: Color32,
}

impl Palette {
    /// The dark set. Contrast ratios are asserted in `tests`.
    pub const DARK: Self = Self {
        dark: true,
        background: Color32::from_rgb(0x14, 0x16, 0x1A),
        surface: Color32::from_rgb(0x1B, 0x1F, 0x26),
        surface_raised: Color32::from_rgb(0x25, 0x2A, 0x33),
        border: Color32::from_rgb(0x34, 0x3B, 0x48),
        control_border: Color32::from_rgb(0x6E, 0x7A, 0x8F),
        text_primary: Color32::from_rgb(0xE8, 0xEB, 0xF0),
        text_secondary: Color32::from_rgb(0xA9, 0xB3, 0xC4),
        accent: Color32::from_rgb(0x64, 0xA8, 0xFF),
        success: Color32::from_rgb(0x4E, 0xC9, 0x8A),
        warning: Color32::from_rgb(0xE0, 0xA3, 0x3C),
        danger: Color32::from_rgb(0xFF, 0x7A, 0x70),
        focus: Color32::from_rgb(0x64, 0xA8, 0xFF),
    };

    /// The light set.
    pub const LIGHT: Self = Self {
        dark: false,
        background: Color32::from_rgb(0xF6, 0xF7, 0xF9),
        surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        surface_raised: Color32::from_rgb(0xEE, 0xF1, 0xF5),
        border: Color32::from_rgb(0xD5, 0xDA, 0xE2),
        control_border: Color32::from_rgb(0x7C, 0x85, 0x95),
        text_primary: Color32::from_rgb(0x14, 0x16, 0x1A),
        text_secondary: Color32::from_rgb(0x4C, 0x56, 0x66),
        accent: Color32::from_rgb(0x1B, 0x4F, 0xD8),
        success: Color32::from_rgb(0x14, 0x6C, 0x43),
        warning: Color32::from_rgb(0x8A, 0x5A, 0x00),
        danger: Color32::from_rgb(0xB3, 0x26, 0x1E),
        focus: Color32::from_rgb(0x1B, 0x4F, 0xD8),
    };

    /// The three backgrounds text and borders can sit on.
    #[cfg(test)]
    pub const BACKDROPS: [&'static str; 3] = ["background", "surface", "surface_raised"];

    /// The roles that carry text, with the 4.5:1 floor.
    #[cfg(test)]
    pub fn text_roles(self) -> [(&'static str, Color32); 7] {
        [
            ("text_primary", self.text_primary),
            ("text_secondary", self.text_secondary),
            ("accent", self.accent),
            ("success", self.success),
            ("warning", self.warning),
            ("danger", self.danger),
            ("focus", self.focus),
        ]
    }

    /// The roles that draw boundaries, with the 3:1 floor.
    #[cfg(test)]
    pub fn boundary_roles(self) -> [(&'static str, Color32); 3] {
        [
            ("control_border", self.control_border),
            ("accent", self.accent),
            ("focus", self.focus),
        ]
    }

    /// Look a backdrop up by the name used in [`Self::BACKDROPS`].
    #[cfg(test)]
    fn backdrop(self, name: &str) -> Color32 {
        match name {
            "background" => self.background,
            "surface" => self.surface,
            "surface_raised" => self.surface_raised,
            other => panic!("unknown backdrop {other}"),
        }
    }
}

/// The palette egui resolved for the current frame (dark or light).
pub fn active_palette(ctx: &egui::Context) -> Palette {
    if ctx.theme() == egui::Theme::Dark {
        Palette::DARK
    } else {
        Palette::LIGHT
    }
}

/// Which theme the user wants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preference {
    /// Follow the OS setting.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl Preference {
    /// Menu label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "Follow system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Stable token for storage.
    pub const fn token(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Parse a stored token; anything unknown means "follow the system".
    pub fn from_token(token: &str) -> Self {
        match token {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    /// Map to egui's own preference, which resolves `System` against the OS.
    pub const fn to_egui(self) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        }
    }
}

/// Register the bundled fonts. Call once, at startup.
///
/// The bundled font goes first in each family, with egui's defaults behind it as
/// fallbacks — which is also what keeps emoji working.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        UI_FONT.to_owned(),
        Arc::new(egui::FontData::from_static(UI_FONT_BYTES)),
    );
    fonts.font_data.insert(
        MONO_FONT.to_owned(),
        Arc::new(egui::FontData::from_static(MONO_FONT_BYTES)),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, UI_FONT.to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, MONO_FONT.to_owned());
    ctx.set_fonts(fonts);
}

/// Register both theme styles and apply the preference. Call once, at startup.
///
/// Both styles are installed so that egui can switch between them when the OS theme
/// changes, without the application reapplying anything per frame.
pub fn install(ctx: &egui::Context, preference: Preference) {
    install_fonts(ctx);
    ctx.set_style_of(egui::Theme::Dark, style(Palette::DARK));
    ctx.set_style_of(egui::Theme::Light, style(Palette::LIGHT));
    ctx.set_theme(preference.to_egui());
}

/// Build the complete egui style for one palette.
fn style(palette: Palette) -> egui::Style {
    let mut style = egui::Style::default();
    let mut visuals = if palette.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.dark_mode = palette.dark;
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface_raised;
    visuals.extreme_bg_color = if palette.dark {
        palette.background
    } else {
        palette.surface_raised
    };
    visuals.faint_bg_color = palette.surface;
    visuals.window_stroke = Stroke::new(BORDER_WIDTH, palette.border);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;
    visuals.selection.bg_fill = palette.accent;
    visuals.selection.stroke = Stroke::new(1.0, palette.background);
    visuals.window_corner_radius = CornerRadius::same(radius::CARD);
    visuals.menu_corner_radius = CornerRadius::same(radius::CARD);

    let control = CornerRadius::same(radius::CONTROL);
    let boundary = Stroke::new(BORDER_WIDTH, palette.control_border);

    // Non-interactive surfaces: panel frames and separators.
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(BORDER_WIDTH, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(BORDER_WIDTH, palette.text_secondary);
    visuals.widgets.noninteractive.corner_radius = control;

    // Controls.
    visuals.widgets.inactive.bg_fill = palette.surface_raised;
    visuals.widgets.inactive.weak_bg_fill = palette.surface_raised;
    visuals.widgets.inactive.bg_stroke = boundary;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_primary);
    visuals.widgets.inactive.corner_radius = control;

    visuals.widgets.hovered.bg_fill = palette.surface_raised;
    visuals.widgets.hovered.weak_bg_fill = palette.surface_raised;
    visuals.widgets.hovered.bg_stroke = Stroke::new(BORDER_WIDTH, palette.focus);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text_primary);
    visuals.widgets.hovered.corner_radius = control;

    visuals.widgets.active.bg_fill = palette.surface_raised;
    visuals.widgets.active.weak_bg_fill = palette.surface_raised;
    visuals.widgets.active.bg_stroke = Stroke::new(BORDER_WIDTH, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, palette.text_primary);
    visuals.widgets.active.corner_radius = control;

    visuals.widgets.open.bg_fill = palette.surface_raised;
    visuals.widgets.open.weak_bg_fill = palette.surface_raised;
    visuals.widgets.open.bg_stroke = boundary;
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, palette.text_primary);
    visuals.widgets.open.corner_radius = control;

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(space::S, space::XS);
    style.spacing.button_padding = egui::vec2(space::S, space::XS);
    style.spacing.window_margin = egui::Margin::same(margin(space::M));
    style.spacing.menu_margin = egui::Margin::same(margin(space::XS));
    style.spacing.menu_spacing = space::XS;
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(text::CAPTION, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(text::BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(text::BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Heading,
            FontId::new(text::HEADING, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(text::SMALL, FontFamily::Monospace),
        ),
    ]
    .into();
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(value: u8) -> f32 {
        let c = f32::from(value) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(color: Color32) -> f32 {
        let [r, g, b, _] = color.to_array();
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    /// WCAG 2.x contrast ratio: (L1 + 0.05) / (L2 + 0.05).
    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn text_and_boundaries_meet_the_contrast_floors() {
        for palette in [Palette::DARK, Palette::LIGHT] {
            let name = if palette.dark { "dark" } else { "light" };
            for (role, color) in palette.text_roles() {
                for backdrop in Palette::BACKDROPS {
                    let ratio = contrast(color, palette.backdrop(backdrop));
                    assert!(
                        ratio >= 4.5,
                        "{name}: text role {role} on {backdrop} is {ratio:.2}, floor 4.5"
                    );
                }
            }
            for (role, color) in palette.boundary_roles() {
                for backdrop in Palette::BACKDROPS {
                    let ratio = contrast(color, palette.backdrop(backdrop));
                    assert!(
                        ratio >= 3.0,
                        "{name}: boundary role {role} on {backdrop} is {ratio:.2}, floor 3.0"
                    );
                }
            }
        }
    }

    #[test]
    fn spacing_stays_on_the_four_pixel_grid() {
        for step in space::STEPS {
            assert!(step > 0.0, "spacing steps are positive");
            assert!(
                (step % space::XS).abs() < f32::EPSILON,
                "{step} is not a multiple of {}",
                space::XS
            );
            // The margin helper casts to i8 for egui's margins; that must be lossless.
            assert!(
                (f32::from(margin(step)) - step).abs() < f32::EPSILON,
                "{step} does not survive the integer margin form"
            );
        }
    }

    #[test]
    fn the_type_scale_is_fixed_and_ordered() {
        assert_eq!(text::SCALE, [11.0, 12.0, 13.0, 15.0, 18.0, 24.0]);
        assert!(
            text::SCALE.windows(2).all(|pair| pair[0] < pair[1]),
            "the scale must increase"
        );
    }

    #[test]
    fn radii_are_the_two_declared_values() {
        assert_eq!(radius::CONTROL, 4);
        assert_eq!(radius::CARD, 8);
    }

    #[test]
    fn preference_round_trips_through_its_token() {
        for preference in [Preference::System, Preference::Light, Preference::Dark] {
            assert_eq!(
                Preference::from_token(preference.token()),
                preference,
                "{preference:?}"
            );
        }
        assert_eq!(Preference::from_token("nonsense"), Preference::System);
        assert_eq!(Preference::from_token(""), Preference::System);
    }

    #[test]
    fn the_bundled_fonts_are_real_sfnt_files() {
        for (name, bytes) in [
            ("Inter", UI_FONT_BYTES),
            ("JetBrains Mono", MONO_FONT_BYTES),
        ] {
            assert!(bytes.len() > 100_000, "{name} looks truncated");
            let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            assert!(
                magic == 0x0001_0000 || magic == 0x4F54_544F,
                "{name} is not a TrueType/OpenType file: {magic:#010x}"
            );
        }
    }

    #[test]
    fn styles_carry_the_role_colours() {
        for palette in [Palette::DARK, Palette::LIGHT] {
            let style = style(palette);
            assert_eq!(style.visuals.panel_fill, palette.background);
            assert_eq!(style.visuals.window_fill, palette.surface_raised);
            assert_eq!(style.visuals.selection.bg_fill, palette.accent);
            assert_eq!(
                style.visuals.widgets.inactive.bg_stroke.color,
                palette.control_border
            );
            assert_eq!(style.text_styles[&TextStyle::Body].size, text::BODY);
        }
    }

    /// Run one pass with the OS reporting `os` and return the resolved theme and window
    /// background. This is the whole OS-following path: `install` registers both styles
    /// and sets `System`, and egui itself picks between them from the reported theme.
    fn resolve(preference: Preference, os: Option<egui::Theme>) -> (egui::Theme, Color32) {
        let ctx = egui::Context::default();
        install(&ctx, preference);
        let input = egui::RawInput {
            system_theme: os,
            ..Default::default()
        };
        let mut seen = None;
        let mut output = ctx.run_pass(input, |ctx| {
            seen = Some((ctx.theme(), ctx.global_style().visuals.panel_fill));
        });
        // Nobody is painting in a unit test; tell epaint the texture uploads are handled.
        output.textures_delta.clear();
        seen.expect("the pass ran")
    }

    #[test]
    fn system_preference_follows_the_reported_os_theme() {
        for (os, expected, background) in [
            (
                egui::Theme::Dark,
                egui::Theme::Dark,
                Palette::DARK.background,
            ),
            (
                egui::Theme::Light,
                egui::Theme::Light,
                Palette::LIGHT.background,
            ),
        ] {
            assert_eq!(
                resolve(Preference::System, Some(os)),
                (expected, background),
                "OS reported {os:?}"
            );
        }
    }

    #[test]
    fn an_explicit_preference_overrides_the_os_theme() {
        assert_eq!(
            resolve(Preference::Dark, Some(egui::Theme::Light)),
            (egui::Theme::Dark, Palette::DARK.background)
        );
        assert_eq!(
            resolve(Preference::Light, Some(egui::Theme::Dark)),
            (egui::Theme::Light, Palette::LIGHT.background)
        );
    }

    #[test]
    fn an_unreported_os_theme_falls_back_to_dark() {
        assert_eq!(
            resolve(Preference::System, None),
            (egui::Theme::Dark, Palette::DARK.background)
        );
    }
}
