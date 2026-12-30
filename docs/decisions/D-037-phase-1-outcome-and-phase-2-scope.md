# D-037: Phase 1 outcome, exit-criteria status and Phase 2 scope

- **Status:** accepted (2026-12-30, under the user's instruction to complete the
  deferred Phase 1 items and limits in order)
- **Date:** 2026-12-30
- **Deciders:** project maintainer (delegated to the agent for this task;
  evidence in the P1-28 report)
- **Guide:** §17; §18.8 P1-28; §18.9 exit criteria and contingency triggers;
  §19 Phase 2 scope; §24 performance budgets
- **Related:** D-004, D-011, D-027, D-032, D-033, D-034, D-036, P1-00..P1-28

## Context

P1-28's done criterion is "Report merged; Phase 2 scope confirmed or
adjusted". The consolidated evidence is the
[P1-28 Phase 1 spike report](../reports/P1-28-phase-1-spike-report.md).
Guide §18.9 lists six exit criteria (all required) and contingency triggers,
including "total spike effort passes 1.5 times the estimate" -> fallback (c)
(mesh-first v0.1).

P1-00 through P1-27 are implemented and gated. Four of the six Phase 1 exit
criteria are met:

- criterion 1 (gyroid max estimated error at most `1e-3 * L`): gyroid
  `0.009773441 mm <= 0.01 mm` at `L = 10 mm`, `c = 0`, `t = 0.5 mm`;
- criterion 3 (FreeCAD volume vs independent numerical volume): 1 percent
  agreement gate, gyroid `0.027517 %` and Schwarz P `0.010434 %` at
  `L = 10 mm`;
- criterion 4 (one `tpms-cli` command reproduces the cell and the export is
  byte-deterministic): repeated exports are byte-identical per platform and
  build; Windows and Linux bytes differ only by floating-point formatting;
- criterion 6 (spike report, ADR-004 and interop matrix merged): this
  decision accompanies the report, the D-004 finalisation and the P1-24
  interop matrix.

Two criteria are **not** met:

- criterion 2 (single valid solid in FreeCAD and a commercial CAD system with
  no healing) is open for the gyroid exit-criteria cell: P1-18/D-027 produce
  three genuine closed components (genus-4 main shell plus two corner
  pockets). The synthetic curved solid and Schwarz P import as one solid each
  with no healing; the gyroid does not.
- criterion 5 (same pipeline works for Schwarz P and Schwarz D) is met for
  Schwarz P and open for Schwarz D: it passes the P1-08 layout builder and
  P1-10 validator (two genus-1 components) but fails the P1-09 split with
  `CentreProjection::Runaway` under default options and `SheetJump` (ratio
  about 91) with `max_step = 4.0`. `tpms-cli --preset schwarz-d` exits 1
  with no partial output.

## Decision

**Record Phase 1 as substantially complete but not exit-criteria complete,
carry the two open criteria into Phase 2 as explicit gating work, and confirm
the guide §19 v0.1 scope with the adjustments below.**

1. **Exit-criteria status is recorded honestly, without a waiver.** Criteria
   1, 3, 4 and 6 are met; criteria 2 and 5 remain open as stated in the
   P1-28 report. No document may describe all six criteria as met until the
   two carry-overs close.
2. **Phase 2 scope confirmed.** The Phase 2 contract is guide §19 and
   [`docs/purpose.md`](../purpose.md): Uniform, Gradient and Heterogeneous
   modelling environments; target relative density; true uniform thickness
   gated by P2-00; STEP, STL, CSV and `.tpms` exports; preview and
   inspection; engine, backends and UI; signed installer. P2-00's card
   (`docs/tasks/P2-00-uniform-thickness-spike.md`) remains the first Phase 2
   gate before the Phase 2 task table is written, with its pre-recorded
   fallback to labelled nominal field-offset thickness or STL-only true
   thickness (D-011).
3. **Carry-over A (exit criterion 2, gyroid single solid).** Resolve the
   P1-18 corner-pocket topology by a documented specimen or topology decision
   (for example a different thickness/level specimen or an explicit
   multi-body sheet decision) before any claim of a single-solid gyroid
   specimen or of Phase 1 criterion 2. Until then reports and UI must keep
   `solid_bodies` / `single_solid` visible; the existing multi-body compound
   contract (D-008) already permits validated multiple bodies.
