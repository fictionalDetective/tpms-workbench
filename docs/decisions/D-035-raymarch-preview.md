# D-035: Raymarched implicit preview in `tpms-render` via an egui-wgpu callback

- **Status:** accepted (2026-12-29, under the user's instruction to complete
  the deferred Phase 1 items in order)
- **Date:** 2026-12-29
- **Deciders:** project maintainer
- **Guide:** 22 GPU design; 18.8 P1-26
- **Related:** D-012, D-031, D-034, P0-11, P0-13, P0-16, P1-26, P1-27, P1-28

## Context

P1-26 asks for a minimal wgpu window with a raymarched implicit preview. Its
done criterion is that the gyroid renders interactively and changing `c`
updates in real time. The desktop shell from P0-11 to P0-16 already owns the
eframe window, menus, dock layout, theme and adapter selection (`--cpu-only`
falls back to a software adapter), and `tpms-render` was an empty scaffold.

Guide 22 fixes the preview approach: the field is not a distance field, so
the march step is `max(min_step, (|f - c| - t) / K)` with a conservative
bound `K` on `|grad f|`, a relaxation factor around 0.7 to 0.9 and analytic
gradient normals; phase is computed from a cell-local coordinate so f32
precision does not degrade far from the origin; a parameter change updates a
uniform only, with no shader recompilation; and a debug mode colours pixels
by step count to expose slow regions.

## Decision

Implement the preview in `tpms-render` as a single egui-wgpu paint callback on
top of the already-locked `eframe` 0.38.1 (`egui_wgpu`, `wgpu` 30) and
`pollster` 1.0.3. `tpms-app` gains a path dependency on `tpms-render`, an edge
the architecture test already allowed. No new external crate is added to the
workspace.

In practice:

- **Installation** - `tpms_render::install(&RenderState)` runs once at app
  startup inside a wgpu validation error scope. It builds one
  `PreviewResources` (render pipeline, bind group, 64-byte uniform buffer) and
  inserts it into `Renderer::callback_resources`. A shader or pipeline
  validation error is returned as `PreviewInitError` and shown in the Viewport
  tab; nothing panics.
- **Uniform-only updates** - `PreviewParams` (preset, level `c`,
  half-thickness `t` in field units, cell size `L` in millimetres, orbit
  camera, debug flag) packs into four `vec4<f32>` values by hand, little
  endian, with non-finite inputs falling back to defaults. The callback's
  `prepare` writes the 64 bytes with `queue.write_buffer`; the pipeline and
  shader are never rebuilt on a slider or camera change.
- **Shader** - a fullscreen triangle (`vs_main`) and one fragment shader
  (`fs_main`) raymarch one cell centred on the origin. Phase coordinates are
  `TAU * fract(p / L + 0.5)`; the sheet is `|f - level| - offset = 0`; the
  step is `max(0.00025 * L, (d / (K_phase * TAU / L)) * 0.8)` with a 256-step
  limit and hit epsilon `1e-3` field units. `K_phase` is conservative per
  preset: 4.5 gyroid, 2.0 Schwarz P, 7.5 Schwarz D, 13.0 Neovius (analytic
  maxima with headroom, sampled in the unit tests). Normals come from the
  analytic gradient, flipped to face the ray. The debug mode maps the step
  count to a blue-to-orange ramp.
- **Presets** - gyroid, Schwarz P, Schwarz D and Neovius, matching the
  `tpms_field::Preset` formulas in phase coordinates (D-012) via a local copy
  so the dependency graph does not gain an edge. The warm/cool base colour
  ramps with `c`. The level slider is fixed at -1.5 to 1.8; preset-specific
  level ranges are a Phase 2 UI refinement.
- **App UI** - `PreviewUi` in `tpms-app/src/preview.rs` owns the parameters,
  install error and a smoothed frame interval. `DockTabs<'a>` renders the
  Parameters tab (preset buttons, `c` and `t` sliders, cell size, debug
  checkbox, reset camera) and the Viewport tab (callback + HUD chips for frame
  time, parameter summary and gesture hints; drag orbits with pitch clamped,
  scroll zooms between 1.35 and 8 cell lengths, double-click or the button
  resets the camera). Jobs and Log remain placeholders. The status line reads
  `TPMS Workbench - Phase 1 preview - ready`.

Not part of this decision: generating WGSL from an arbitrary expression AST,
caching pipelines by AST hash, GPU compute (tier 2) and timestamp queries.
The preview covers the four built-in presets; the guide's shader-generation
and graphics-plus-compute conformance items stay open for later work.

## Consequences

- Slider changes and camera moves are cheap uniform updates. The preview runs
  on the real GPU and on the WARP software adapter (`--cpu-only`), and the
  existing `--smoke-test` exercises pipeline installation on both.
- `tpms-render` becomes a real library crate with a small public API
  (`install`, `paint_callback`, `PreviewParams`, `PreviewCamera`,
  `PreviewPreset`, `PreviewInitError`). Its dependency edges are `eframe` and
  `pollster` only, both already in the workspace lockfile.
- The preview is verified locally by `--smoke-test`, unit tests on uniform
  packing and gradient bounds, and committed screenshots of the running app
  (gyroid at `c = 0` and `c = 1.25`, orbit, Schwarz D debug step colouring)
  under `docs/preview/`. Hosted CI runs no windowed app, so CI does not
  compile or execute the shader.
- A formula editor that regenerates WGSL per AST, pipeline caching and GPU
  compute would extend this callback rather than replace it: the uniform
  contract and `PreviewResources` split are the extension points.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Custom `winit` + `wgpu` window loop in `tpms-render` | Duplicates the eframe/egui-wgpu integration the shell already owns (P0-11, P0-16) and breaks dock-tab composition and theming. |
| Generate WGSL from the expression arena in P1-26 | Adds AST-to-WGSL codegen, an AST-hash pipeline cache and debounced background compilation; none is needed for the P1-26 done criterion, and the app has no formula entry yet. |
| Rebuild the pipeline when `c`, `t`, preset or camera changes | Violates guide 22's uniform-only parameter update and would stall sliders. |
| Add `bytemuck` for uniform packing | Adds an external dependency for 64 bytes of little-endian floats; manual packing is tested slot by slot. |
| Render with a CPU reference rasteriser first | Does not satisfy the wgpu raymarch requirement and would be thrown away; the WARP software adapter already covers GPU-less fallback. |
