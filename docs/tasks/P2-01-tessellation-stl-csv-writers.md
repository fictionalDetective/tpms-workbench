# P2-01 - B-rep tessellation, binary STL and versioned CSV writers

Guide: 19 v0.1 gate; 20 crate API contracts (`write_stl`, `write_csv`);
29.7 export dialog; 37 U-26; 41.4 STL tolerance
Depends on: P1-17, P1-18, P1-19/P1-20, P1-25
Decisions: [D-039](../decisions/D-039-export-exchange-layer.md) (accepted
2026-12-30), [D-009](../decisions/D-009-export-and-project.md)
**Status: complete (2026-12-31; local gate and docs pass; hosted CI
`52915165893`, docs `52915165865` and live-site byte comparison pass; evidence
rows in `docs/PROGRESS.md`)**

## Goal

Deliver the D-009 STL and CSV writers and the tessellator behind them:
`tpms-brep` turns a validated B-rep into watertight, outward-oriented shell
meshes at a user-visible chordal tolerance; `tpms-step` writes binary STL in
millimetres from that tessellation and deterministic versioned CSV records; and
`tpms-cli` exposes both from its existing physical-cell pipeline without
gaining an external dependency.

This task does not change the STEP writer, the B-rep data model, the existing
CLI STEP output or report fields for STEP-only runs. No `unsafe`, no production
`unwrap`/`expect`/panicking data indexing, no lint silencing, no new external
dependency, and no edits to `docs/guide/*`, `rust-toolchain.toml` or `tol.rs`.

## Acceptance criteria

- `tessellate_brep` validates the B-rep, selects one global power-of-two edge
  subdivision count (2..256) from sampled chordal deviation, reuses each edge
  sample across its faces, triangulates planar caps with inner loops, and
  returns one `ShellMesh` per shell that is checked watertight (every directed
  half-edge once, its reverse once) and outward (positive signed volume).
- Invalid tolerance, failed B-rep validation, unmet tolerance at 256 segments,
  non-mappable loops, untriangulable caps, degenerate triangles and
  non-watertight shells fail with typed `TessError` values.
- Real gyroid and Schwarz P sheet cells tessellate to watertight shells whose
  signed volume agrees with the FreeCAD volume within the 1 percent volume
  gate and whose repeated runs are bit-identical.
- `write_stl` emits 84 + 50  n bytes with a deterministic 80-byte header, a
  little-endian `u32` triangle count, per-facet `f32` normal and vertices, zero
  attribute words and millimetre coordinates; its error cases are typed.
- `write_csv` emits `version,section,scope,metric,value,unit,note` with
  `version = 1`, section filtering in canonical order, fixed `%.9f` numbers,
  RFC 4180 text quoting and a golden file; non-finite numbers and empty fields
  fail typed.
- `tpms-cli --stl <path>` and `--csv <path>` write from the same validated
  B-rep as `--step`, atomically with it, and the report records each requested
  output's size, SHA-256 and tessellation statistics without changing
  STEP-only report output.

## Limits

- Tessellation is sampled chordal deviation, not a proof of a strict
  Hausdorff bound between the B-rep and the mesh.
- STL carries no unit metadata; millimetres are the documented convention.
- Per-cell and per-region CSV rows are part of the record model but the Phase 1
  pipeline exports one uniform cell per run.
- Schwarz D stays blocked at the inherited split limitation.

## Implementation (2026-12-31)

- **Tessellator** - `crates/tpms-brep/src/tessellate.rs` (+ `lib.rs`
  re-exports, `tests/tessellate.rs`): `tessellate_brep(&Brep, &TessOptions)`
  validates the B-rep first (`validate_brep`), samples each B-rep edge once,
  chooses the smallest power-of-two edge subdivision count (2..=256) whose
  sampled chordal deviation across all edges and B-spline faces meets
  `chordal_tolerance_mm` (default `0.01 mm`), reuses the shared edge samples
  for every face on that edge, triangulates planar caps with inner loops by
  hole bridging plus ear clipping and returns one `ShellMesh` per shell. Each
  shell mesh is checked for exact directed half-edge pairing (every half-edge
  once, its reverse once) and positive signed volume. Typed `TessError`
  variants cover invalid tolerance, invalid B-rep, edge/surface evaluation,
  non-finite coordinates, face-loop mapping, planar triangulation, degenerate
  triangles, `ToleranceNotMet` at 256 segments, index overflow and
  non-watertight or non-outward shells. `Tessellation` exposes
  `triangle_count`, `vertex_count`, `shell_count` and `signed_volume_mm3`;
  ordering follows B-rep order and the result is deterministic.