4. **Carry-over B (exit criterion 5, Schwarz D).** Unblock the Schwarz D
   split through a new layout decision (revised centre/interior-curve
   convention or fallback (b), mesh-derived layout with exact projection)
   before Schwarz D is offered in fitted or exported modes. D-004 stays
   accepted for gyroid and Schwarz P; D-018/D-019 stay unchanged. Schwarz D
   remains available in the raymarched preview.
5. **Fixed benchmark runner.** Provision a dedicated fixed or self-hosted
   benchmark runner for the nightly criterion check. Until then the
   GitHub-hosted Ubuntu workflow is a runner-class smoke alarm with a 10
   percent threshold (observed same-code spread spans about a factor of two
   on `assemble_sheet`, D-036). The Windows reference baseline remains the
   local fixed-host comparison.
6. **Performance budgets.** Use the measured `docs/performance.md` baselines
   for the geometry pipeline; leave §24 rows for unbuilt features explicitly
   provisional until their owning tasks measure them.
7. **Manual P0 items remain external actions.** Clean-VM lifecycle form
   (P0-22/P0-23), code signing/SBOM, GPU-less/AMD-only hardware matrix and
   native AV dumps remain user/external-dependent and are not absorbed into
   Phase 2 silently.
8. **Effort trigger.** Guide §18.9's 1.5x trigger (about 61 developer-days
   estimated, 91.5 at 1.5x) cannot be evaluated in developer-days because
   Phase 1 was executed by an AI agent under maintainer direction from
   2026-12-19 to 2026-12-30 (12 calendar days) and no human developer-day
   ledger exists. Calendar time is far below the budget and no technical
   trigger fired, so fallback (c) (mesh-first v0.1) is **not invoked** on the
   recorded evidence. If the maintainer's own developer-day accounting later
   exceeds 1.5 times the estimate, fallback (c) must be re-evaluated as guide
   §18.9 requires.
9. **Next order.** P1-28 is the last Phase 1 task. Next are P2-00
   (true-thickness spike) and the app export UI plus STL, CSV and `.tpms`
   writers (D-009), with carry-overs A and B scheduled before claims that
   depend on them.

## Consequences

- The project can start Phase 2 without pretending the Phase 1 exit criteria
  are fully satisfied; the two open criteria are tracked in this record, the
  P1-28 report, the README and the ledger.
- The exact-field B-rep path stays the chosen architecture; fallback (b) is a
  contingency for Schwarz D, and fallback (c) remains on record.
- D-004 (patch layout) is finalised for the gyroid and Schwarz P cells;
  Schwarz D's revisit trigger has fired and needs its own decision record or
  amendment during Phase 2.
- No production code, public API, file format, tolerance or dependency
  changes in this decision; the export UI, STL/CSV/`.tpms` and P2-00 remain
  future work.
- Revisit when a specimen/topology decision closes criterion 2, when a
  Schwarz D split decision closes criterion 5, when a fixed benchmark runner
  exists, or when the maintainer's developer-day accounting changes the
  effort-trigger result.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Declare all six exit criteria met | False: gyroid exports three solids (both CAD systems) and Schwarz D fails the split with a typed error. |
| Waive criterion 2 and call the three-solid gyroid acceptable | Conflicts with guide §18.9 and D-033's explicit no-waiver finding; a multi-body specimen may be a valid decision later, but it must be documented as such, not silently waived. |
| Invoke fallback (c), mesh-first v0.1, now | The exact-field B-rep path passes error, volume, determinism and interoperability checks for gyroid and Schwarz P; no technical trigger fired, and the 1.5x trigger has no human developer-day ledger showing it exceeded (12 calendar days elapsed). |
| Pause all Phase 2 work until criteria 2 and 5 close | The open items are isolated to one preset (Schwarz D) and one specimen/topology question (gyroid corner pockets); P2-00, export writers, engine and UI work do not depend on them, and they are tracked as explicit carry-overs. |
| Narrow v0.1 to gyroid only | Schwarz D is one of the four presets and part of the §19 scope; hiding it would drop a documented capability instead of tracking the split limitation. |
| Adjust Phase 2 to drop B-spline STEP export | Not supported by the evidence: exact B-rep export works end to end for two presets and is the product's technical differentiator (D-003, D-004). |
