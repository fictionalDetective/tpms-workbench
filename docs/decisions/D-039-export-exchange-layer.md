# D-039: Export exchange layer - B-rep tessellation, STL/CSV writers, `.tpms` project format and shared engine pipeline

- **Status:** accepted (2026-12-30, under the user's instruction to complete the
  remaining post-Phase-1 export work: app export UI plus STL, CSV and `.tpms`
  writers from D-009, guide 20/29.7/29.8/41.4 and 37 U-12/U-26/U-27)
- **Date:** 2026-12-30
- **Deciders:** project maintainer (delegated to the agent for this task)
- **Guide:** 19 v0.1 gate; 20 v0.1 product-scope contracts; 29.7 export
  dialog; 29.8 project and autosave; 37 U-12, U-25, U-26, U-27; 41.4
  `.tpms` project file
- **Related:** D-009 (STL/CSV/project contract), D-026/D-027 (B-rep and closed
  sheet cells), D-034 (`tpms-cli` zero-external-dependency rule), D-037 (Phase 2
  scope), D-038 (AP242 default), task cards P2-01, P2-02 and P2-03

## Context

D-009 commits to three exports beside STEP: binary STL tessellated from the
**validated B-rep** at a user-visible chordal tolerance and watertight per shell,
deterministic versioned CSV, and a `.tpms` RON project archive with an explicit
version, migration functions, autosave/recovery and a golden-file test per
released version. Guide 41.4 fixes the v1 project layout and its rules; 20
proposes the product-scope type names; 29.7/29.8 fix the export dialog and
autosave behaviour.

Today only STEP exists: `tpms-brep` has no tessellator, `tpms-step` writes STEP
only, `tpms-engine` is an empty shell and `tpms-app` has no project or export
state. The work has to fit the one-way dependency rule (guide 10,
`xtask/tests/architecture.rs`): `tpms-cli` must stay zero-external-dependency
(D-034), `tpms-app` may depend only on `tpms-engine` and `tpms-render`, and
`tpms-engine` may depend on the geometry crates and `tpms-step`.

## Decision

**Put each piece at the lowest layer that can own it without a new external
dependency, and add the shared export pipeline to `tpms-engine`.**

In practice:

1. **Tessellation lives in `tpms-brep`** (`tessellate` module).
   - Public API: `tessellate_brep(&Brep, &TessOptions) -> Result<Tessellation,
     TessError>` with `TessOptions { chordal_tolerance_mm }` (default
     `0.01 mm`, the guide 41.4 STL tolerance), `Tessellation {
     segments_per_edge, max_sampled_deviation_mm, chordal_tolerance_mm, shells }`,
     `ShellMesh { shell, vertices, triangles }` and a typed `TessError`.
   - `validate_brep` runs first. A single global power-of-two edge subdivision
     count (2 to 256) is chosen from sampled chordal deviation of every edge and
     B-spline face; if the tolerance cannot be met at 256 the call fails typed
     (`ToleranceNotMet`), it never silently coarsens.
   - Every B-rep edge is sampled once and reused by the faces that share it, so
     boundary vertices weld bitwise; planar caps with inner loops are
     triangulated by hole bridging plus ear clipping; each shell mesh is checked
     for exact half-edge pairing (watertight, consistently oriented) and
     positive signed volume before it is returned. Faces are never duplicated or
     dropped; a face not in any shell, or a B-spline loop that does not map to
     the surface boundary, fails typed.
   - No `unsafe`, no lint silencing, deterministic ordering (B-rep order).

2. **STL and CSV live in `tpms-step`** (no new dependency; still only
   `tpms-brep`).
   - `write_stl(&Brep, &StlOptions) -> Result<StlOutput, StlError>` writes
     binary STL (80-byte deterministic header naming the writer and millimetres,
     `u32` little-endian triangle count, per triangle the `f32` normal, three
     vertices and zero attribute word) from `tessellate_brep` and returns the
     bytes plus the tessellation statistics. The STL unit is millimetres by
     convention; triangle count must fit `u32`.
   - `write_csv(&[CsvRecord], &CsvOptions) -> Result<String, CsvError>` writes
     `version,section,scope,metric,value,unit,note` with `version = 1`,
     `section` in `Parameters`, `Metrics`, `Validation` (selectable through
     `CsvOptions::sections`, default all three, emitted in canonical section
     order), LF line endings, RFC 4180 quoting for text, booleans as
     `true`/`false` and numbers in fixed `%.9f` form with `-0` normalised;
     non-finite numbers and empty required fields fail typed. Column order and
     float formatting are pinned by a golden test; any change needs a version
     bump and a new golden file.
   - `tpms-cli` keeps zero external dependencies and gains `--stl` (with
     `--stl-tolerance`), `--csv` (with `--csv-sections`) and writes STL and CSV
     from the same validated B-rep as its STEP export, atomically with the rest
     of the pipeline. The CLI report gains the STL and CSV outputs (sizes,
     SHA-256, triangle/shell counts, chordal tolerance and sampled deviation).
     Project archives are an application/engine feature, not a CLI flag.

