## 31. Visual design system

Define these as code (a single `theme` module in the UI kit crate) before any panel is built, so the look stays consistent.

- **Colour roles, not colours:** background, surface, surface-raised, border, text-primary, text-secondary, accent, success, warning, danger, focus. Two complete sets (light and dark) that follow the system setting, with a manual override. Accent colour used sparingly, for the primary action and selection.

- **Contrast:** text at least 4.5:1 against its background and key UI boundaries at least 3:1, checked by an automated test over the token pairs.

- **Typography:** one bundled UI sans-serif and one monospace for formulas and logs, both under licenses compatible with redistribution (check each font’s license and add it to `NOTICE` ). A fixed scale (for example 11, 12, 13, 15, 18, and 24 px at 100 percent) with tabular figures for numbers so columns align.

- **Spacing and shape:** a 4 px base grid (4, 8, 12, 16, 24, 32), consistent corner radii (for example 4 px for controls and 8 px for cards and popups), and thin 1 px borders over heavy shadows.

- **Icons:** one consistent open-source icon set exported as SVG (check the license, for example MIT or ISC sets, and keep attribution in `NOTICE` ), rendered at 16 and 20 px, always paired with tooltips.

- **Motion:** short transitions (120 to 200 ms, ease-out) for panel changes and tier crossfades; no motion that blocks input; a “reduce motion” setting that follows the OS preference.

- **Viewport look:** a calm neutral gradient background, a matcap or soft three-light material for the surface so form reads clearly, subtle ground grid, and a **perceptually uniform, colour-blind-safe colour map** for error and thickness heatmaps (a viridisstyle map), with a legend always visible when a heatmap is on.

- **Density modes:** Comfortable and Compact, which change padding and row heights but not font sizes.
