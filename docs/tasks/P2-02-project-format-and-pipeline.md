# P2-02 - `.tpms` v1 project format and shared engine export pipeline

Guide: 19 v0.1 gate (project reopens identical parameters); 20 product-scope
contracts; 29.8 project and autosave; 37 U-27; 41.4 project file
Depends on: P1-25, P2-01, P2-00 (for the true-thickness mode only)
Decisions: [D-039](../decisions/D-039-export-exchange-layer.md) (accepted
2026-12-30), [D-009](../decisions/D-009-export-and-project.md), D-034
**Status: complete (2026-12-31; local gate and docs pass; hosted CI
`52915165893`, docs `52915165865` and live-site byte comparison pass; evidence
rows in `docs/PROGRESS.md`)**

## Goal

Implement the guide 41.4 `.tpms` RON v1 project schema in `tpms-engine` with
explicit versioning, ordered `migrate_vN_to_vN+1` hooks, read-only handling of
newer files, preservation of unknown optional fields, a committed golden v1
file and atomic file writes, and add the shared physical-cell export pipeline
that the application calls for STEP, STL, CSV and project archive output.

`tpms-engine` adds the already-locked workspace crates `serde` and `ron` only;
`tpms-cli` stays zero-external and `tpms-app` gains only the allow-listed
`tpms-engine` edge. No `unsafe`, no production `unwrap`/`expect`/panicking data
indexing, no lint silencing, no new external crate and no edits to
`docs/guide/*`, `rust-toolchain.toml` or `tol.rs`.

## Acceptance criteria

- The v1 structs match guide 41.4 (`version`, `mode`, `specimen`, `maps`,
  `regions`, `export`, `last_report`, `backend`) with the 20 names
  (`ModelMode`, `ThicknessMode`, `Distribution`, `ThicknessSpec`,
  `DensityTarget`, `DistributionMap`, `GradedParameter`, `Region`, `Specimen`).
- A file with `version: 1` round-trips: `load_project(save_project(p)) == p`,
  and a project saved, reloaded and saved again is byte-identical.
- Unknown optional fields survive load and save; a file with a newer version
  returns a read-only `NewerVersion` result with a clear message and is never
  rewritten; malformed RON fails with a typed error.
- The committed golden v1 fixture loads to the expected project and is the
  exact text `save_project` produces for it.
- Migration machinery calls one `migrate_vN_to_vN+1` step per version gap in
  order and refuses gaps it cannot bridge.
- The engine pipeline exports Gyroid and Schwarz P from a project to STEP
  (AP242 default, AP214 selectable), STL and CSV in one run, with typed errors
  for Schwarz D/Neovius, invalid parameters and `TrueUniform` (pending P2-00);
  measured stats and deterministic digests are returned in one report.
- Repeated runs are byte-identical for each output on one platform.

## Limits

- True uniform thickness remains gated by P2-00; only nominal field offset is
  exportable and is labelled as such.
- Gradients, heterogeneous regions and multi-cell specimens are representable
  in the v1 schema but the Phase 1 pipeline exports one uniform cell; the
  engine refuses non-representable pipeline requests typed rather than ignoring
  them.
- Schwarz D and Neovius remain geometry-blocked/unsupported in the pipeline.

## Implementation (2026-12-31)

- **Project format** - `crates/tpms-engine/src/project.rs`, re-exported from
  `tpms-engine` (`lib.rs`): `PROJECT_VERSION = 1`; `Project { version, mode,
  specimen, maps, regions, export, last_report, backend, unknown_fields }` with
  the guide 41.4 fields and the 20 product-scope names: `ModelMode`
  (`Uniform`, `Gradient`, `Heterogeneous`), `ThicknessMode`
  (`NominalFieldOffset`, `TrueUniform`), `Distribution` (`Linear`, `Radial`,
  `Smoothstep`, `Formula { source }`), `ThicknessSpec`, `DensityTarget`,
  `GradedParameter`, `DistributionMap`, `Params`, `RegionGrid`, `Region`,
  `DomainShape` (`Box`), `FitTolerance`, `Specimen`, `ExportSchema`
  (`Ap242`, `Ap214`), `CsvSectionSetting`, `ExportSettings`, `LastReport`,
  `ProjectBackend` (`Auto`, `Cpu`, `Gpu`). RON v1 serialisation is pretty
  printed with LF endings.
