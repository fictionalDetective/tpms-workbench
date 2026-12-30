# P1-28 - Phase 1 geometry spike report

Guide: §17 (Phase 1 overview), §18.1-18.9 (spike detail, exit criteria and
triggers), §19 (Phase 2 scope), §24 (performance budgets); §18.8 P1-28
Depends on: all Phase 1 tasks P1-00 .. P1-27
Decisions: [D-004](../decisions/D-004-patch-layout.md) (patch layout, finalised
here), [D-037](../decisions/D-037-phase-1-outcome-and-phase-2-scope.md)
(Phase 1 outcome and Phase 2 scope),
[D-038](../decisions/D-038-step-schema-ap242-default.md) (STEP schema choice
from the interop results)
**Status: complete (2026-12-30).** This is the consolidated report required by
guide §18.8 P1-28 and §18.9 exit criterion 6. It records what the spike
actually produced, including the two exit criteria that are not met.

## Verdict

The Phase 1 hypothesis - direct-from-field tracing, cut-plane layout, n-gon
split, Coons-Newton sampling, fixed-boundary B-spline fitting, a closed
sheet-cell B-rep and a deterministic STEP writer driven by one CLI command -
is **validated end to end for the gyroid and Schwarz P sheet cells**. Four of
the six §18.9 exit criteria are met (1, 3, 4 and 6); two are **not met** (2 and
5):

| # | Exit criterion (§18.9) | Status | Summary evidence |
| --- | --- | --- | --- |
| 1 | Gyroid `L = 10 mm`, `c = 0`, chosen `t`; max estimated error at most `1e-3 * L`; listed in the report | **Met** | `tpms-cli --preset gyroid` (default `t = 0.5 mm`) reports max estimated error `0.009773441 mm <= 0.01 mm` (`1e-3 * 10 mm`), `error_limit_met: true` |
| 2 | Exported STEP imports as a single valid solid in FreeCAD and at least one commercial CAD system, with no healing | **Open for gyroid** (met by Schwarz P and the synthetic curved solid) | Gyroid opens as **3** valid closed solids (one main shell plus two corner pockets) in FreeCAD 26.3.0 and SOLIDWORKS 2021 SP5.1, Import Diagnostics reports no faulty faces or gaps and no healing is used; Schwarz P and the synthetic curved solid import as **1** solid in both tools |
| 3 | FreeCAD volume matches the independent numerical volume within the agreed percentage | **Met** | 1 percent gate (D-032): gyroid `0.027517 %`, Schwarz P `0.010434 %` at `L = 10 mm` (phase cells `0.027517 %`, `0.237000 %`) |
| 4 | One command (`tpms-cli`) reproduces everything from the formula; export is byte-deterministic | **Met, per platform** | `tpms-cli --formula ...` or `--preset gyroid` reproduces the physical cell; repeated exports are byte-identical; Windows and Linux bytes differ only by platform floating-point formatting, while topology, errors and volumes agree |
| 5 | The same pipeline works for Schwarz P and Schwarz D (valid, not necessarily pretty) | **Open for Schwarz D** (met by Schwarz P) | Schwarz P exports, validates and matches its volume; Schwarz D fails at the inherited P1-09 split (`CentreProjection::Runaway` with defaults; `SheetJump` ratio about 91 with `max_step = 4.0`), CLI exits 1 with no partial output |
| 6 | Spike report, ADR-004 and the interop matrix are merged | **Met** | this report, the [D-004](../decisions/D-004-patch-layout.md) finalisation addendum, and the [interop matrix](../interop-matrix.md) (P1-24) |