- **Binary STL** - `crates/tpms-step/src/stl.rs`: `write_stl(&Brep,
  &StlOptions) -> Result<StlOutput, StlError>` tessellates the validated B-rep
  and writes the deterministic 80-byte header (`TPMS Workbench binary STL
  (mm)`), little-endian `u32` triangle count, per-facet `f32` normal, three
  `f32` vertices and a zero attribute word: `84 + 50 * n` bytes, millimetres.
  `StlOptions` carries the chordal tolerance (default `0.01 mm`);
  `StlOutput` returns the bytes plus triangle/shell counts, segments per
  edge, tolerance, sampled deviation and signed volume. Typed `StlError`
  covers tolerance, tessellation and triangle-count overflow failures.
- **Versioned CSV** - `crates/tpms-step/src/csv.rs`: `write_csv(&[CsvRecord],
  &CsvOptions) -> Result<String, CsvError>` writes
  `version,section,scope,metric,value,unit,note` with `CSV_VERSION = 1`, LF
  line endings, sections `Parameters`, `Metrics`, `Validation` filtered in
  canonical order, RFC 4180 quoting for commas, quotes and newlines, booleans
  as `true`/`false` and numbers in fixed `%.9f` form with `-0` normalised
  (`format_csv_number`). Non-finite numbers, empty required fields and
  malformed records fail typed. The committed golden fixture
  `tests/golden/exports_v1.csv` pins the header, column order and formatting.
- **CLI exposure** - `crates/tpms-cli`: `--stl <path>` (with
  `--stl-tolerance <mm>`, default 0.01), `--csv <path>` (with
  `--csv-sections parameters,metrics,validation`, default all three). STL and
  CSV are written from the same validated B-rep as `--step`, staged as
  temporary outputs and renamed together with the rest of the run, so a
  failure leaves no partial files. The report carries an additive `export.stl`
  object (bytes, SHA-256, triangle/shell counts, segments per edge, tolerance,
  sampled deviation, signed volume) and `export.csv` object (bytes, SHA-256,
  sections) only when requested; STEP-only report output and exit codes are
  unchanged, and `tpms-cli` gains no external dependency.
- **Records** - D-039 acceptance commit `24ba120`; tessellator `6f4fd87`;
  writers `c5f2217`; CLI exposure `2b19873`; test clippy cleanup `0614ed3`.

## Local evidence (2026-12-31)

### Acceptance

| Criterion | Result | Key evidence |
| --- | --- | --- |
| `tessellate_brep` validates first, picks one global power-of-two count 2..=256 from sampled chordal deviation, reuses edge samples, triangulates planar caps with inner loops, checks watertight/outward shells | **PASS** | `crates/tpms-brep/src/tessellate.rs`; `cube_tessellates_into_a_closed_outward_mesh`, `schwarz_p_sheet_tessellates_watertight_and_outward`, `gyroid_sheet_tessellates_every_shell_watertight`, `a_tighter_tolerance_does_not_increase_the_sampled_deviation` (8 tessellate tests pass) |
| Typed `TessError` for the listed failure cases | **PASS** | `invalid_tolerances_fail_typed`, `tolerance_too_small_fails_typed`, `invalid_brep_is_rejected_before_tessellation`; typed enum incl. `ToleranceNotMet`, `PlanarTriangulation`, `DegenerateTriangle`, `NonWatertight` |
| Real gyroid and Schwarz P sheet cells tessellate watertight, signed volume within the 1 percent gate, bit-identical repeats | **PASS** | Schwarz P CLI mesh `285.407700292 mm^3` vs P1-23 FreeCAD `285.709215157 mm^3` = `0.1055 %`; density checks in `tests/tessellate.rs`; `assert_eq!(tess, tessellate_brep(...))`; gyroid 3 shells all half-edge paired |
| `write_stl` binary layout `84 + 50 n`, deterministic header, mm units, zero attribute words, typed errors | **PASS** | `cube_stl_is_binary_watertight_and_outward`, `cube_stl_bytes_are_deterministic`, `stl_rejects_invalid_tolerance_and_brep`; CLI Schwarz P: `652,884 = 84 + 50 * 13,056` |
| `write_csv` header, version 1, section filter in canonical order, `%.9f`, RFC 4180 quoting, golden file, typed failures | **PASS** | `csv_matches_the_version_1_golden_file` against `tests/golden/exports_v1.csv`, `csv_section_filter_uses_canonical_order`, `csv_number_format_normalises_negative_zero`, `csv_quotes_commas_quotes_and_newlines`, `csv_rejects_non_finite_numbers_and_empty_fields` |
| `tpms-cli --stl/--csv` atomic with STEP, report records sizes/SHA-256/tessellation, STEP-only output unchanged | **PASS** | `schwarz_p_exports_stl_and_csv_and_is_deterministic`, `ap214_formula_with_parameter_reports_binding_and_schema`, `schwarz_d_fails_with_typed_split_error_and_leaves_no_outputs`; real run below |