- **Load, save and migrations** - `load_project(text)` returns
  `LoadedProject::Editable(Project)` for version 1, applies registered
  `migrate_vN_to_vN+1` steps in order for older versions through
  `load_project_with_registry`, and returns `LoadedProject::NewerVersion
  { version, document, summary }` for newer files without rewriting them.
  `MigrationRegistry::register` refuses gaps, duplicates and bad ranges;
  `migrate_document` runs exactly one step per version gap in order and fails
  typed when a gap cannot be bridged. Unknown optional fields are captured in
  `Project::unknown_fields` (`BTreeMap<String, ron::Value>`, flattened
  serialisation) and written back on save; identifiers that are not valid RON
  field names are rejected on save. Malformed or incomplete RON fails with
  typed `ProjectError`. `save_project_file`/`load_project_file` write through a
  sibling temporary file and rename; I/O errors carry the action and path.
  The committed golden fixture `tests/golden/project_v1.tpms` loads to the
  expected project and equals the exact text `save_project` produces.
- **Shared physical-cell pipeline** - `crates/tpms-engine/src/pipeline.rs`:
  `run_export(&Project) -> Result<ExportBundle, PipelineError>` runs field ->
  trace -> split -> `assemble_sheet` -> thickness sampling ->
  `validate_brep` -> STEP -> STL -> CSV for one uniform Gyroid or Schwarz P
  cell. `ExportBundle { report, step_text, stl_bytes, csv_text }`;
  `ExportReport` carries family/mode/cell/level/thickness inputs, `FitSummary`
  (degree, tolerance, `error_limit_mm = 1e-3 * L`, minus/plus max errors,
  control points, `error_limit_met`), `TopologySummary` (vertices, edges,
  faces, shells, Euler characteristic, genus, per-shell rows, caps, box-edge
  segments, `solid_bodies`, `single_solid`), `ThicknessSummary` (grid side 9,
  face count, valid/skipped samples, min/mean/max mm), `TessellationSummary`
  (triangles, shells, segments per edge, chordal tolerance, sampled deviation,
  signed volume, relative density), STEP/STL/CSV `FileSummary` (bytes,
  SHA-256), CSV sections and elapsed ms. The target wall thickness maps to
  the field offset `t = target_mm * pi / L` under `NominalFieldOffset` and the
  report states the mode and measured thickness.
- **Typed refusals** - `PipelineError` variants: `UnsupportedProjectVersion`,
  `UnsupportedMode`, `UnsupportedFeature`, `UnsupportedBackend`,
  `UnsupportedCells`, `UnsupportedFamily` (Schwarz D/Neovius), `InvalidParameter`
  (names the field, rejects zero/negative/non-finite values), `TrueUniformPending`
  (mentions P2-00), plus typed geometry/writer errors (`Field`, `FieldMapping`,
  `Layout`, `Split`, `Sheet`, `Validation`, `Thickness`, `Step`, `Stl`, `Csv`).
  Gradients, maps, regions, density targets, multi-cell requests and GPU/backend
  requests are refused typed rather than silently ignored; `run_export`
  validates all of this before running geometry.
- **Dependencies** - `tpms-engine` adds only the already-locked workspace crates
  `serde` (derive) and `ron`; `tpms-cli` does not depend on it; no new external
  crate and no architecture allow-list change (13 crates).
- **Records** - D-039 acceptance commit `24ba120`; implementation `0264f2d`;
  test clippy cleanup `0614ed3`.

## Local evidence (2026-12-31)

### Acceptance

