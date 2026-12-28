# D-034: `tpms-cli` pipeline, physical cell mapping and statistics report

- **Status:** accepted (2026-12-28, under the user's instruction to complete the
  deferred P1-22 items and limits before moving on)
- **Date:** 2026-12-28
- **Deciders:** project maintainer
- **Guide:** §17.5; §18.2 units and tolerances; §18.8 P1-25; §18.9 exit
  criteria 1, 4 and 5
- **Related:** D-012, D-015, D-016, D-024, D-027, D-029, D-032, P1-18, P1-23,
  P1-24, P1-25, P1-27, P1-28

## Context

Phase 1 now has a field parser and presets, a trace -> split -> fit -> B-rep
pipeline, a deterministic STEP writer, a FreeCAD validation and volume gate
and a commercial-CAD interop matrix. The pipeline is only reachable from test
fixtures and examples and runs in the periodic phase cell `[0, 2*pi]^3` in
phase coordinates. Exit criterion 4 asks for one command (`tpms-cli`) that
reproduces the exit-criteria cell from the formula and produces a
byte-deterministic export, and §17.5 asks the same command to print timing and
error statistics. Exit criterion 1 specifies the physical cell `L = 10 mm`,
`c = 0` and a chosen `t` with maximum estimated geometric error at most
`1e-3 * L`; §18.2 fixes the phase mapping `X = 2*pi*x/L`, the Newton
convergence `1e-10 * L` and the field-offset thickness definition
`2*t/abs(grad f)` whose measured minimum, mean and maximum are reported.

D-032 recorded that P1-23 volumes were in phase units and that scaling to a
10 mm physical cell belongs to the CLI task, multiplying volume by
`(L/(2*pi))^3`. The workspace architecture test (P0-10) lists every crate and
its allowed local dependencies, so a new crate must be added there explicitly.

## Decision

Add a `tpms-cli` binary crate with no external dependencies (internal path
dependencies on `tpms-field`, `tpms-trace`, `tpms-fit`, `tpms-brep` and
`tpms-step` only):

- **Inputs.** Exactly one of `--preset <gyroid|schwarz-p|schwarz-d|neovius>`
  or `--formula <expr>`. A formula uses the existing parser grammar in phase
  variables `x`, `y`, `z`; `--param name=value` binds each named parameter
  exactly once and every referenced parameter must be bound. Unknown, missing,
  duplicate or non-finite parameters are input errors. Defaults: cell size
  `--cell-size 10` mm (the guide's `L`), centre `--level 0` (the guide's `c`),
  field-offset half-thickness `--thickness 0.5` (the guide's `t`).
- **Outputs.** `--step <path>` is required and `--report <path>` is optional;
  `--schema` selects `ap242` (default) or `ap214`. The STEP file and the report
  are written only after the whole pipeline and the STEP self-check succeed,
  so a failed run leaves no partial export.
- **Physical cell mapping.** The parsed phase expression is rebuilt in a fresh
  arena with every phase variable replaced by `(2*pi/L) * x`, so the field and
  its symbolic gradients are defined directly in millimetres on the physical
  cell `[0, L]^3`. The trace/projection/split pipeline then runs in millimetres
  with the guide's units: lengths (`vertex_tolerance`, trace initial/min/max
  step, split join tolerance, projection max step) are multiplied by
  `s = L/(2*pi)`, the minimum gradient is divided by `s`, and the projection
  convergence tolerance is `1e-10 * L`. The fit tolerance is the physical
  `--fit-tolerance <mm>`, defaulting to `1e-3 * L` (`0.01 mm` at `L = 10`).
  The fit error estimator and `SheetAssembly::{minus,plus}_max_error` are
  therefore already in millimetres and their maximum is the reported
  maximum estimated geometric error. No geometry is rescaled after assembly.
- **STEP determinism.** `write_step` runs on the validated physical B-rep with
  `StepOptions::default()` (fixed `cell.step` name, fixed 1970 timestamp,
  default description) except for the selected schema and
  `uncertainty = fit_tolerance / 10`. Byte determinism is claimed for identical
  inputs on the same platform and build, matching D-030/D-032; Windows and
  Linux may format platform-dependent floating-point trig digits differently.
