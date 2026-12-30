# D-004: Patch layout strategy — section curves, n-gon split, Coons–Newton patches

- **Status:** accepted (2026-12-19); finalised after the Phase 1 spike (2026-12-30,
  P1-28)
- **Date:** 2026-12-19
- **Deciders:** project maintainer (delegated to the agent for this task; evidence in
  the report)
- **Guide:** §5 decision log — D-001 "Patch layout strategy"; §17.1–17.2; §18.1
  (leading hypothesis, fallbacks); §18.4 (tracing, Coons–Newton sampling); §18.8 P1-00
  and P1-28 ("ADR-004 (patch layout)"); §18.9 exit criterion 6
- **Evidence:** [P1-00 layout experiment report](../reports/P1-00-layout-experiment.md),
  code in `experiments/p1-00-layout/`, transcript
  `experiments/p1-00-layout/out/verify.txt`, summary data
  `experiments/p1-00-layout/out/results.json`; final
  [P1-28 Phase 1 spike report](../reports/P1-28-phase-1-spike-report.md)

> **Numbering.** The guide names this decision both **D-001** (§5 decision log and
> §18.1 "decision gate D-001") and **ADR-004** (§18.8 P1-28, §18.9 exit criterion 6). In
> this repository `docs/decisions/D-001-rust-first.md` is already the Phase 0 ADR from
> P0-05, so this record takes the next free number, **D-004**, and answers to both guide
> names. The mapping is kept in [`docs/decisions/index.md`](index.md).

## Context

The hardest part of turning an implicit TPMS (`f = c`) into a watertight B-rep is not
fitting a patch — it is **dividing the surface into patches whose boundaries are shared
curves by construction**. A patch that is a height field over `xy` next to one over `yz`
has boundaries that cannot be made to match after independent projection; loosely
sewing patches afterwards is the failure mode the design exists to avoid (guide §18.1).
So Phase 1 opens with a time-boxed experiment (P1-00) on one gyroid unit cell before any
fitting code is written.

Question: does the leading hypothesis hold for one gyroid cell — **section curves on the
coordinate cut planes, n-gon splitting through face centres, and Coons–Newton patch
sampling** — with disc faces, shared boundaries, no folds and Newton convergence?

Options considered:

1. **Trimmed heightfield patches** (fallback a) — needs parameter-space trim curves and a
   more complex STEP writer.
2. **Mesh-derived quad layout with exact projection** (fallback b) — mesh gives topology
   only, every vertex and edge projected onto the field.
3. **Dense mesh export** (fallback c) — ship v0.1 as STL/3MF and defer B-spline export.
4. **Leading hypothesis** — cut planes at `0, 1/2, 1`; trace section curves once; faces
   are the regions between them; split each n-gon through a centre point and interior
   curves to the edge midpoints; sample each quad with a Coons blend of its four
   boundary curves and project by Newton.

## Criteria

Fixed from guide §18.1/§18.4 for this experiment (not relaxed after the results were
seen):

1. Planar graph of section curves with disc faces, each edge used by exactly two faces,
   Euler characteristic matching the surface genus.
2. Every face splits into quads through a centre and interior curves that stay on the
   same sheet (no jump between consecutive samples).
3. Every quad's Coons–Newton grid has **no folded cells**, and shared boundaries are the
   same curves.
4. Newton projection reaches `|f − c| / |∇f| < 1e-10·L`.
5. Total patch area agrees with an independent estimate of the level-set area.

## Evidence

P1-00, throwaway Python + NumPy prototype on the gyroid torus cell `[0,1)³`, `L = 1`,
`c = 0` (2026-12-19):

- **Graph:** cut planes `x, y, z ∈ {0, 1/2}` → 8 vertices `{0, 1/2}³` (degree 6), 24
  traced arcs (length 0.577247 each, max traced `|f|/|∇f|` = 7.8×10⁻¹⁵), **8 hexagonal
  faces**, `V − E + F = 8 − 24 + 8 = −8` → **genus 5**. An independent voxel check of the
  level set gives χ = −8 (genus 5) at N = 24…96. Each edge is used once per direction by
  two faces.
- **n-gon split:** 8 hexagons × 6 = **48 quads**; 48 interior curves (121 projected
  samples each, max step/median ratio 1.072 → no sheet jump); sibling quads share the
  same interior curves bit-identically (gap 0.0), faces share edge half-arcs to
  4×10⁻¹⁶.
- **Coons–Newton:** 48 × 16×16 = **12,288 cells, 0 folds**; min scaled Jacobian
  **0.8552** (per-quad minima 0.8552–0.8556); max Newton residual **9.8×10⁻¹³**; no
  degenerate cells; all patches one orientation; grid corners are the split points.
- **Area:** patch sum at 33×33 = 3.091691; independent marching-tetrahedra
  extrapolation = 3.091674 (0.002 % apart).
- **Negative control:** swapping two interior boundary sides of one quad yields 30 folded
  cells, min scaled Jacobian −0.999 — the fold detector fires.

## Decision

**Adopt the leading hypothesis** — cut-plane section curves + rotation-system face
tracing + n-gon split through a projected face centre and edge midpoints + Coons–Newton
sampled quads — as the patch layout strategy for the geometry spike, and proceed to
P1-07/P1-08/P1-09 (tracer, layout builder, split) and P1-12/P1-13 (curve fitting,
Coons–Newton sampler) on this layout.