### Real CLI run (Windows debug build, 2026-12-31)

`cargo run -q -p tpms-cli -- --preset schwarz-p --step target/p201/schwarz-p.step --stl target/p201/schwarz-p.stl --csv target/p201/schwarz-p.csv --stl-tolerance 0.02 --report target/p201/schwarz-p.json`
exited 0 and wrote:

- STEP `478,212` bytes, SHA-256
  `ae506566db75f4ed0a53210de8771692f6ff76d0e1b4e449ee7272411d42433a`
  (unchanged from P1-28; topology V136/E240/F102, 1 shell, genus 2).
- STL `652,884` bytes (`84 + 50 * 13,056` triangles, 1 shell, 8 segments per
  edge, tolerance `0.02 mm`, max sampled deviation `0.014030920 mm`, SHA-256
  `308f0592689fc1c0e2decd2b279a07cdf6fa5da5c9d931fe0e0125c663307b83`,
  signed volume `285.407700292 mm^3`).
- CSV `2,414` bytes, SHA-256
  `f81bd232e9eb152bf7d5aeb101fb5b440e77eb501b8d4a8e3da392bdcb9fdb8c`,
  sections Parameters/Metrics/Validation, header
  `version,section,scope,metric,value,unit,note`.
- Report `2,696` bytes with additive `export.stl` and `export.csv` objects;
  STEP-only export still produces the same report fields.

### Checks

- `cargo test -p tpms-brep` (includes `--test tessellate`: 8 passed, 28.40 s),
  `cargo test -p tpms-step` (golden + exchange tests), `cargo test -p tpms-cli`
  (17 unit + 10 integration tests, 43.53 s) all pass.
- `cargo xtask check --full` on `0614ed3`: **PASS**, 6 stages - fmt; clippy;
  test 475 tests run: 475 passed (4 slow), 0 skipped; spdx 113 files; deny;
  doc. `gate: PASS (6 stages)`.
- `cargo xtask docs`: **PASS**, 171 HTML pages.
- Hosted CI run `52913692331` on implementation commit `0614ed3`: success in
  335 s (`freecad` 80 s; `gate` 331 s, 6 stages). Docs run `52913692017`:
  success in 32 s (build 8 s, deploy 11 s). On the card/PROGRESS commit
  `e6858d2` CI run `52915165893` succeeded in 246 s (`freecad` 72 s; `gate`
  243 s, 6 stages) and Docs run `52915165865` succeeded in 39 s (build 9 s,
  deploy 12 s). Live pages returned HTTP 200 and matched fresh `docs/book`
  byte-for-byte: `/` (52,988 bytes, `d00cc9e4389819e5...`),
  `/tasks/P2-01-tessellation-stl-csv-writers.html` (38,172,
  `71f8cc9ac1235c1f...`), `/tasks/P2-02-project-format-and-pipeline.html`
  (39,784, `89c7f3bf8eb9523b...`), `/tasks/P2-03-app-export-and-project-ui.html`
  (42,945, `df94c9f06e744690...`),
  `/decisions/D-039-export-exchange-layer.html` (37,034,
  `9d3505907f43fa96...`), `/decisions/index.html` (36,972,
  `7d7048193d6bb037...`), `/PROGRESS.html` (170,351,
  `661ba0bbed7206f3...`), `/tasks/P1-28.html` (42,014,
  `4734b67c83cbbe8c...`) and `/searchindex-89a17465.js` (8,085,222,
  `89a1746547c53dbf...`).
- No new external dependency, no `unsafe`, no production
  `unwrap`/`expect`/panicking indexing, no lint silencing; `tpms-cli` stays
  zero-external-dependency (architecture test passes; 13 crates unchanged).

## Delivery evidence

- Implementation commits: `6f4fd87` (tessellator), `c5f2217` (STL/CSV
  writers), `2b19873` (CLI flags), `0614ed3` (test clippy cleanup), all signed
  off and pushed to `main`. Card/PROGRESS commit `e6858d2`
  (`docs(export): record P2-01..P2-03 implementation and local evidence`) adds
  the implementation sections, acceptance tables and ledger rows.
- The `e6858d2` CI/docs runs, durations and live-site hashes are listed under
  Checks above; this evidence follow-up commit's own reruns are recorded in
  the hand-off.