| Criterion | Result | Key evidence |
| --- | --- | --- |
| v1 structs match guide 41.4 and the 20 names | **PASS** | `crates/tpms-engine/src/project.rs`; `golden_v1_loads_to_expected_project_and_is_exact_save_output` |
| v1 round-trip and byte-identical resave | **PASS** | `editable_project_round_trips_and_resaves_byte_identically` (12 project tests pass) |
| Unknown fields survive; newer files read-only with message and never rewritten; malformed RON typed | **PASS** | `unknown_optional_fields_survive_load_and_save`, `unknown_field_with_invalid_identifier_is_rejected_on_save`, `malformed_or_incomplete_ron_is_a_typed_error`; engine tests cover the `NewerVersion` branch; app `session_save_and_open_keep_the_project_on_failure` opens a version 9 file read-only and refuses Save/Save As |
| Committed golden v1 fixture loads and is exact save output | **PASS** | `tests/golden/project_v1.tpms`; `golden_v1_loads_to_expected_project_and_is_exact_save_output`, `loading_missing_or_golden_files_is_typed_and_exact` |
| Migrations run one step per gap in order and refuse unbridgeable gaps | **PASS** | `migration_registry_runs_one_step_per_gap_in_order`, `migration_registry_refuses_gaps_duplicates_and_bad_ranges`, `load_applies_registered_migrations_to_v1_and_checks_result` |
| Engine pipeline exports Gyroid and Schwarz P to STEP (AP242 default, AP214 selectable), STL, CSV with typed errors and one report | **PASS** | `schwarz_p_exports_all_outputs_and_repeats_byte_identically`, `gyroid_uniform_nominal_export_reports_shells_and_digests`, `ap214_is_selectable_and_csv_sections_follow_canonical_order`, `modes_maps_regions_density_cells_backend_and_parameters_are_refused_typed`, `invalid_numeric_parameters_name_the_field`, `invalid_cells_are_refused_before_size_or_geometry` (7 pipeline tests pass, 54.14 s debug) |
| Repeated runs byte-identical per output on one platform | **PASS** | First and second `run_export` compared equal for STEP text, STL bytes, CSV text and the report minus elapsed time |

### Measured pipeline runs (Windows debug build, `L = 10 mm`, target 1.0 mm, tolerance 0.05 mm, fit 1e-3/degree 3, STL tolerance 0.02 mm)

| Specimen | Topology | Fit max error vs 0.01 mm | Thickness min / mean / max (mm) | Tessellation | Volume / relative density |
| --- | --- | --- | --- | --- | --- |
| Schwarz P | V136/E240/F102, 1 shell, genus 2, 6 caps, single solid | `0.007706912` met | `0.583115853` / `0.794227055` / `1.046699761` (96 faces, 7,776 valid) | 13,056 triangles, 1 shell, 8 segments, deviation `0.008340778 mm` | `178.899345410 mm^3` / `0.178899345` |
| Gyroid | V292/E516/F222, 3 shells, genus 4, 30 caps, 36 box-edge segments, 3 solid bodies | `0.001730655` met | `0.590451323` / `0.644940608` / `0.724121568` (192 faces, 15,552 valid) | 26,628 triangles, 3 shells, 8 segments, deviation `0.014565269 mm` | `202.868348741 mm^3` / `0.202868349` |

Sizes and SHA-256 on that debug run: Schwarz P STEP `262,126` bytes
`650a00d69cdddf49...`, STL `652,884` bytes
`3f6a86217eed820c...`, CSV `2,868` bytes (`5,782.2 ms`); gyroid STEP
`1,560,099` bytes `d6441fe916536fbd...`, STL `1,331,484` bytes
`fa4dcc71bad2dc23...`, CSV `2,892` bytes (`45,185.2 ms`). The pipeline
STEP is the target-thickness (`t = 0.314159...`) cell, so its bytes and
volume differ from the P1-25/P1-28 default-field-offset CLI cell as expected.

The Schwarz P test asserts the exact topology, thickness sample counts and
tessellation triangle count; the gyroid test asserts the three shells
`(0, genus 4, 210 faces)`, `(1, 0, 6)`, `(2, 0, 6)`, `solid_bodies == 3` and
`single_solid == false`. The gyroid three-solid finding and Schwarz D refusal
remain the Phase 1 carry-overs, reported rather than hidden.

### Checks

- `cargo test -p tpms-engine`: 12 project tests, 7 pipeline tests (54.14 s
  debug) plus the existing fit/refine/reference tests all pass.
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
  byte-for-byte for `/`, the three P2 task pages, D-039, the decision index,
  `/PROGRESS.html`, `/tasks/P1-28.html` and `/searchindex-89a17465.js` (sizes
  and hashes listed on the P2-01 card and in `docs/PROGRESS.md`).
- No `unsafe`, no production `unwrap`/`expect`/panicking indexing, no lint
  silencing, no new external dependency; `docs/guide/*`,
  `rust-toolchain.toml` and `tol.rs` untouched.

## Delivery evidence

- Implementation commit `0264f2d` (`feat(engine): add .tpms v1 project format
  and physical-cell export pipeline (D-039)`), signed off and pushed to `main`
  with the P2-01 commits; card/PROGRESS commit `e6858d2` adds this card's
  acceptance table and the ledger rows, and this evidence follow-up commit's
  reruns are recorded in the hand-off.
- D-039 (`24ba120`) precedes the code; no schema or tolerance changed after
  acceptance.