3. **`.tpms` v1 and the shared pipeline live in `tpms-engine`**.
   - `tpms-engine` adds the already-locked workspace crates `serde` (derive) and
     `ron`; no new external crate is introduced and `tpms-cli` does not depend on
     it. `tpms-app` gains `tpms-engine` as a dependency (already on the
     allow-list) and does not depend on `tpms-step` directly.
   - `project` module: `PROJECT_VERSION = 1`, `Project` with the guide 41.4
     fields (`version`, `mode`, `specimen`, `maps`, `regions`, `export`,
     `last_report`, `backend`) and the 20 product-scope type names
     (`ModelMode`, `ThicknessMode`, `Distribution { Linear, Radial, Smoothstep,
     Formula }`, `ThicknessSpec`, `DensityTarget`, `DistributionMap`,
     `GradedParameter`, `Region`, `RegionGrid`, `Specimen`, `ExportSettings`,
     `LastReport`, `ProjectBackend`). `Formula` stores the formula source string
     (an arena `ExprId` is not portable between sessions). `Region` carries
     family, `RegionGrid { min, max }` cell bounds, parameter values, optional
     target density and thickness target.
   - `load_project(text)` returns `LoadedProject::Editable(Project)` for version
     1, runs registered `migrate_vN_to_vN+1` steps in order for older versions,
     and returns `LoadedProject::NewerVersion { version, document, summary }` for
     a newer version so the caller opens it read-only with a clear message
     instead of failing or silently downgrading. Unknown optional fields are
     captured in a flattened `BTreeMap<String, ron::Value>` and written back on
     save. A committed golden file pins the v1 text; later releases add one
     golden per version. `save_project_file`/`load_project_file` write through a
     sibling temporary file and rename.
   - `pipeline` module runs the existing cursor-preserving geometry path for
     the Gyroid and Schwarz P presets in a physical cell: field → trace → split
     → `assemble_sheet` → thickness sample → `validate_brep` → STEP (AP242
     default, AP214 selectable) → STL → CSV, returning one `ExportReport` with
     topology, fit error, approximate thickness, tessellation volume and
     relative density, file sizes and SHA-256 digests. Schwarz D and Neovius
     stay typed "unsupported" errors in this path until their geometry
     blockers are resolved; no fallback preview mesh is ever exported.
   - Thickness mode: until the P2-00 spike decides true uniform thickness,
     exports accept `ThicknessMode::NominalFieldOffset` only. The target
     physical thickness in millimetres maps to the field offset
     `t = target_mm * pi / L` (unit phase gradient) and the pipeline reports the
     measured min/mean/max wall thickness; `ThicknessMode::TrueUniform` is
     refused with a typed error and labelled "pending P2-00" in the UI, never
     silently downgraded.

4. **The application owns the export dialog and project session**
   (`tpms-app`, module `export_ui`). It keeps the current `Project`, a dirty
   flag, a path, a read-only flag for newer-version files, a recent-project list
   in the settings file (additive, defaulted), a recovery file under the app
   data directory and an autosave timer. File menu: New, Open, Save, Save As,
   Export, recent projects, Quit. The Parameters panel edits the current
   project's specimen (and previews it); the export dialog offers STEP, STL and
   CSV with schema, STL tolerance, CSV sections, thickness mode (nominal field
   offset only, marked pending P2-00), an explicit "preview mesh - not for
   export" label, a `Save project archive (.tpms)` checkbox, a file path and
   Export/Cancel. Export runs the engine pipeline on a worker thread, writes
   the selected file (and `.tpms` when requested) atomically, and shows the
   post-export summary: files and sizes, validity, achieved fit error,
   thickness/density result and elapsed time. Missing or invalid project files
   are reported without discarding the current project; a crash leaves the
   recovery file, which is offered on the next launch with its project and mode
   label and removed after a successful save.

## Consequences

- STL and CSV are reachable from both the library writers and `tpms-cli`; the
  `.tpms` archive and the export dialog are reachable in the application.
- `tpms-cli` stays free of external dependencies; its report format grows
  additively (new optional `stl`/`csv` objects only when requested).
- `Cargo.lock` records `serde`/`ron` edges for `tpms-engine` and `tpms-engine`
  for `tpms-app`; no new external package is downloaded and the architecture
  allow-list is unchanged.
- A tolerance that cannot be met by the tessellator, a non-watertight mesh, a
  non-finite CSV number, a newer-version project file and a `TrueUniform`
  thickness request all fail loudly and typed.
- `docs/guide/*`, `rust-toolchain.toml` and `tol.rs` are untouched.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Tessellate in `tpms-step` or `tpms-app` | Tessellation is geometry; `tpms-brep` is the lowest crate that owns a validated B-rep and has no external dependencies, so both the CLI and the engine reuse it. |
| Use an external mesh/STL crate | D-009 needs a watertight guarantee against the B-rep topology and the dependency policy allows no new external crate without approval; the binary STL layout is 84 bytes plus 50 per triangle. |
| Put `.tpms` parsing in `tpms-app` with `ron`/`serde` | The project format is a contract with migrations and golden files; `tpms-engine` is its natural owner and `tpms-cli` must not inherit the external dependencies. |
| Hand-write a second RON parser for `tpms-cli` | Two implementations of the same file format would drift; project archives are an application feature and the CLI keeps STEP/STL/CSV. |
| Let `tpms-app` call `tpms-step`/`tpms-trace` directly | The architecture test allows the app only `tpms-engine` and `tpms-render`; the shared pipeline belongs in the engine. |
| Map `TrueUniform` to the field offset silently | Guide 18.2 and D-011 require the true/nominal distinction to stay visible; P2-00 has not run, so the mode is refused and labelled. |
| Save `.tpms` with a newer version in place | Guide 41.4 requires newer files to open read-only rather than being silently downgraded or overwritten. |
