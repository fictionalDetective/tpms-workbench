# D-038: STEP schema choice — AP242 default with AP214 selectable

- **Status:** accepted (2026-12-30, under the user's instruction to complete the
  deferred Phase 1 items and limits in order)
- **Date:** 2026-12-30
- **Deciders:** project maintainer (delegated to the agent for this task;
  evidence in the P1-24 interop matrix)
- **Guide:** §5 decision log D-006 ("STEP schema: AP242 versus AP214", decided
  from interop matrix results at the end of Phase 1); §18.6; §18.8 P1-20,
  P1-24, P1-28; §18.9 exit criterion 2
- **Related:** D-028, D-029, D-030, D-031, D-033, D-034, P1-19..P1-25,
  [`docs/interop-matrix.md`](../interop-matrix.md)

## Context

Guide §5 lists "STEP schema: AP242 versus AP214" as a decision to settle at
the end of Phase 1 from the interop matrix results. P1-19/P1-20 implemented
both schemas in the dependency-free writer (`StepSchema::Ap242` with
`AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF`, the default, and
`StepSchema::Ap214` with `AUTOMOTIVE_DESIGN`; D-028, D-029), P1-21 pinned
full-text snapshots of both, P1-22/P1-25 expose both in the free-CAD CI and
`tpms-cli --schema ap242|ap214`, and P1-24 opened the same synthetic curved
solid exported in both schemas in SOLIDWORKS Premium 2021 SP5.1 and FreeCAD
26.3.0.

The interop matrix shows no functional difference between the two schemas on
that solid:

| File | SOLIDWORKS 2021 SP5.1 | FreeCAD 26.3.0 | Import Diagnostics |
| --- | --- | --- | --- |
| `curved-ap242.step` | 1 solid, volume `1049.9993433 mm^3`, area `603.5120308 mm^2`, block cut succeeds | 1 solid, volume `1050.0 mm^3`, area `603.5156713 mm^2`, block cut succeeds | no faulty faces or gaps, no healing |
| `curved-ap214.step` | 1 solid, volume `1049.9993433 mm^3`, area `603.5120308 mm^2`, block cut succeeds | 1 solid, volume `1050.0 mm^3`, area `603.5156713 mm^2`, block cut succeeds | no faulty faces or gaps, no healing |

The real gyroid and Schwarz P sheet cells in the matrix and the `tpms-cli`
exit-criteria exports use the default AP242 schema.

## Decision

**Keep AP242 as the default STEP schema for every export and keep AP214 as a
selectable option.**

In practice:

- `StepSchema::Ap242` / `StepOptions::default().schema` and the CLI's
  `--schema ap242` remain the default for library, fixtures and `tpms-cli`.
  `tpms-cli --schema ap214` (or `StepOptions` with `StepSchema::Ap214`)
  remains supported and documented.
- Both schema headers, protocol metadata and snapshots stay tested; the
  interop matrix remains the evidence for both.
- No code, format, tolerance or dependency change is needed by this record;
  it closes the guide §5 D-006 decision with the P1-24 evidence.

## Consequences

- Consumers receive AP242 unless they explicitly ask for AP214.
- Nothing is removed: AP214 remains one option away for automotive-schema
  consumers, and the existing tests and snapshots already cover it.
- The decision is scoped to the entity subset the writer emits (the guide
  §18.6 subset plus the unit/context/product structure of D-029); it is not
  a claim that arbitrary AP242 or AP214 constructs are supported.
- Revisit if a commercial CAD tool shows a schema-specific import defect, or
  if a future requirement needs AP242 semantic PMI or AP214 constructs.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Default to AP214 | No advantage in the interop evidence: both schemas gave identical solid counts, volumes, areas, diagnostics and Boolean cut results in SOLIDWORKS and FreeCAD; AP242 is the current managed model-based standard and is already the default in the writer and CLI. |
| Remove AP214 and support AP242 only | Would drop the documented `--schema ap214` option and the P1-24 AP214 evidence for no measured gain; both schemas share the same writer and tests. |
| Defer the schema decision past Phase 1 | Guide §5 explicitly schedules the decision at the end of Phase 1 from the interop matrix results, which are now recorded. |