No fallback is triggered for the gyroid cell. Fallbacks (a), (b), (c) stay on the record
as the contingency path if later presets or the capped sheet solid fail their checks
(guide §18.9 triggers).

## Consequences

- Shared geometry is a curve traced once and reused, so watertightness comes from
  construction, not from a sewing step. Section curves on the cell faces are also what
  the cap faces of the sheet solid need (P1-18).
- The natural faces of the cut-plane graph are hexagons; the centre split is load-bearing
  (48 quads), not optional. All 48 quads are congruent by symmetry, so the layout has a
  wide quality margin and does not motivate adaptive refinement (D-005) on this cell.
- The prototype is throwaway (Python/NumPy, not in the cargo workspace or the gate):
  the Rust `tpms-trace`/`tpms-fit` code must reproduce the behaviour with tests, its own
  vertex-arrival rule and its documented orientation convention.
- Sampling here was on traced polylines, not fitted B-splines; boundary control-point
  identity and the `eps = 1e-3·L` fit error are still to be shown by P1-12…P1-16.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Trimmed heightfield patches (fallback a) | Not needed: the leading hypothesis produced disc faces, shared boundaries and fold-free quads on the gyroid cell; trimmed patches add trim curves and a more complex STEP writer |
| Mesh-derived layout, exact projection (fallback b) | Not needed for the gyroid cell; kept as a contingency if another preset's cut-plane graph fails (P1-08/P1-10) |
| Dense mesh export, B-splines later (fallback c) | Not needed and would abandon the exact-field B-rep goal for v0.1 |

## Phase 1 outcome (P1-28 finalisation, 2026-12-30)

The leading hypothesis was carried from the throwaway P1-00 prototype through
the production Rust pipeline (P1-01..P1-27); the consolidated evidence is the
[P1-28 Phase 1 spike report](../reports/P1-28-phase-1-spike-report.md).

- **Confirmed for gyroid and Schwarz P.** The periodic cut-plane layout,
  n-gon split, Coons–Newton sampling, fixed-boundary B-spline surface fit and
  closed sheet-cell B-rep work end to end. The validated gyroid middle-surface
  layout is one component (V 8 / E 24 / F 8, `chi = -8`, genus 5, 8 hexagons
  to 48 quads); Schwarz P is one component (V 12 / E 24 / F 8, `chi = -4`,
  genus 3, 48 quads). At the physical exit-criteria cell (`L = 10 mm`,
  `c = 0`, `t = 0.5 mm`) the max estimated fit error is `0.009773441 mm` for
  gyroid (`<= 0.01 mm`) and `0.002015784 mm` for Schwarz P; closed sheet cells
  pass the independent 1 percent volume gate (`0.027517 %` gyroid, `0.010434 %`
  Schwarz P), import into FreeCAD 26.3.0 and SOLIDWORKS 2021 SP5.1, and are
  byte-deterministic per platform (P1-23..P1-25, D-032..D-034). No fallback
  (a), (b) or (c) was needed for these cells.
- **Gyroid single solid remains a topology finding, not a layout failure.**
  The gyroid sheet cell is one main shell plus two corner pockets (3 closed
  solids, 2 after a block cut) in both CAD systems. D-027 records the pocket
  geometry; guide §18.9 exit criterion 2 stays open for the gyroid specimen
  and is carried into Phase 2 as D-037 carry-over A. This does not change the
  accepted layout strategy.
- **Schwarz D triggered the layout revisit.** D-004 stays accepted for gyroid
  and Schwarz P, but Schwarz D's large triangular faces fail the n-gon split
  under the D-018 centre convention: `CentreProjection` (`Runaway`, Newton
  step `3.0 > max_step = pi/2`) with defaults and `SheetJump` (step ratio
  about 91, limit 4.0) with `max_step = 4.0`; `tpms-cli --preset schwarz-d`
  exits 1 with no partial output (P1-09, P1-18, P1-25). A revised centre or
  interior-curve convention, or fallback (b) (mesh-derived layout with exact
  projection), needs a new decision record (or an amendment to D-018) in
  Phase 2; D-037 records this as carry-over B.
- **Fallback status.** Fallback (a) (trimmed heightfield patches) and fallback
  (c) (dense mesh export) are not invoked; the 1.5x effort trigger has no
  human developer-day ledger and calendar time is far below it (D-037).
- **Revisit-trigger status after P1-28:** the Schwarz D split is the one open
  revisit from the list below; the gyroid cap/pocket finding is a specimen
  and topology question (D-027/D-033/D-037), not a patch-seam or CAD-importer
  rejection; FreeCAD and SOLIDWORKS accept every emitted file with clean
  diagnostics.

## Revisit if

- A preset (Schwarz P, Schwarz D, Neovius) or the capped finite-cell sheet fails the
  layout validator (P1-08…P1-10) or needs additional cut planes.
- The fitted patches cannot reach `eps = 1e-3·L` within the control-point budget
  (check layout quality first, then fallback triggers of guide §18.9).
- The B-rep is valid in Rust/Fit but rejected by FreeCAD or the commercial CAD importer
  at the C0 patch seams.
