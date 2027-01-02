<div align="center">

# TPMS Workbench

### Engineering CAD for triply periodic minimal surfaces — straight from the field.

**Design it. Validate it. Export it as real CAD.**<br>
Windows-first · Rust · wgpu · deterministic B-rep geometry

[![CI](https://github.com/fictionalDetective/tpms-workbench/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/fictionalDetective/tpms-workbench/actions/workflows/ci.yml)
[![Docs](https://github.com/fictionalDetective/tpms-workbench/actions/workflows/docs.yml/badge.svg?branch=main)](https://fictionaldetective.github.io/tpms-workbench/)
[![Rust](https://img.shields.io/badge/Rust-1.100.1-orange?style=flat-square&logo=rust&logoColor=white)](https://github.com/fictionalDetective/tpms-workbench/blob/main/rust-toolchain.toml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?style=flat-square)](guide/07-first-day-machine-setup.md)
[![Licence](https://img.shields.io/badge/Licence-Apache--2.0-blue?style=flat-square)](https://github.com/fictionalDetective/tpms-workbench/blob/main/LICENSE)

</div>

> **Project status - Phase 1 geometry spike closed with the P1-28 spike report; Phase 2 scope confirmed.**
> The Rust geometry crates take a formula or preset through field evaluation,
> periodic cut-plane layout, n-gon splitting, B-spline fitting and global refinement
> to validated closed sheet-cell B-reps for **gyroid and Schwarz P**. **Schwarz D**
> remains blocked by the inherited P1-09 split limitation. The desktop app
> (`cargo run -p tpms-app`) renders a live raymarched preview of the implicit
> sheet: Gyroid, Schwarz P, Schwarz D and Neovius presets, level `c` and
> half-thickness `t` sliders, cell size, orbit/zoom camera and a step-count debug
> view (P1-26, D-035). Parameter and camera changes rewrite a 64-byte uniform
> buffer only; the shader and pipeline are built once. The **STEP writer**
> (P1-19/P1-20) has a deterministic Part 21
> header with AP242/AP214 schema selection, single-counter entity numbering,
> always-decimal real formatting, a built-in syntax/reference self-check and
> `write_step`, which serializes a validated B-rep as product-structured
> geometry/topology with millimetre/radian/uncertainty geometric context. A
> hand-built synthetic curved-face solid round-trips through FreeCAD 26.3.0 as a
> valid closed solid with volume `1050 mm^3`. P1-21 adds dev-only `insta`
> full-text AP242/AP214 snapshots, an independent-fixture byte-determinism test
> and `INSTA_UPDATE=no` in the test gate. P1-22 adds a committed headless
> FreeCAD 26.3 validation script and a separate Ubuntu CI job that checks the
> current AP242/AP214 exports and self-tests rejection of an invalid solid.
> P1-23 adds real gyroid and Schwarz P sheet cells from the current pipeline,
> an independent 300^3 midpoint volume integral from the preset formulas, and a
> 1 percent FreeCAD volume gate in the same CI job (gyroid 0.0275 percent,
> Schwarz P 0.2370 percent difference locally). P1-24 records the manual
> commercial-CAD interop matrix: SOLIDWORKS Premium 2021 SP5.1 and FreeCAD
> 26.3.0 open the same AP242, AP214, gyroid and Schwarz P files, Import
> Diagnostics reports no faulty faces or gaps with no healing, volumes and
> areas agree within 0.0006 percent and a block Boolean cut succeeds in both.
> The gyroid cell arrives as three valid closed solid bodies in both tools
> (two after the cut), so a single-solid real gyroid specimen remains open
> while Schwarz P and the synthetic curved solid import as one solid. P1-25
> adds `tpms-cli`: formula or preset in, physical `L = 10 mm` cell STEP and a
> deterministic `tpms-cli-report/1` statistics report out, including stage
> timings, fit error against `1e-3 * L`, topology and approximate thickness.
> The physical gyroid export is within 0.028 percent of the independent
> numerical volume and Schwarz P within 0.011 percent; gyroid still exports
> as three closed solids and Schwarz D exits 1 at the inherited split limit.
> P1-27 adds dev-only pinned `criterion` 0.8.2 benchmarks for projection,
> tracing and fitting; measured baselines and the reference hardware are stored
> in [`performance.md`](performance.md) and
> `performance/baseline-windows-i7-10510u.json`, and a nightly workflow fails
> and opens an issue when a mean wall time regresses by more than 10 percent
> (D-036). P1-28 merges the
> [Phase 1 spike report](reports/P1-28-phase-1-spike-report.md), finalises
> [D-004](decisions/D-004-patch-layout.md) and records
> [D-037](decisions/D-037-phase-1-outcome-and-phase-2-scope.md) (Phase 1
> outcome and Phase 2 scope) and
> [D-038](decisions/D-038-step-schema-ap242-default.md) (AP242 default, AP214
> selectable from the interop matrix). Four of the six §18.9 exit criteria
> are met (1, 3, 4 and 6); criterion 2 stays open for gyroid (three closed
> solids) and criterion 5 stays open for Schwarz D (inherited P1-09 split
> failure). D-037 confirms the guide §19 v0.1 scope with those two
> carry-overs, P2-00 first and a fixed benchmark runner as an open action.
> P2-01..P2-03 add the D-039 export exchange layer: a chordal tessellator in
> `tpms-brep` (watertight shells, sampled deviation), binary STL and versioned
> CSV writers in `tpms-step` with a golden CSV fixture, `tpms-cli --stl/--csv`
> written atomically with STEP, the `.tpms` v1 RON project format in
> `tpms-engine` (migrations, golden fixture, unknown-field preservation,
> read-only newer files), the shared physical-cell export pipeline (STEP
> AP242/AP214, STL, CSV and one report; uniform Gyroid and Schwarz P cells
> only), and an app project session (Parameters panel editing the project
> specimen and driving the preview, File New/Open/Save/Save As/Export/recent/
> Quit, an export dialog on a worker thread with atomic output, autosave
> recovery and post-export summary). **P2-00 passed all pre-recorded
> true-thickness criteria on 2026-01-02** and chose the candidate 3 hybrid
> (field-seeded normal-projected offset sampling with fixed-boundary B-spline
> refit); no fallback was selected (D-011 addendum, report
> `reports/P2-00-thickness-experiment.md`). Production true-thickness
> remains disabled and labelled pending P2-04, a single-solid real gyroid
> specimen and Schwarz D stay open carry-overs, and the remaining workbench MVP
> tasks stay open.
>
> **Next up: the two carry-overs (gyroid single solid, Schwarz D unblock) and
> P2-04 true-thickness offset-shell productionisation.**

---

## Why TPMS Workbench?

| | |
| --- | --- |
| **Exact B-rep, not a mesh** | The planned pipeline turns fields into trimmed B-spline faces and joins them into watertight solids. There is no mesh-to-NURBS conversion in the geometry pipeline. |
| **Built for real specimens** | v0.1 scope covers three modelling modes — **Uniform**, **Gradient** and **Heterogeneous** TPMS — with target wall thickness and target relative density, not just a canned shape. |
| **Deterministic by design** | The CPU reference path uses scalar non-fused `f64` with fixed reduction order and seeded tests. Byte-exact export determinism is promised for a fixed backend (guide §23.4). |
| **Native and focused** | A Rust, wgpu and egui desktop application for Windows — no Electron or Python runtime. |

The field layer already ships a formula parser with byte-accurate errors, exact
symbolic gradients and four presets (Gyroid, Schwarz P, Schwarz D, Neovius). The
workbench is built in small, gated slices; every slice is recorded in the
documentation with its tests, limits and evidence.

---

## Output formats

v0.1 commits to **four deterministic, validated exports**, specified in
[D-008](decisions/D-008-multi-body-assembly.md) and
[D-009](decisions/D-009-export-and-project.md). **All four are reachable
end-to-end: STEP, STL and CSV through `tpms-cli` and the library, and STEP,
STL, CSV and `.tpms` through the app export dialog (D-039, P2-01..P2-03)**:
P1-19/P1-20 landed the library STEP writer (header, numbering, real
formatting, self-check, entity graph, product structure and
millimetre/radian/uncertainty context), P1-21 added full-text `insta`
snapshots and a determinism gate, P1-22 added a headless FreeCAD 26.3 CI
validation job, P1-23 added an independent numerical volume gate for real
gyroid and Schwarz P sheet cells, P1-24 records the commercial-CAD interop
matrix in SOLIDWORKS 2021 SP5.1 and FreeCAD 26.3.0, P1-25 added the
`tpms-cli` formula/preset -> physical STEP plus statistics report command,
and D-039/P2-01..P2-03 add the chordal tessellator, STL and CSV writers, the
`.tpms` v1 project format and the shared engine pipeline used by the CLI and
the app.

| Format | Extension | What ships | Contract | Status |
| --- | --- | --- | --- | --- |
| **STEP AP242** | `.step` | Exact B-spline B-rep: a solid for uniform specimens, or a validated multi-body compound/assembly for gradient and heterogeneous specimens, with interface caps retained. | Deterministic writer; no intermediate mesh and no Boolean union required for v0.1 compounds. | **Library writer landed (P1-19/P1-20), snapshots gated (P1-21), FreeCAD CI (P1-22), volume gate (P1-23), interop matrix (P1-24), CLI export (P1-25), schema decision (P1-28/D-038):** AP242 default and AP214 selectable, entity graph, product structure, units/uncertainty context and `write_step`; synthetic curved solid validated in FreeCAD 26.3.0 locally and in CI; full-text snapshots, byte-determinism test, fail-closed validator that rejects an invalid solid, real gyroid/Schwarz P sheet cells within 1 percent of an independent numerical volume on both local FreeCAD 26.3.0 and CI, and `tpms-cli` for formula/preset -> physical `L = 10 mm` STEP plus deterministic JSON statistics report (gyroid still three closed solids); SOLIDWORKS 2021 SP5.1 + FreeCAD 26.3.0 import matrix with zero-gap Import Diagnostics, matching body counts and successful block cuts. P2-01..P2-03 add the app export dialog, STL/CSV writers and the `.tpms` v1 project session on the shared engine pipeline (uniform Gyroid/Schwarz P single cell, nominal field offset; AP242 default, AP214 selectable). |
| **Binary STL** | `.stl` | Tessellation of the **validated B-rep** at a user-visible chordal tolerance, in millimetres. Multiple watertight shells are allowed. | The preview mesh is never silently exported as the engineering result; watertightness is checked per shell. | **Landed (P2-01, D-039):** `tpms-brep::tessellate_brep`, `tpms-step::write_stl` (binary, mm, deterministic header), `tpms-cli --stl/--stl-tolerance`, engine pipeline and app export dialog (0.001-0.5 mm tolerance). |
| **CSV** | `.csv` | Versioned, deterministic records: specimen parameters, per-cell/region metrics, target and achieved relative density, thickness statistics, fit error, validation results and export metadata. | Fixed column order and float formatting; schema changes require a version bump and a golden file. | **Landed (P2-01, D-039):** `tpms-step::write_csv` with committed golden `tests/golden/exports_v1.csv`, `tpms-cli --csv/--csv-sections`, engine pipeline and app export dialog with section checkboxes. |
| **Project archive** | `.tpms` | Versioned RON archive storing the modelling mode, families, distributions, regions, targets, tolerances and validation summary. | Explicit v1 version from the start, with migrations, autosave/recovery and a golden-file test per released version; Phase 3 extends it for plugins. | **Landed (P2-02/P2-03, D-039):** `.tpms` RON v1 in `tpms-engine` (migrations registry, unknown-field preservation, newer files open read-only, golden `project_v1.tpms`, atomic file writes), app project session with autosave recovery file, recent list and read-only handling; no release cuts the version yet. |

> **Not on the menu:** 3MF appears only in the guide's untriggered dense-mesh
> contingency (fallback (c), §18.1 / D-004); it is not a v0.1 output commitment.
> OBJ and DXF are not part of the decided v0.1 scope.

---

## System requirements

### Run the desktop app

| Area | Requirement |
| --- | --- |
| **OS** | Windows 10 or Windows 11, x64. Native Windows is the supported target; a desktop session is required. |
| **CPU** | An x86_64 CPU. The geometry reference path is CPU-only; no minimum core count is published yet. The §24 budgets that mention 8 cores are measurement references, not cutoffs. |
| **Memory** | No hard minimum published yet. The §24 geometry-pipeline baselines are measured in [`performance.md`](performance.md); budgets for features not built yet, including memory, remain provisional. They are not system requirements. |
| **Graphics** | **GPU optional.** The app creates wgpu with the DX12 and Vulkan backends, prefers a hardware adapter, and falls back to the Windows software adapter (WARP) with a banner when no hardware adapter is available. `--cpu-only` forces software rendering for one run; GPU compute is planned for Phase 2. |
| **Display** | A minimum window of 1100 × 700 px; the dock layout is resizable. |
| **Disk** | No published minimum; the ~60 MB installer size in §24 is a provisional budget, not a requirement. |

In short: a DX12/Vulkan-capable GPU is recommended for local GPU work, but it is
not required to build, run or test the project.

### Build from source and run the checks

| Tool | Needed for |
| --- | --- |
| Windows 10/11 x64 + Git for Windows | Development and the PowerShell commands below |
| Visual Studio 2022 Build Tools | MSVC toolchain and Windows SDK — install **Desktop development with C++** |
| Rust 1.100.1 via `rustup` | Selected automatically by `rust-toolchain.toml` (`x86_64-pc-windows-msvc`, plus `wasm32-wasip2`) |
| `cargo-deny` | Licence, source and advisory stages of `cargo xtask check --full` |
| `cargo-nextest` | Optional test runner; the gate falls back to `cargo test` |
| mdBook 0.5.4 | Building the documentation site with `cargo xtask docs`; CI pins the same version |
| FreeCAD 26.3 and RenderDoc | Local STEP validation (the same script runs in the `freecad` CI job) and optional GPU debugging |
| WiX v4 + release cargo tools | Only for installer/release work (`cargo-about`, `cargo-cyclonedx`, `cargo-wix`, `cargo-generate`, `sccache`; see guide §7) |

---

## Quick start

```powershell
cargo run -p tpms-app      # desktop app: live preview, project session, export dialog (P2-03)
cargo run -p tpms-cli -- --preset gyroid --step target/gyroid.step --report target/gyroid.json
                           # P1-25 physical L=10 mm cell: STEP + tpms-cli-report/1 (defaults c=0, t=0.5)
cargo run -p tpms-cli -- --preset schwarz-p --step target/cell.step --stl target/cell.stl --csv target/cell.csv --report target/cell.json
                           # P2-01: STEP + binary STL + versioned CSV from the same validated B-rep
cargo test -p tpms-cli     # CLI units and end-to-end process tests (P1-25, P2-01)
cargo test -p tpms-brep    # closed sheet-cell B-rep and tessellation tests (P1-18, P2-01)
cargo test -p tpms-step    # STEP writer, STL and CSV writers and golden CSV (P1-19..P1-21, P2-01)
cargo test -p tpms-engine  # `.tpms` v1 project format and export pipeline tests (P2-02)
cargo bench --locked -p tpms-trace --bench projection -- --noplot
                           # P1-27 criterion benchmarks (also --bench tracing, and fitting in
                           # tpms-fit / tpms-brep); numbers in performance.md
python tools/bench/baseline.py check --baseline docs/performance/baseline-windows-i7-10510u.json
                           # compare a fresh run on the reference Windows host (10 percent policy)

cargo xtask check          # fmt + clippy + tests: the everyday gate
cargo xtask check --full   # also SPDX, cargo-deny and rustdoc
cargo xtask fix            # apply rustfmt
cargo xtask docs           # build the mdBook site into docs/book (requires mdBook 0.5.4)

# Full gate with the log path in case a stage fails:
cargo xtask check --full; if ($LASTEXITCODE -ne 0) { Get-Content target/xtask/check.log }
```

`cargo xtask check` is the only definition of green. It prints one `PASS`/`FAIL`
line per stage, caps failure output at 40 lines and writes the full text to
`target/xtask/check.log` only on failure — the file is removed on a green run.

---

## How it fits together

```text
formula or preset
        │
        ▼
 field value + symbolic gradient
        │
        ▼
 periodic cut-plane layout ──► n-gon split + Coons–Newton patch sampling
        │
        ▼
 B-spline curve + surface fitting ──► global refinement + dense error estimate
        │
        ▼
 canonical skin assembly + planar caps ──► validated closed sheet-cell B-rep
        │
        ▼
 STEP AP242/AP214 · binary STL · versioned CSV · .tpms archive
```

The B-rep path never routes through a triangle mesh. STL is the only meshed
artefact, tessellated from an already validated B-rep by `tpms-brep` at a
user-visible chordal tolerance. `tpms-cli` and the app's worker export dialog
share the same pipeline and write outputs atomically; the raymarched preview
mesh is never exported. The deterministic CPU path uses scalar non-fused
`f64` with fixed reduction order; fast preview tiers sit alongside it and
never become the exported engineering result.

---

## Project status

| Phase | Focus | State |
| --- | --- | --- |
| **Phase 0** | Workspace, gate, docs site, installer and release tooling | Tooling in place; manual clean-VM upgrade, code-signing and hardware-matrix checks remain as recorded |
| **Phase 1** | Geometry spike: field → trace → split → fit → B-rep → STEP | **P1-00 through P1-28 complete; [spike report](reports/P1-28-phase-1-spike-report.md) merged.** Exit criteria 1, 3, 4 and 6 met; criterion 2 (single-solid gyroid) and criterion 5 (Schwarz D) open as Phase 2 carry-overs (D-037) |
| **Phase 2** | Workbench MVP: three modelling modes, UI, true-thickness gate (P2-00), exports | **In progress.** P2-00 true-thickness spike passed all criteria (2026-01-02; candidate 3 hybrid, no fallback; D-011 addendum) and wrote the P2-04 production task (12-16 dev-days). D-039 export work shipped: P2-01 tessellation/STL/CSV and CLI flags, P2-02 `.tpms` v1 and engine pipeline, P2-03 app project session and export dialog. P2-04 productionisation, the gyroid single-solid and Schwarz D carry-overs, the fixed benchmark runner, remaining MVP tasks and manual P0 items are open |
| **Phase 3+** | Plugins, remote compute, scripting and simulation | Later |

The **P2-01..P2-03** milestone lands the D-039 export exchange layer.
`tpms-brep` tessellates validated B-reps into watertight per-shell meshes at
a sampled chordal tolerance; `tpms-step` writes binary STL (`84 + 50 n` bytes,
millimetres) and versioned CSV records (`version = 1`, golden fixture
`crates/tpms-step/tests/golden/exports_v1.csv`); `tpms-cli` gains `--stl` and
`--csv`, writing them atomically with STEP from the same validated B-rep
(Schwarz P with `--stl-tolerance 0.02`: STL `652,884` bytes, 13,056 triangles,
one watertight shell, max sampled deviation `0.014030920 mm`). `tpms-engine`
owns the `.tpms` RON v1 project format (migration registry, unknown-field
preservation, newer files read-only, golden `project_v1.tpms`, atomic writes)
and the shared physical-cell pipeline that returns STEP AP242/AP214, STL, CSV
and one measured report; it refuses non-uniform/multi-cell/unsupported
requests, `TrueUniform` (P2-00 passed; production pending P2-04) and Schwarz
D/Neovius with typed errors. The app adds a project session (New/Open/Save/Save As/Export, recent
projects, autosave recovery, read-only newer files), a Parameters panel that
edits the project specimen and drives the raymarched preview, and an export
dialog on a worker thread with atomic output and a post-export summary; the
raymarched preview is labelled preview-only and never exported. The physical
export still supports one uniform Gyroid or Schwarz P cell with nominal
field-offset thickness; true uniform thickness remains pending P2-04 and the
gyroid three-solid / Schwarz D findings remain open carry-overs.

The **P2-00** spike passes all pre-recorded criteria on the gyroid `L = 10 mm`
cell: constant `t = 0.30 mm` and linear `t(x) = 0.20 + 0.02 x mm` reach max
absolute wall errors `0.002765 mm` and `0.004400 mm` (tolerance
`max(0.02 mm, 2 %)`), zero failures, 3 closed shells, FreeCAD `check(True)`
clean with no healing, watertight STL, STEP/STL volume within 1 % of an
independent 300^3 midpoint integral, and byte-identical repeats
(`experiments/p2-00-thickness/verify/verify.txt`, 29/29 checks). Candidate 3
hybrid is accepted; the field stays for preview/measurement and the B-rep for
export. The measured ~30 s/cell construction + fit baseline overruns the §24
"few seconds" goal and is recorded with a revised estimate in
[P2-04](tasks/P2-04-true-thickness-shell.md) (12-16 dev-days; revised
Phase 2 total 145-165 dev-days while it is open).

The **P1-28** milestone merges the
[Phase 1 geometry spike report](reports/P1-28-phase-1-spike-report.md) and
closes the Phase 1 record honestly: the gyroid cell reaches
`0.009773441 mm` estimated error against the `0.01 mm` limit, matches the
independent numerical volume within `0.027517 %`, and exports byte-identically
per platform through `tpms-cli`; Schwarz P passes the same checks. Gyroid
still exports three closed solids (criterion 2 open) and Schwarz D fails the
inherited P1-09 split (criterion 5 open); D-037 confirms the Phase 2 scope
with those carry-overs, and D-038 records AP242 default / AP214 selectable.
The **P1-27** milestone replaces the provisional §24 budgets for the geometry
pipeline with measured baselines on the reference host (Windows 10, i7-10510U,
rustc 1.100.1): 14 criterion benchmarks covering field evaluation and Newton
projection, section tracing / layout / splitting / sampling, and curve, surface
and full unit-cell fitting (`assemble_sheet` on the gyroid takes 1.790 s,
matching the "a few seconds" initial goal). Numbers, hardware and method are in
[`performance.md`](performance.md), the baseline JSON is
`performance/baseline-windows-i7-10510u.json`, and the nightly workflow
compares against a stored baseline and opens an issue on a regression above
10 percent (D-036). Demos of the current state: the desktop app renders the
live raymarched preview (P1-26, D-035, screenshots in
[`preview/`](preview/)) and `tpms-cli` exports the physical gyroid and
Schwarz P cells (P1-25, D-034); the gyroid still exports three closed solid
bodies, so guide §18.9 exit criterion 2 remains open, and Schwarz D exits 1
with the inherited P1-09 split error. The report, card and decisions are
[`P1-28-phase-1-spike-report.md`](reports/P1-28-phase-1-spike-report.md),
[`P1-28.md`](tasks/P1-28.md),
[`D-004-patch-layout.md`](decisions/D-004-patch-layout.md),
[`D-037-phase-1-outcome-and-phase-2-scope.md`](decisions/D-037-phase-1-outcome-and-phase-2-scope.md)
and [`D-038-step-schema-ap242-default.md`](decisions/D-038-step-schema-ap242-default.md);
the full task ledger is [`PROGRESS.md`](PROGRESS.md).

---

## Repository map

`tpms-field`, `tpms-trace`, `tpms-fit`, `tpms-brep`, `tpms-step`, `tpms-cli`,
`tpms-engine`, the `tpms-render` preview and the `tpms-app` desktop shell carry
the code so far. The other crates are in the workspace as scaffolds for their
phases.

| Path | Purpose |
| --- | --- |
| `crates/tpms-field` | Field AST, parser, presets, evaluation, symbolic gradients and printer |
| `crates/tpms-trace` | Newton projection, section tracing, periodic layout, n-gon splitting, patch sampling and layout validation |
| `crates/tpms-fit` | B-spline core, curve and surface fitting, dense error estimation and bounded refinement |
| `crates/tpms-brep` | B-rep entities, canonical skin assembly, planar caps, closed sheet assembly, validation and chordal tessellation into watertight shell meshes (P2-01) |
| `crates/tpms-step` | STEP AP242/AP214 writer (Part 21 core, real formatting, self-check, `write_step`, `insta` snapshots, FreeCAD fixture generators) plus binary STL and versioned CSV writers with a golden CSV fixture (P2-01) |
| `crates/tpms-cli` | `tpms-cli` command: formula/preset -> physical-cell trace/split/fit/B-rep/STEP (plus optional atomic STL and CSV) and deterministic `tpms-cli-report/1` statistics |
| `crates/tpms-proto` | Wire types shared by engine, backend and worker - scaffold |
| `crates/tpms-backend` | `ComputeBackend` trait with CPU and GPU implementations - scaffold |
| `crates/tpms-engine` | `.tpms` RON v1 project format (migrations, unknown fields, newer-version read-only, golden fixture, atomic writes) and shared physical-cell export pipeline (P2-02) |
| `crates/tpms-render` | wgpu raymarched implicit preview: `PreviewParams` uniform packing, WGSL raymarch shader, egui-wgpu paint callback |
| `crates/tpms-app` | Native desktop app: window, menus, dock layout, live Parameters/Viewport preview, project session, export dialog on a worker thread and recovery (P2-03) |
| `crates/tpms-worker` | Remote compute worker — scaffold |
| `xtask/` | Build automation and the gate |
| `docs/` | mdBook documentation, task cards and decision records |
| `installer/`, `experiments/`, `tools/` | Packaging, spike prototypes and development utilities |

Dependency direction is one-way and enforced by an architecture test
(`xtask/tests/architecture.rs`).

---

## Documentation

**[Open the documentation site →](https://fictionaldetective.github.io/tpms-workbench/)**

| Path | What is inside |
| --- | --- |
| [`guide/INDEX.md`](guide/INDEX.md) | The specification, split by section — start here |
| [`purpose.md`](purpose.md) | v0.1 product contract, capabilities, acceptance gates and scope |
| [`decisions/index.md`](decisions/index.md) | Decision records with context, consequences and rejected alternatives |
| [Task records](https://github.com/fictionalDetective/tpms-workbench/tree/main/docs/tasks) | One card per unit of work with implementation and evidence |
| [`PROGRESS.md`](PROGRESS.md) | Resume pointer: one line per finished task |
| [`SUMMARY.md`](https://github.com/fictionalDetective/tpms-workbench/blob/main/docs/SUMMARY.md) | Table of contents for the published book |
| [`AGENTS.md`](https://github.com/fictionalDetective/tpms-workbench/blob/main/AGENTS.md) | Working agreement for human and AI contributors |

---

## Contributing and licence

Contributions are welcome — read
[`CONTRIBUTING.md`](https://github.com/fictionalDetective/tpms-workbench/blob/main/CONTRIBUTING.md)
and [`AGENTS.md`](https://github.com/fictionalDetective/tpms-workbench/blob/main/AGENTS.md)
first. Commits must be signed off with `git commit -s` under the Developer
Certificate of Origin, and the gate (`cargo xtask check --full`) must be green
before a pull request is opened.

Licensed under **Apache-2.0**. See
[`LICENSE`](https://github.com/fictionalDetective/tpms-workbench/blob/main/LICENSE)
and [`NOTICE`](https://github.com/fictionalDetective/tpms-workbench/blob/main/NOTICE).
