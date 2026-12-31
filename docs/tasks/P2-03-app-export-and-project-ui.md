# P2-03 - Application export dialog and project session

Guide: 29.7 export dialog; 29.8 project and autosave; 37 U-12, U-25
(nominal badge only), U-26, U-27
Depends on: P2-02, P1-26
Decisions: [D-039](../decisions/D-039-export-exchange-layer.md) (accepted
2026-12-30), [D-035](../decisions/D-035-raymarch-preview.md)
**Status: complete (2026-12-31; local gate, docs and `--smoke-test` pass;
hosted CI `52915165893`, docs `52915165865` and live-site byte comparison pass;
evidence rows in `docs/PROGRESS.md`)**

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

## Implementation (2026-12-31)

- **Module `export_ui`** (`crates/tpms-app/src/export_ui.rs`): the whole
  project-session and export UI layer.
  - `ProjectSession { project, path, dirty, read_only }` with `new`,
    `load`, `note_edit`, `open` (`load_project_file`; `OpenOutcome::Editable`
    or `ReadOnly(summary)`; errors leave the current session untouched),
    `save` and `save_as` (refuses read-only with a message naming the newer
    version, adds `.tpms` when no extension, calls `save_project_file`),
    `display_name` and `status_text`. `default_project()` is a uniform Gyroid
    cell (`10 mm`, one cell, level 0, target `1.0 mm +/- 0.05 mm`,
    `NominalFieldOffset`, fit `1e-3`/degree 3, default export settings).
  - Preview mapping: `preview_preset`/`family_from_preview`,
    `thickness_offset(target_mm, cell_size_mm) = target_mm * pi / L` and
    `sync_preview(specimen, &mut PreviewParams)` (preset, level, cell size,
    half-thickness offset; camera and debug flag preserved). `tpms-engine`
    re-exports `tpms_field::Preset` so the app names families without a new
    crate edge.
  - Validation and paths: `preflight_export` refuses an empty path,
    `TrueUniform` (message names P2-00), Schwarz D, Neovius, non-Uniform
    modes, cell counts other than `[1, 1, 1]` and non-cubic cell sizes;
    `validate_export` checks read-only first and adds the format extension;
    `swap_extension_on_format_change`, `archive_path_for`,
    `default_export_path`, `default_project_path`, `set_csv_section` and
    `PathPrompt { kind: Open | SaveAs, path, error }`.
  - Worker and atomic output: `ExportUi::start_export` validates, clones the
    project into a `tpms-export` thread that calls `tpms_engine::run_export`,
    selects STEP/STL/CSV bytes, builds `LastReport` (fit, thickness,
    density, compound validity) and serialises the optional `.tpms` archive
    with `last_report` set. `write_files_atomically` writes every target to a
    sibling `.<name>.<pid>.<serial>.tmp` (creating parent directories), then
    renames all; any staging or rename failure removes temporaries and
    already-renamed outputs so no partial export is left. `ExportUi::poll`
    receives the outcome, clears `running`, stores the summary or error, and
    reports a disconnected worker. The frame loop repaints every `100 ms`
    while running so the window stays responsive.
  - Dialog `window`: explicit warning `Preview mesh - not for export` with the
    explanation that the raymarched viewport is preview only; read-only
    summary; Format combo STEP/STL/CSV (swaps a matching old extension);
    file-path field; Schema AP242/AP214; Units mm; Scope `One cell` selected
    and `Full domain (pending multi-cell builder)` disabled; instancing
    checkbox disabled; STL chordal tolerance; CSV section checkboxes kept in
    canonical order; thickness radio `Nominal field offset` selected and
    `True uniform (pending P2-00)` disabled with a warning and a
    `Use nominal field offset` button when a loaded project requests
    `TrueUniform`; Rust topology check shown checked and disabled ("always
    on"); FreeCAD check shown disabled ("unavailable in-app");
    `Save project archive (.tpms)` checkbox; Cancel and Export buttons;
    spinner while running; error label; post-export summary. Edits to export
    settings or thickness mode mark the session dirty.
  - `summary_lines`: written files with sizes, archive, validity (Rust
    topology check passed, V/E/F, shells, genus, single solid, watertight
    tessellation shell count), fit max error against `1e-3 * L` with met/not
    met, thickness min/mean/max against the target with valid samples,
    tessellation triangles/volume/relative density/sampled deviation and
    elapsed ms.
  - `parameters_ui(session, preview, ui)`: reads/writes the project specimen
    (family over `Preset::ALL`, level slider -1.5..=1.8, cell size 1..=200 mm
    setting all three axes, thickness target 0.05..=10 mm, tolerance 0..=2 mm,
    fit tolerance 1e-4..=0.05 relative to `L`, degree 1..=5), shows the
    nominal thickness badge with "True uniform pending P2-00", offers the
    nominal switch when a loaded project is `TrueUniform`, marks the session
    dirty on change, calls `sync_preview`, keeps the debug-step checkbox and
    Reset camera button, and ends with "Preview only - the raymarched view is
    never exported". A read-only session shows a read-only notice instead of
    editable controls.
  - Recents and recovery: `RecentEntry` is added to `Settings` as an
    additive, defaulted `recent_projects` list (old settings files load with
    an empty list; partial entries default their missing fields);
    `remember_recent` dedupes by path, inserts newest first and caps at 8;
    `recent_label` shows file name, mode, specimen summary and a UTC time
    formatted without a date crate (`format_unix_utc`). Recovery lives under
    the application data directory as `recovery.tpms` plus a
    `recovery.meta.json` sidecar (`source_path`); `write_recovery_to`,
    `read_recovery_from` (invalid or newer recovery files are ignored),
    `remove_recovery_from` and the default-dir wrappers are unit-tested;
    `Autosave` fires every 30 s only while dirty and not read-only and resets
    on new/open/save/completed export/recovery.
- **Application integration** (`app.rs`): `Workbench` owns the session,
  `ExportUi`, `Autosave`, `recovery_offer`, `recents`, `path_prompt` and
  `notice`. File menu: `New`, `Open...`, `Save` (disabled without a path or
  when read-only), `Save As...` (disabled when read-only), `Export...`,
  `Recent projects` submenu and `Quit`; New/Open/Save/Save As/recents are
  disabled while a worker export runs. The Open/Save As path prompt accepts
  typed paths (Enter or button), keeps the dialog open with the error on
  failure, and leaves the session intact. New/Open recovery removal and
  autosave reset, post-save recent refresh, the startup recovery offer with
  Recover/Discard and the one-line notice window are wired. The status bar
  appends the project name with `(modified)` or `(read-only, version N)`.
  `save()` persists `recent_projects` alongside theme, renderer and dock.
- **Dock and preview** (`dock.rs`, `preview.rs`): `DockTabs` carries the
  session; the Parameters tab calls `export_ui::parameters_ui`; the old
  preview-only `PreviewUi::parameters_ui` is removed.
- **Dependency edge** - `tpms-app` adds only `tpms-engine` (already on the
  architecture allow-list); `Cargo.lock` gains that one workspace edge.
- **Records** - D-039 acceptance `24ba120`; implementation `e4ec36e`.

## Local evidence (2026-12-31)

### Acceptance

| Criterion | Result | Key evidence |
| --- | --- | --- |
| Parameters panel edits the project specimen and the preview follows; preview labelled preview-only and never offered for export | **PASS** | `export_ui::parameters_ui` + `sync_preview`; `specimen_maps_to_preview_with_nominal_offset_formula` (`1.5 * pi / 20` offset, camera/debug preserved) and `preview_family_mapping_is_a_bijection`; captions "Preview only..." and "Preview mesh - not for export" |
| Export window controls and disabled states as listed | **PASS** | `ExportUi::{window, body, format_and_path_ui, options_ui, actions_ui}`; TrueUniform disabled and labelled pending P2-00, Rust check always on, FreeCAD unavailable, archive checkbox, path field |
| Export refuses empty path/read-only with visible message; worker leaves UI responsive; failure writes nothing partial | **PASS** | `preflight_and_validation_refuse_empty_read_only_and_true_uniform`, `export_dialog_refuses_before_spawning_a_worker`, `worker_thread_exports_schwarz_p_step_and_archive` (Schwarz P STEP + `.tpms`, ~6 s in debug), `failed_worker_reports_the_typed_error_and_writes_nothing`, `atomic_multi_file_write_writes_all_and_leaves_no_temps`, `atomic_write_failure_leaves_no_partial_output`; 100 ms repaint while running |
| Post-export summary shows files/sizes, validity, fit vs `1e-3 * L`, thickness min/mean/max, tessellation volume/density, elapsed | **PASS** | `summary_lines_show_files_validity_fit_thickness_density_and_time` asserts each line, including `1e-3 * L = 0.010000000 mm (met)`, `min 0.580000 mm, mean 0.790000 mm, max 1.020000 mm`, `volume 178.899000 mm^3`, `relative density 0.178899000` and `Elapsed: 1234.5 ms` |
| File menu New/Open/Save/Save As/Export/recent/Quit, path dialogs with clear errors; missing/invalid files keep the project | **PASS** | `Workbench::file_menu`, `path_prompt_window`, `open_recent_path`, `save_current`; `session_save_and_open_keep_the_project_on_failure` (missing and broken files keep project/path; Save As adds `.tpms`) |
| Autosave writes recovery while dirty; recovery offer labelled; saving removes it | **PASS** | `autosave_fires_only_for_dirty_writes_after_the_interval`, `recovery_round_trips_with_project_mode_label_and_is_removable` (`lattice - Gradient - Schwarz P ...`), `invalid_or_newer_recovery_files_are_not_offered`; `Workbench::recovery_window` Recover/Discard; `after_save`/`new_project`/successful open remove recovery |
| Newer-version `.tpms` opens read-only and Save/Export refuse to overwrite it | **PASS** | `session_save_and_open_keep_the_project_on_failure` opens version 9 read-only, Save and Save As fail; `validate_export` refuses read-only with version; `validate_export`/menu disable Save/Save As; Parameters shows the read-only notice; `ProjectSession::open(NewerVersion)` keeps the previous project and reports the version summary |
| Pure helpers unit-tested; `--smoke-test` still passes | **PASS** | 23 new `export_ui` tests + settings recents tests; `cargo test -p tpms-app`: 101 passed; `cargo run -p tpms-app -- --smoke-test` exit 0 (frames 1 and 2 rendered, wgpu adapter present, closed cleanly) |
| Settings recents are additive and read-only safe | **PASS** | `older_files_without_recent_projects_gain_an_empty_list` (old file -> empty list; partial entry defaults), `settings_survive_a_round_trip_through_the_file`; `recent_entries_are_deduplicated_newest_first_and_capped` (cap 8), `unix_timestamps_format_as_utc_without_a_date_crate` (`1970-01-01 00:00:00 UTC`, `2000-02-29 00:00:00 UTC`, `2023-11-14 22:13:20 UTC`) |

### Checks

- `cargo clippy -p tpms-app --all-targets -- -D warnings`, `cargo fmt -p
  tpms-app -- --check`, `cargo test -p tpms-app`: clean, 101 passed (6.38 s,
  including the real Schwarz P worker export and archive).
- `cargo test -p xtask --test architecture`: 6 passed; `tpms-app` depends only
  on `tpms-engine` and `tpms-render`; 13 crates.
- `cargo run -p tpms-app -- --smoke-test`: exit 0 on the local NVIDIA GeForce
  MX250 (DX12) adapter; `smoke test: frame 1/2 rendered (wgpu adapter present:
  true)`, `smoke test passed`.
- `cargo xtask check --full` on `0614ed3`: **PASS**, 6 stages - fmt; clippy;
  test 475 tests run: 475 passed (4 slow), 0 skipped; spdx 113 files; deny;
  doc. `gate: PASS (6 stages)`.
- `cargo xtask docs`: **PASS**, 171 HTML pages.
- Hosted CI run `52913692331` on implementation commit `0614ed3`: success in
  335 s (`freecad` 80 s; `gate` 331 s, 6 stages). Docs run `52913692017`:
  success in 32 s (build 8 s, deploy 11 s). On card/PROGRESS commit `e6858d2`
  CI run `52915165893` succeeded in 246 s (`freecad` 72 s; `gate` 243 s,
  6 stages) and Docs run `52915165865` succeeded in 39 s (build 9 s, deploy
  12 s). Live pages returned HTTP 200 and matched fresh `docs/book`
  byte-for-byte for `/` (52,988 bytes, `d00cc9e4389819e5...`), the three P2
  task pages, D-039, the decision index, `/PROGRESS.html` (170,351,
  `661ba0bbed7206f3...`), `/tasks/P1-28.html` and `/searchindex-89a17465.js`
  (8,085,222, `89a1746547c53dbf...`); full sizes/hashes are on the P2-01 card
  and in `docs/PROGRESS.md`.
- No `unsafe`, no production `unwrap`/`expect`/panicking indexing, no lint
  silencing, no new external dependency; `docs/guide/*`,
  `rust-toolchain.toml` and `tol.rs` untouched.

## Limits observed during delivery

- Automated tests cover the pure logic, the real worker export and the
  settings/recovery files; egui widget layout is compiled and painted by the
  two-frame smoke run but has no synthetic click-through test.
- The thickness controls and badge show the nominal mode only; choosing true
  uniform waits for the P2-00 spike, and a loaded `TrueUniform` project is
  refused with a visible message.
- File paths are typed into the dialogs (no native file-dialog crate); an
  export path whose parent directory does not exist is created by the worker,
  while CLI outputs still require an existing directory.

## Delivery evidence

- Implementation commit `e4ec36e` (`feat(app): add project session, export
  dialog and recovery UI (D-039)`), signed off and pushed to `main`;
  `0614ed3` carries the engine test clippy cleanup. Card/PROGRESS commit
  `e6858d2` adds this card's acceptance table and the ledger rows; this
  evidence follow-up commit's reruns are recorded in the hand-off.
