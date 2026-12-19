# D-009: STL from validated B-rep, versioned CSV, and a v1 project archive

- **Status:** accepted
- **Date:** 2026-12-19
- **Deciders:** project maintainer
- **Guide:** §5 D-014; §19; §29; §41
- **Evidence:** [Purpose, scope and traceability](../purpose.md)

> **Numbering.** Guide §5 calls this decision **D-014**. In this repository it is
> **D-009**; the mapping is kept in [`docs/decisions/index.md`](index.md).

## Context

The guide committed to STEP and mentioned mesh export only as a fallback. The product
purpose requires STL, CSV and project archives alongside STEP. Exporting the preview
mesh as STL would let a user mistake an unvalidated tier for the engineering result.

## Decision

- **STL** is tessellated from the validated B-rep at a user-visible chordal tolerance,
  written as binary STL in millimetres, and checked for watertightness per shell. The
  preview mesh is never silently exported as the engineering result.
- **CSV** exports versioned, deterministic records: specimen parameters, per-cell/region
  metrics, target and achieved density, thickness statistics, fit error, validation
  results and export metadata. Column order and float formatting are fixed and tested.
- **Project archive** is a `.tpms` RON file with an explicit version from v1, migration
  functions, autosave/recovery, and a golden-file test per released version. The v1
  schema is defined in Phase 2; Phase 3 extends it for plugins.

## Consequences

- A tessellator and STL writer are added to the export path, with tests for shell
  closure, orientation and units.
- CSV schema changes require a version bump and a golden file.
- The project file becomes the reproducibility record for a specimen; it stores the
  mode, distributions, regions, targets, tolerances and validation summary.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| STL from the preview mesh | Fast but unvalidated; hides the tier distinction the guide insists on |
| CSV as an afterthought | Engineering workflows need stable, testable columns and units |
| Project format deferred to Phase 3 | v0.1 cannot be reproducible or test save/reopen without it |