- **Statistics report.** The CLI prints a human-readable summary and, when
  `--report` is given, writes a deterministic JSON document
  `tpms-cli-report/1` with: formula source, expression and bound parameters;
  cell size, level, thickness mode and phase map; fit degree, control-point
  counts, fit tolerance, limit `1e-3 * L`, per-skin and maximum estimated
  error and whether the exit-criterion limit is met; topology counts, per-shell
  Euler characteristic and genus, cap and box-edge counts, exported
  `MANIFOLD_SOLID_BREP` count (= shell count) and a `single_solid` flag;
  STEP schema, byte length and SHA-256; stage timings in milliseconds
  (`field`, `trace`, `split`, `fit`, `thickness`, `validate`, `step`,
  `total`); and measured thickness statistics. Timings are the only
  non-deterministic report fields.
- **Thickness statistics.** On the final fitted B-spline skin faces (not the
  planar caps), sample a fixed `9 x 9` midpoint parameter grid per face, pair
  each physical surface point with the physical field gradient and record
  `2*t/abs(grad_phys f)` in millimetres. The report lists the minimum,
  arithmetic mean and maximum over valid samples plus sample/skipped counts and
  face count. This is the approximate field-offset wall thickness of §18.2,
  not a true uniform normal thickness (that is Phase 2 / P2-00); it is labelled
  as approximate.
- **Exit codes and solid count.** Exit `0` is a completed export, `1` is a
  geometry, fit, STEP or I/O failure, and `2` is invalid arguments or formula
  binding. `--help` and `--version` exit `0`. The number of exported solid
  bodies is the number of closed shells (one `MANIFOLD_SOLID_BREP` per shell,
  D-029). The gyroid cell exports three closed solids, so the report honestly
  records `solid_bodies: 3` and `single_solid: false` and the run still exits
  `0`; exit criterion 2 for gyroid is not waived or claimed by this decision.
  Schwarz D runs through the same command and fails at the inherited P1-09
  split limitation (`CentreProjection::Runaway`) with exit `1`.
- **Validation and CI.** `tools/freecad/check_sheet_volume.py` gains an
  optional `--cell-size <mm>` (default unset = phase cell `[0, 2*pi]^3`) that
  scales the independent numerical volume by `(L/(2*pi))^3`, so the CLI's
  physical STEP files can be checked in FreeCAD with the same 1 percent gate.
  The Ubuntu `freecad` CI job runs the CLI exit-criteria command for gyroid
  and Schwarz P, checks byte determinism across two runs, and runs the volume
  check on the physical exports. `xtask/tests/architecture.rs` lists `tpms-cli`
  as a binary depending only on the five geometry crates, adds it to the
  no-dependents list and expects 13 crates.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Run in phase coordinates and scale the B-rep after assembly | Scaling afterwards could invalidate absolute geometry checks and hides the physical tolerance from the fitter; the layout docs already expect callers to map `X = 2*pi*x/L` and scale tolerances. |
| Add `clap`, `serde_json` or `sha2` | Workspace policy forbids new dependencies without explicit approval; the option surface, one fixed JSON schema and SHA-256 are small enough to implement and test in-crate. |
| Make `--formula-file` or a config file part of the first CLI | The guide asks for formula in, STEP and report out; shell quoting is sufficient and a smaller surface is easier to test and keep deterministic. |
| Fail the CLI when the STEP has more than one shell | That would make the known gyroid multi-shell finding hide the reproducible exit-criteria cell instead of reporting it; the single-solid question belongs to the geometry/assembly follow-up. |
| Put timings only in stdout and keep the report byte-deterministic | The guide asks the command to print timing statistics; keeping them in the JSON report makes the report a complete run record while tests compare everything except `timings_ms`. |
| Report `2*t/abs(grad f)` at the sheet centre surface or via a separate grid | The fitted skin faces are the actual exported surfaces and their gradients directly give the local field-offset thickness; sampling them needs no new geometry path. |

## Consequences

- One command reproduces the exit-criteria gyroid cell from a formula or
  preset, prints timing/error statistics and emits STEP plus a JSON report;
  byte determinism is asserted by tests on the same platform.
- Exit criterion 4 is satisfied for gyroid and Schwarz P; criterion 1's
  `1e-3 * L` estimated-error bound is enforced by the default fit tolerance
  and reported; criterion 3 is re-checked on the physical CLI export in the
  FreeCAD CI job. Criterion 2 remains open for real gyroid (three solids) and
  criterion 5 remains blocked for Schwarz D by P1-09; both are reported, not
  hidden.
- The CLI adds no STL/CSV/`.tpms` writer, no app viewport or export UI, no
  P1-26 preview, no P1-27 benchmarks and no P1-28 spike report.
