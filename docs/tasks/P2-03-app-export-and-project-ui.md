# P2-03 - Application export dialog and project session

Guide: 29.7 export dialog; 29.8 project and autosave; 37 U-12, U-25
(nominal badge only), U-26, U-27
Depends on: P2-02, P1-26
Decisions: [D-039](../decisions/D-039-export-exchange-layer.md) (accepted
2026-12-30), [D-035](../decisions/D-035-raymarch-preview.md)
**Status: in progress (started 2026-12-30)**

## Goal

Give the workbench a real project session and the guide 29.7 export dialog on
top of the `tpms-engine` pipeline: the Parameters panel edits the current
project specimen and drives the live preview; the Export window writes STEP,
STL or CSV (and optionally a `.tpms` archive) through a worker thread and shows
the post-export summary; File menu Save/Open/Save As, autosave recovery,
recent projects and read-only handling of newer-version files follow 29.8.

No `unsafe`, no production `unwrap`/`expect`/panicking data indexing, no lint
silencing, no new external dependency (`tpms-app` adds only the allow-listed
`tpms-engine` edge) and no edits to `docs/guide/*`, `rust-toolchain.toml` or
`tol.rs`.

## Acceptance criteria

- Parameters panel edits the project specimen (family, level, cell size,
  thickness target, tolerance, fit tolerance) and the raymarched preview
  follows; the preview is labelled as preview and never offered for export.
- Export window: format STEP/STL/CSV, schema AP242/AP214, units mm, scope and
  instancing shown with only what the single-cell pipeline supports enabled,
  STL chordal tolerance, CSV section checkboxes, thickness mode with
  `TrueUniform` disabled and labelled pending P2-00, Rust topology validation
  always on, FreeCAD check unavailable, `Save project archive (.tpms)`
  checkbox and file path.
- Export refuses an empty path or read-only project with a visible message; a
  worker-thread export leaves the UI responsive and reports failure without
  writing partial files.
- Post-export summary shows the written files and sizes, validity, achieved fit
  error against `1e-3 * L`, measured thickness min/mean/max, tessellation
  volume/relative density and elapsed time.
- File menu New/Open/Save/Save As/Export/recent/Quit, path dialogs with clear
  error messages; missing or invalid files do not discard the current project.
- Autosave writes a recovery file while the project is dirty; a recovery offer
  with project/mode label appears on the next launch; saving removes it.
- A newer-version `.tpms` opens read-only with a clear message and Save/Export
  refuse to overwrite it.
- Pure helpers (project/preview mapping, validation, summary text, path
  choices, recent entries) have unit tests; `--smoke-test` still passes.

## Limits

- No native file dialog crate is added; file paths are typed into dialog
  fields.
- True uniform thickness and the U-25 thickness badge wiring depend on P2-00;
  only the explicit nominal badge ships here.
- FreeCAD validation from inside the app is not wired; the Rust topology check
  always runs in the pipeline.
