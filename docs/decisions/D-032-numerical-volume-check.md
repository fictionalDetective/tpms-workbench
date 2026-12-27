# D-032: Numerical volume check for real sheet cells

- **Status:** accepted (2026-12-27, user instruction to complete the deferred
  items in the P1-22 delivery report before moving on)
- **Date:** 2026-12-27
- **Deciders:** project maintainer
- **Guide:** §18.7 validation harness item 3; §18.8 P1-23; §18.9 exit criterion
  3 and trigger for volume disagreement
- **Related:** D-018, D-027, D-031, P1-18, P1-22, P1-23, P1-24, P1-25, P1-28

## Context

P1-22 validated the synthetic curved solid in FreeCAD and made CI fail on an
invalid solid. P1-23 requires the next automated check: compute the volume of
the sheet region `|f - c| <= t` independently of the B-rep pipeline and require
FreeCAD's imported volume to agree within the agreed percentage. The guide
starts at 1 percent (`§18.7`), to be tightened after real numbers are seen.

P1-18's real sheet-cell assembly produces one closed shell for Schwarz P and,
for the gyroid cell at `level = 0`, `thickness = 0.5`, three closed shells: a
genus-4 main shell plus the two closed corner pockets recorded in D-027. The
P1-22 validator deliberately requires exactly one top-level solid for the
synthetic fixture, so a real gyroid cell cannot be passed through that exact
single-solid path; volume is additive across the components.

## Decision

Add a dev-only FreeCAD numerical volume gate for real sheet cells:

- **Fixtures from the current pipeline** - a new dev-only example
  `crates/tpms-step/examples/export_sheet_fixtures.rs` runs the full traced,
  split, fitted and capped sheet pipeline for the gyroid and Schwarz P presets
  in the periodic phase cell `[0, 2*pi]^3` (`level = 0`, `thickness = 0.5`,
  fit tolerance `1e-2`, AP242) and writes `gyroid-sheet.step` and
  `schwarz-p-sheet.step` under `target/freecad-volume`. The internal fixture
  crates `tpms-field` and `tpms-trace` are dev-dependencies of `tpms-step`
  only; `write_step` and the production dependency graph are unchanged.
- **Independent numerical integral** - `tools/freecad/check_sheet_volume.py`
  computes `|f - c| <= t` on `[0, 2*pi]^3` directly from the preset formula by
  midpoint sampling on a dense `300^3` grid (configurable `--samples`, default
  300 per axis) with NumPy as shipped inside the pinned FreeCAD 26.3
  distribution. It does not call Rust tracing, fitting, B-rep or STEP code.
- **FreeCAD volume** - the script reads the STEP file, requires a top-level
  `Solid` or `Compound`, a valid and closed shape, at least one solid, and
  every solid valid, closed, positive finite volume and clean under
  `Shape.check(True)` (a raised exception is a failure). The FreeCAD volume is
  the sum of the component solid volumes. A single-solid cell and the gyroid's
  three components are both accepted by this volume gate; P1-22's single-solid
  validator is not weakened.
- **Agreed tolerance** - 1 percent relative difference between the FreeCAD
  volume and the independent grid volume for the initial gate, matching guide
  §18.7's starting value. The CLI accepts `--tolerance-percent` to make
  tightening and negative-path tests explicit.
- **Failure semantics** - the script emits one sorted JSON `FREECAD_VOLUME`
  record with preset, parameters, cell, numerical and FreeCAD volumes,
  component volumes, relative difference and failures, plus a pass/fail
  summary. Any input, read, shape, volume or tolerance failure exits nonzero.
  It catches exceptions and flushes output because `freecadcmd` exits 0 on
  unhandled Python exceptions and bypasses normal Python flush on `sys.exit`.
- **CI** - the existing `freecad` job generates both sheet fixtures with the
  current pipeline and runs the volume check for each preset after the P1-22
  validation step, so every push/PR/dispatch exercises the volume gate in
  pinned FreeCAD 26.3.0 on Ubuntu 24.04.

The agreed percentage is therefore **1 percent** for P1-23. Real observed
differences are recorded in `docs/tasks/P1-23.md`; tightening is a later
explicit decision, not an implicit edit.

## Consequences

- The real trace -> split -> fit -> B-rep -> STEP pipeline is now exercised in
  CI through real FreeCAD, not only the synthetic curved solid.
- The gyroid cell's three closed shells are visible in the volume record
  instead of being hidden by a single-volume assertion; a future one-solid
  specimen/assembly decision can build on that.
- The gate remains validation-only: no STL/CSV/`.tpms` writers, no export
  UI/CLI, no commercial-CAD claim and no real-sheet single-solid exit-criterion
  claim.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Monte Carlo only | A 300^3 midpoint grid is deterministic, fast with bundled NumPy, and directly follows the guide's first option; a fixed-seed Monte Carlo fallback was unnecessary. |
| Compute numerical volume in Rust | The check is meant to be independent of the geometry pipeline; a separate Python formula path avoids sharing evaluator/field code with the geometry under test. |
| Require the P1-22 single-solid validator for real gyroid volume | The P1-18 gyroid cell legitimately has three closed components; rejecting it would prevent the real-sheet volume gate instead of recording the topology. |
| Compare against the B-rep's own volume or control-point integral | That would not be independent and would miss a shared sign/cap bug. |
| Tighten the tolerance immediately to fit the synthetic solid | The real Schwarz P fit cell already differs by about 0.24 percent; 1 percent is the guide's starting gate and gives room for fit approximation. |