The two open criteria are **not waived**. [D-037](../decisions/D-037-phase-1-outcome-and-phase-2-scope.md)
records them as Phase 2 carry-overs and confirms the guide §19 v0.1 scope with
those adjustments. Fallback (c) of guide §18.1 (mesh-first v0.1) is not
invoked: the exact-field B-rep path passes the error, volume, determinism and
interoperability checks for gyroid and Schwarz P, and the 1.5x effort trigger
has no human developer-day ledger to exceed (see
[Effort and contingency triggers](#effort-and-contingency-triggers)).

## What was built

| Crate / tool | Phase 1 delivery | Tasks and decisions |
| --- | --- | --- |
| `tpms-field` | Hash-consed expression arena, scalar and batched evaluation, symbolic gradient and simplifier, parser with byte spans and snapshots, four presets (gyroid, Schwarz P, Schwarz D, Neovius) with reference and periodicity tests, round-tripping printer and a dependency-free seeded fuzz harness | P1-01..P1-05; D-005, D-006, D-012..D-014 |
| `tpms-trace` | Newton point projection with typed failures, adaptive planar section tracer, periodic cut-plane layout builder, n-gon split with shared interior curves, Coons-Newton patch sampler with fold detection, pure topology validator | P1-06..P1-10, P1-13; D-015..D-019, D-022 |
| `tpms-fit` | Custom B-spline core, banded curve fit, fixed-boundary separable surface fit, dense error estimator and bounded control-point refinement, slow reference error checker with seeded property tests | P1-11, P1-12, P1-14..P1-16; D-020, D-021, D-023..D-025 |
| `tpms-brep` | B-rep entities with explicit `same_sense`, canonical skin assembly and global same-resolution edge fit, planar multi-loop cap faces and box-edge segments, closed sheet cells and Euclidean validation | P1-17, P1-18; D-026, D-027 |
| `tpms-step` | Dependency-free Part 21 writer core with self-check, AP242/AP214 geometry and topology entity graph, product structure and units/uncertainty context, full-text `insta` snapshots and a byte-determinism gate | P1-19..P1-21; D-028..D-030 |
| `tpms-cli` | Formula or preset in, physical-cell STEP and deterministic `tpms-cli-report/1` statistics out; exit codes 0/1/2, no partial outputs | P1-25; D-034 |
| `tpms-render`, `tpms-app` | Raymarched implicit preview in the desktop window with preset buttons, level/half-thickness sliders, cell size, orbit/zoom camera and a step-count debug view; 64-byte uniform updates only | P1-26; D-035 |
| Dev-only validation and performance | Pinned FreeCAD 26.3.0 CI job, independent 300 cubed midpoint volume integral, SOLIDWORKS/FreeCAD interop matrix, four criterion benchmark targets with stored Windows and Ubuntu baselines and a nightly workflow | P1-22..P1-24, P1-27; D-031..D-033, D-036 |

`tpms-proto`, `tpms-backend`, `tpms-engine` and `tpms-worker` remain Phase 2+
scaffolds. The workspace has 13 crates; the architecture test enforces the
allowed dependency edges, no `unsafe` is used in production code, and the gate
at this commit passes 6 stages with 411 tests (1 slow, 0 skipped) and 102 SPDX
files.

## Exit criteria evidence

### Criterion 1 - gyroid error at most `1e-3 * L` (met)

The physical exit-criteria cell is `L = 10 mm`, `c = 0`, `t = 0.5 mm` (the
CLI defaults), with the fit tolerance set to `1e-3 * L = 0.01 mm`. The gyroid
can be given as the preset or as the equivalent formula
`sin(x) * cos(y) + sin(y) * cos(z) + sin(z) * cos(x)`; both produce the same
Windows bytes.

- Gyroid max estimated geometric error: **`0.009773441 mm`** against the
  `0.01 mm` limit (`error_limit_met: true`; the report lists it and stdout
  prints it).
- Schwarz P max estimated geometric error: `0.002015784 mm` against the same
  limit.
- The Linux CI `freecad` job runs the same commands and asserts
  `"error_limit_met": true`; the reported errors are identical on Windows and
  Linux.
- The estimator is the P1-15 four-times-denser grid estimate, checked against
  the P1-16 slow reference checker within the recorded `5e-3` margin
  (D-025). D-024 guarantees the estimator never silently accepts an
  over-tolerance patch.

### Criterion 2 - single valid solid, no healing (open for gyroid)

The interop matrix (P1-24) opened the same files in **SOLIDWORKS Premium
2021 SP5.1** (`29.5.1.0001`) and **FreeCAD 26.3.0** (Windows and the pinned
Linux AppImage):

| File | SOLIDWORKS solid bodies | FreeCAD solid bodies | Volume agreement (SOLIDWORKS - FreeCAD) | Diagnostics |
| --- | ---: | ---: | ---: | --- |
| `curved-ap242.step` (synthetic) | 1 | 1 | `-0.0000625 %` | Import Diagnostics: no faulty faces or gaps; no healing |
| `curved-ap214.step` (synthetic) | 1 | 1 | `-0.0000625 %` | same |
| `gyroid-sheet.step` (phase cell) | **3** | **3** | `-0.0001428 %` | same |
| `schwarz-p-sheet.step` (phase cell) | 1 | 1 | `+0.0005440 %` | same |

The gyroid cell's three components are genuine closed solid components, not a
sewing failure. P1-18/D-027 explains them: the main shell is genus 4
(`chi = -6`), and near the all-max and all-min box corners `f` is close to
`-(u + v + w)`, so `abs(f) <= 0.5` forms two separate sphere-like pockets
(`u + v + w <= 0.5`, one at each corner) separated from the main body by
`f < -0.5`. The block Boolean cut removes the pocket at the origin and leaves
the main shell plus the opposite pocket as **2** valid closed solids in both
tools.

Schwarz P (`1` solid, `285.709215157 mm^3` physical) and the synthetic curved
solid (`1` solid, `1050.0 mm^3`) satisfy criterion 2 in both systems with no
healing. For the gyroid exit-criteria cell, criterion 2 **remains open**
(D-027, D-033, D-037 carry-over A). The CLI reports `solid_bodies: 3` and
`single_solid: false` rather than hiding the pocket geometry.

### Criterion 3 - volume within the agreed percentage (met)

The agreed tolerance is **1 percent** relative difference (D-032, the guide
§18.7 starting value). The independent volume is a direct `300^3` midpoint
integral of `abs(f - c) <= t` from the preset formula in
`tools/freecad/check_sheet_volume.py`; it does not call the Rust field
evaluator, tracer, fitter, B-rep or STEP code.

| Physical `L = 10 mm` export | FreeCAD 26.3.0 volume (mm^3) | Numerical volume (mm^3) | Difference | Result |
| --- | ---: | ---: | ---: | --- |
| Gyroid | `323.635621968` | `323.546592593` | `0.027517 %` | PASS (within 1 %) |
| Schwarz P | `285.709215157` | `285.679407407` | `0.010434 %` | PASS (within 1 %) |

The same script passes at phase-cell scale (`[0, 2*pi]^3`): gyroid
`80.277885117` vs `80.255801351` (`0.027517 %`) and Schwarz P `70.694893020`
vs `70.862837984` (`0.237000 %`). Both shapes are valid, closed and clean
under `Shape.check(True)`. The CI `freecad` job runs the physical checks with
`--cell-size 10` on the pinned Linux FreeCAD 26.3.0 and rejects a tolerance
violation or a missing file (negative paths verified in P1-23).

### Criterion 4 - one command and byte determinism (met, per platform)

`tpms-cli` is a zero-external-dependency binary in `crates/tpms-cli`:

```text
tpms-cli --formula 'sin(x) * cos(y) + sin(y) * cos(z) + sin(z) * cos(x)' \
  --cell-size 10 --level 0 --thickness 0.5 \
  --step target/freecad-cli/gyroid.step --report target/freecad-cli/gyroid.json
tpms-cli --preset schwarz-p --cell-size 10 --level 0 --thickness 0.5 \
  --step target/freecad-cli/schwarz-p.step --report target/freecad-cli/schwarz-p.json
```

- It parses the formula or preset, substitutes phase variables into physical
  millimetres, traces, splits, fits, samples approximate thickness, validates
  the B-rep, writes the STEP file through a sibling temporary file and prints
  the statistics report (`tpms-cli-report/1` with `--report`).
- **Windows release bytes:** gyroid `978,689` bytes, SHA-256
  `e85ebf7c2403bec26fd64fee37d6b200375ab41b5708e5980c1371b38a00ca7a`; Schwarz P
  `478,212` bytes,
  `ae506566db75f4ed0a53210de8771692f6ff76d0e1b4e449ee7272411d42433a`.
- **Linux CI bytes:** gyroid `978,409` bytes,
  `00d02d61a30f4f637a00b42e616be9b73b88b04655a0ac990b9182116c7c2ff9`;
  Schwarz P `477,635` bytes,
  `3306028eaa00d5bc048cc4dc55e25aa52d2ee8a5f7452e4f97187a4e76c0fcd4`.
  The length difference is platform floating-point formatting of trig-derived
  digits, not a geometry difference: topology, fit errors, thickness and
  volumes agree (D-032, D-034).
- **Determinism:** repeated runs on the same platform and build are
  byte-identical (`cmp` of repeated gyroid and Schwarz P exports passes in CI;
  the gyroid formula and preset exports are byte-identical on Windows; a
  repeated Schwarz P run is byte-identical). The JSON reports compare equal
  outside the non-deterministic `timings_ms` field.
- **Representative Windows release timings** (single host, not a
  cross-machine guarantee): gyroid total `2855.465 ms` (fit `2686.520 ms`);
  Schwarz P total `871.814 ms` (fit `812.056 ms`).

### Criterion 5 - Schwarz P and Schwarz D through the same pipeline (open for Schwarz D)

- **Schwarz P - met.** The preset builds through layout, split, fit, closed
  B-rep and STEP, imports as one solid in FreeCAD and SOLIDWORKS, passes the
  volume gate and has a 1-solid interop matrix entry. Its layout has one
  component (V 12 / E 24 / F 8, `chi = -4`, genus 3); the sheet B-rep has
  1 shell (V 136 / E 240 / F 102: 96 B-spline skin faces, 6 planar caps and
  0 box-edge segments) and max estimated fit error `0.002015784 mm`.
- **Schwarz D - blocked at P1-09.** The P1-08 layout builder and P1-10
  validator succeed on Schwarz D (two components, each V 4 / E 12 / F 8,
  `chi = 0`, genus 1; totals V 8 / E 24 / F 16). The vertices lie exactly at
  box corners, so the faces are large triangles. With the D-018 centre
  convention their boundary mean lies far from the level set: with defaults
  face 0 fails projection as `CentreProjection` (`Runaway`, Newton step
  `3.0 > max_step = pi/2`), and with `max_step = 4.0` it fails as `SheetJump`
  on face 0 side 0 (step ratio about 91, above the 4.0 limit). `tpms-cli
  --preset schwarz-d` therefore exits 1 with that typed error and writes no
  STEP or report file.
- Unblocking Schwarz D needs a new layout decision (a revised centre/interior
  curve convention or fallback (b)) and is recorded as D-037 carry-over B.
  D-004 remains accepted for gyroid and Schwarz P; D-018/D-019 are unchanged.

### Criterion 6 - report, ADR-004 and interop matrix merged (met)

- This report is `docs/reports/P1-28-phase-1-spike-report.md`.
- ADR-004 (guide §18.8/§18.9, repository **D-004**) is finalised with a dated
  Phase 1 outcome addendum and its revisit-trigger status.
- The [interop matrix](../interop-matrix.md) was merged in P1-24 with results
  and screenshots, and [D-038](../decisions/D-038-step-schema-ap242-default.md)
  records the end-of-Phase-1 STEP schema decision (AP242 default, AP214
  selectable) from that matrix.

## End-to-end results at a glance

| Result | Gyroid | Schwarz P | Schwarz D |
| --- | --- | --- | --- |
| Phase-cell layout at `c = 0` (P1-10) | 1 component, V 8 / E 24 / F 8, `chi = -8`, genus 5 | 1 component, V 12 / E 24 / F 8, `chi = -4`, genus 3 | 2 components, totals V 8 / E 24 / F 16, `chi = 0`, genus 1 each |
| n-gon split at the middle surface (P1-09) | 8 hexagons to 48 quads | 48 quads | blocked (`CentreProjection::Runaway`; `SheetJump` about 91 at `max_step = 4.0`) |
| Physical sheet B-rep | V 292 / E 516 / F 222: 192 B-spline skin faces, 30 caps, 36 box-edge segments; 3 shells/solids (main genus 4 + 2 pockets genus 0) | V 136 / E 240 / F 102: 96 B-spline skin faces, 6 caps, 0 box-edge segments; 1 shell/solid, genus 2 | - |
| Max estimated fit error at `L = 10 mm` (limit `0.01 mm`) | `0.009773441 mm` | `0.002015784 mm` | - |
| Approximate thickness `2t / abs(grad f)` (mm) on fitted skin midpoints | min `0.974648819`, mean `1.073607540`, max `1.201904636` (15,552 samples, 0 skipped) | min `0.936437264`, mean `1.316069507`, max `1.823528814` (7,776 samples, 0 skipped) | - |
| FreeCAD volume vs independent numerical volume at `L = 10 mm` | `323.635621968` vs `323.546592593 mm^3` (`0.027517 %`) | `285.709215157` vs `285.679407407 mm^3` (`0.010434 %`) | - |
| Solid bodies in FreeCAD 26.3.0 / SOLIDWORKS 2021 SP5.1 | 3 / 3 (2 after the block cut) | 1 / 1 | - |
| `tpms-cli` Windows release STEP | `978,689` bytes, `e85ebf7c...` | `478,212` bytes, `ae506566...` | exit 1, no files |

The thickness numbers are **approximate field-offset wall thickness**, not
true uniform normal thickness (guide §18.2; D-034). True uniform thickness in
all three modelling modes is the Phase 2 P2-00 gate (D-011). The 192/96
B-spline skin faces are the two sheet skins at `c +/- t`; the middle-surface
48-quad count above is the P1-00/P1-09 layout at `c = 0`.

## Interop matrix summary (P1-24)

The full matrix, 12 screenshots and probe instructions are in
[`docs/interop-matrix.md`](../interop-matrix.md). All four files opened in
SOLIDWORKS and FreeCAD with no faulty faces or gaps and no healing; volumes
and areas agree between the two kernels to better than `0.00061 %`; every
block Boolean cut succeeded and stayed valid and closed. The gyroid file is
the only one with more than one body (3 at import, 2 after the cut); the
synthetic curved solid and Schwarz P are single solids throughout. The
commercial-CAD side is manual and host-local (one commercial system,
SOLIDWORKS Premium 2021 SP5.1, plus FreeCAD 26.3.0), so it is recorded
evidence rather than a CI gate; the pinned FreeCAD side is automated in CI.

## Performance (P1-27 summary)

`docs/performance.md` holds the measured baselines, the hardware labels and
the row-by-row mapping to guide §24. The Windows reference host (Windows 10
Pro 19045, Intel Core i7-10510U 4C/8T, rustc 1.100.1, release/bench profile,
2026-12-29) measured 14 criterion benchmarks in 172.3 s with no skips; the
full-cell `assemble_sheet` gyroid benchmark at `tolerance = 1e-2` takes
**1.790 s mean** (median 1.786 s, 95 percent CI 1.775-1.807 s), matching the
guide's "a few seconds" initial goal. Microbenchmarks include `Field::eval`
9.2 us, `Field::grad` 48.6 us, Newton projection 182.6 us (gyroid) / 133.0 us
(Schwarz P), `trace_section` 731.4 us, `build_layout` 4.11 ms, `split_layout`
17.61 ms, `fit_patch` 75.3 us, `fit_patch_refined` 9.00 ms and
`estimate_patch_error` 4.39 ms.

The Ubuntu 24.04 runner baseline (`baseline-ubuntu-24.04.json`) was collected
by the workflow itself (`mode = collect`, run `52431497802`); its
`assemble_sheet` mean is 1.515 s. Three hosted runs of effectively the same
code spread `assemble_sheet` from 1.050 s to 1.990 s (about a factor of two)
because GitHub-hosted runners are a class, not one fixed machine. The
`mode = check` dispatch (`52652556891`) verified the failure path: it exited
1, opened issue #3 with the full report and failed the job, and the issue was
closed as runner variance because no benchmark code changed. The 10 percent
threshold is therefore a nightly smoke alarm until a dedicated fixed or
self-hosted benchmark runner exists; that runner is an open action (D-036,
D-037). Rows of §24 for features not built yet (GPU frame times, slider and
UI latency, cancellation, density calibration, true-thickness construction,
STL/CSV/`.tpms`, startup, idle memory, installer size) remain provisional
and are marked so in `docs/performance.md`.

## Effort and contingency triggers

Guide §18 estimates Phase 1 at about **61 developer-days**; the §18.9
contingency trigger is "total spike effort passes 1.5 times the estimate"
(**91.5 developer-days**), which would invoke fallback (c): plan v0.1 around
mesh export and move B-spline export to v0.2.

- **Accounting limit.** Phase 1 work was executed from 2026-12-19 (P1-00
  report/D-004) to 2026-12-30 (P1-28) - 12 calendar days - by an AI agent
  under the maintainer's direction. The repository records dates and task
  cards, not human developer-days, so the 1.5x trigger **cannot be evaluated
  in its intended units**. Elapsed calendar time is far below 61 or 91.5
  developer-days, and no technical trigger below fired. D-037 records that
  fallback (c) is not invoked on the available evidence and that the trigger
  must be re-evaluated if the maintainer's developer-day accounting later
  exceeds 91.5.
- **P1-00 inconclusive:** not triggered - D-004 adopted the leading
  hypothesis after the P1-00 experiment.
- **P1-08..P1-10 review:** P1-00's leading hypothesis produced a valid
  periodic graph, split and validator for gyroid and Schwarz P; Schwarz D's
  split failure is the one layout revisit (carry-over B).
- **B-rep fails in FreeCAD after passing the Rust check:** not triggered -
  every exported fixture is valid and closed in FreeCAD 26.3.0; the gyroid
  multi-body finding is a genuine topology result, not an invalid shape.
- **STEP opens in FreeCAD but not in the commercial CAD tool:** not triggered
  - all four matrix files open in SOLIDWORKS 2021 SP5.1 with clean Import
  Diagnostics; no schema switch was needed (D-038).
- **Fit error cannot reach `eps` within the control-point budget:** not
  triggered for gyroid (`0.009773441 mm <= 0.01 mm`) and Schwarz P
  (`0.002015784 mm`).
- **Fallback (c) trigger:** not invoked on the recorded evidence (see the
  accounting limit above).

## Limits and open items

- **Exit criterion 2 (gyroid single solid)** - open. The exit-criteria gyroid
  cell exports as three closed solids (main shell plus two corner pockets);
  FreeCAD and SOLIDWORKS both see three. The CLI reports `solid_bodies: 3` and
  `single_solid: false`. Resolving it needs a documented specimen or topology
  decision (for example a different thickness/level specimen or an explicit
  multi-body sheet decision); D-033 and D-037 do not waive the criterion.
- **Exit criterion 5 (Schwarz D)** - open. Schwarz D previews in the app, but
  its fitted/exported cell stops at the inherited P1-09 split limitation
  (`CentreProjection::Runaway` default; `SheetJump` at `max_step = 4.0`);
  `tpms-cli --preset schwarz-d` exits 1 with no partial output. It needs a
  new layout/split decision (D-037 carry-over B).
- **Thickness is not true uniform thickness** - the sheet is the field offset
  `abs(f - c) <= t`; the CLI's thickness statistic is approximate
  `2t / abs(grad f)` on fitted skin midpoints. True uniform thickness in all
  modes, including `t(x)`, is gated by P2-00 (D-011).
- **Byte determinism is per platform and build** - repeated exports on the
  same platform/build are byte-identical; Windows and Linux STEP bytes differ
  through floating-point formatting of trig-derived digits, while topology,
  errors and volumes agree. Cross-platform byte identity is not claimed
  (D-032, D-034).
- **Interop coverage** - one commercial CAD system (SOLIDWORKS Premium 2021
  SP5.1) and FreeCAD 26.3.0 on one Windows host; the commercial side is manual
  and host-local. No Boolean re-export round trip, no other CAD packages.
- **Hosted benchmark runner variance** - the Ubuntu nightly runs on a
  runner class, not a fixed machine; same-code `assemble_sheet` results span
  1.050-1.990 s. A dedicated fixed or self-hosted benchmark runner is an open
  action; until then the 10 percent threshold is a smoke alarm (D-036). Only
  the projection/tracing/fitting groups are measured; other §24 rows stay
  provisional.
- **Preview scope** - the app renders the four presets with a raymarched
  implicit tier; there is no formula-to-WGSL preview, no GPU compute, no GPU
  timestamp budget and no automated image comparison. Jobs, Log, export UI,
  STL, CSV and `.tpms` are not implemented.
- **Manual P0 items still external** - clean-VM lifecycle form (P0-22/P0-23),
  code signing and SBOM, GPU-less/AMD-only hardware matrix and native AV dumps
  remain user/external-dependent as recorded in the ledger.
- **Effort accounting** - no human developer-day ledger exists for the 1.5x
  trigger (see above).

## Phase 2 scope confirmed with adjustments

[D-037](../decisions/D-037-phase-1-outcome-and-phase-2-scope.md) accepts the
guide §19 / [`docs/purpose.md`](../purpose.md) v0.1 scope as the Phase 2
contract - Uniform, Gradient and Heterogeneous modelling environments, target
relative density, true uniform thickness gated by P2-00, STEP/STL/CSV/`.tpms`
exports, preview and inspection, engine/backends/UI/installer - with these
adjustments:

1. **Carry-over A - gyroid single solid (exit criterion 2).** Resolve the
   P1-18 corner-pocket finding by a documented specimen or topology decision
   before any claim that the gyroid sheet is a single-solid specimen, and
   keep `solid_bodies`/`single_solid` visible in reports and UI until then.
2. **Carry-over B - Schwarz D (exit criterion 5).** Unblock the Schwarz D
   split with a new layout decision (or fallback (b)) before Schwarz D is
   offered in fitted/exported modes; preview keeps it.
3. **P2-00 first.** The true-thickness spike (card
   [`P2-00-uniform-thickness-spike.md`](../tasks/P2-00-uniform-thickness-spike.md))
   remains the first Phase 2 gate before the Phase 2 task table is written,
   with the recorded fallback to labelled nominal field-offset thickness or
   STL-only true thickness (D-011).
4. **Fixed benchmark runner.** Provision a dedicated fixed or self-hosted
   benchmark runner for the nightly regression check; until then the hosted
   Ubuntu baseline is a runner-class smoke alarm (D-036).
5. **Measured budgets.** Use the measured `docs/performance.md` numbers for
   the geometry pipeline and keep the not-yet-built §24 rows explicitly
   provisional until their features are measured.
6. **Manual P0 items** remain open external actions and are not silently
   absorbed into Phase 2.
7. **Next build work.** After P2-00, proceed with the export and UI work
   (export UI plus STL, CSV and `.tpms` writers per D-009) and the two
   carry-overs where feasible; no production code changes are part of P1-28.

[D-038](../decisions/D-038-step-schema-ap242-default.md) records the
end-of-Phase-1 STEP schema decision from the interop matrix: **AP242 stays
the default**, **AP214 stays selectable** (`StepOptions.schema`, CLI
`--schema ap214`), because both schemas behaved identically in SOLIDWORKS and
FreeCAD on the synthetic curved solid and both are covered by snapshots.

## Reproduction

From the repository root (Windows PowerShell, Rust 1.100.1):

```powershell
cargo xtask check --full
cargo run --locked --release -p tpms-cli -- --preset gyroid --step target/gyroid.step --report target/gyroid.json
cargo run --locked --release -p tpms-cli -- --preset schwarz-p --step target/schwarz-p.step --report target/schwarz-p.json
cargo run --locked --release -p tpms-cli -- --preset schwarz-d --step target/schwarz-d.step --report target/schwarz-d.json   # exit 1, no files
# repeat and compare bytes
cargo run --locked --release -p tpms-cli -- --preset gyroid --step target/gyroid-repeat.step
fc.exe target\gyroid.step target\gyroid-repeat.step
# FreeCAD volume checks (dev-only script, local FreeCAD 26.3.0 or the pinned CI AppImage)
freecadcmd tools/freecad/check_sheet_volume.py -- --preset gyroid --file target/gyroid.step --cell-size 10
freecadcmd tools/freecad/check_sheet_volume.py -- --preset schwarz-p --file target/schwarz-p.step --cell-size 10
freecadcmd tools/freecad/interop_probe.py -- --file target/gyroid.step --cut
# benchmarks (reference host)
cargo bench --locked -p tpms-trace --bench projection -- --noplot
python tools/bench/baseline.py check --baseline docs/performance/baseline-windows-i7-10510u.json
# preview
cargo run -p tpms-app
```

The canonical command set is the `freecad` CI job in `.github/workflows/ci.yml`
(pinned FreeCAD 26.3.0 AppImage, formula and preset exports, byte-identical
repeat check, physical volume checks).

## Evidence index

- Task cards: `docs/tasks/P1-00.md` .. `docs/tasks/P1-28.md`; the ledger is
  [`docs/PROGRESS.md`](../PROGRESS.md).
- Decisions: [`docs/decisions/index.md`](../decisions/index.md), especially
  D-004 (patch layout), D-022/D-023/D-024 (sampling, fit, error), D-027
  (caps and corner pockets), D-028/D-029 (STEP), D-031/D-032 (FreeCAD and
  volume), D-033 (interop matrix), D-034 (CLI), D-035 (preview), D-036
  (benchmarks), D-037 (this outcome) and D-038 (schema default).
- [Interop matrix](../interop-matrix.md) and `docs/interop/` screenshots.
- [Performance baselines](../performance.md) and
  `docs/performance/baseline-windows-i7-10510u.json`,
  `docs/performance/baseline-ubuntu-24.04.json`.
- [P1-00 layout report](P1-00-layout-experiment.md) and
  [P1-11 B-spline spike](P1-11-bspline-core-spike.md).
