# P2-00 - Uniform-thickness feasibility spike

Guide: §18.3 (field-offset baseline) · §19 (v0.1 scope) · §20 (contracts) ·
§24 (budgets) · §29 (thickness controls) · Role GEO · 5-10 developer-days (time-boxed) ·
Depends on P1-15, P1-23 · Status: **complete (2026-01-02)** - all pre-recorded
criteria pass on the constant and linear cases; candidate 3 hybrid chosen; no
fallback selected. Evidence:
[P2-00 thickness experiment report](../reports/P2-00-thickness-experiment.md),
`experiments/p2-00-thickness/verify/verify.txt` (29/29 checks), D-011 addendum.

## Goal

Decide whether v0.1 can ship **true physical wall thickness** in all three modelling
modes, including a spatially varying target `t(x)`, without a Boolean union or a
mesh-to-NURBS conversion. The spike compares candidate constructions on the fitted gyroid
cell, measures thickness error and topology, and produces a decision record. If it fails,
the fallback is nominal field-offset thickness with explicit labelling, or STL-only true
thickness with STEP nominal.

The criteria below are written **before** the experiment, as required by the decision
log.

## Inputs

- The P1-15 fitted gyroid cell and its B-rep, with a known field and gradient.
- A constant target thickness, for example `t = 0.3 mm` on a `10 mm` cell, and a linear
  `t(x)` case across the cell to exercise gradient mode.
- A thickness tolerance, for example `max(0.02 mm, 2 % of target)`, recorded before the
  run.
- The P1-23 independent volume check and the FreeCAD import script.

## Candidate constructions

1. **Normalised-distance shell.** Define `d(p) = (f(p) - c) / abs(grad f(p))` and take
   `abs(d) <= t/2`. This is a first-order distance field; it is cheap and stays in the
   field/level-set world, but it is not exact near high curvature.
2. **Normal-projected offset sampling plus B-spline fitting.** Sample the fitted surface,
   offset each sample along the surface normal by `t/2`, fit the offset samples with the
   existing B-spline fitter, and trim at self-intersections. This is closer to a CAD
   offset surface, but the offset of a polynomial B-spline is not polynomial.
3. **Hybrid.** Use the normalised-distance field to seed and trim the offset sampling,
   then fit; keep the field representation for preview and the B-rep for export.

The spike may add a fourth candidate if the evidence justifies it, but the acceptance
criteria do not change after the run.

## Acceptance criteria

The spike passes only if **all** of these hold on the constant-thickness cell and the
linear `t(x)` case:

| Check | Criterion |
| --- | --- |
| Thickness accuracy | Measured min/mean/max and maximum absolute error against the target are within the pre-recorded tolerance |
| Self-intersection | No offset self-intersections; any region where the target exceeds the local curvature limit is reported with a feasible range |
| Shell topology | Closed, manifold, consistently oriented shell; every edge used exactly twice |
| STEP validity | Exported STEP imports into FreeCAD as a valid solid/compound with no healing |
| STL validity | Tessellated STL is watertight per shell and uses millimetres |
| Density consistency | Relative density computed from the shell agrees with the independent volume check within the stated tolerance |
| Determinism | Repeated runs with the same inputs produce the same measured values and byte-identical STEP/STL for the fixed backend |
| Cost | Construction and fit fit the §24 provisional budget, or the overrun is recorded with a revised estimate |

## Deliverables

- `experiments/p2-00-thickness/` (throwaway prototype, not in the cargo workspace) with
  the comparison script, seeded inputs and `verify` transcript.
- A report at `docs/reports/P2-00-thickness-experiment.md` with figures: thickness error
  map, section through the wall, self-intersection check and a STEP/STL validation table.
- A decision record updating D-011 (true thickness) with the chosen construction or the
  fallback.
- A revised Phase 2 estimate and task table entry for the offset-shell work.

## Fallback

If the criteria fail, record which criterion failed and choose one of:

1. **Nominal field offset** - keep `abs(f - c) <= t`, label thickness as nominal, show
   measured min/mean/max, and state that physical thickness is not uniform.
2. **STL-only true thickness** - generate true-thickness shells as meshes for STL and
   keep STEP on the nominal field offset, with a clear tier/format warning.
3. **Defer** - ship v0.1 without true thickness and make it a v0.1.x/v0.2 feature.

No fallback is applied silently. The purpose page and the UI copy are updated with the
result.

## Known limits to record

- Offset surfaces can self-intersect when `t/2` exceeds the smallest radius of
  curvature; the spike must measure this, not assume it away.
- Variable `t(x)` makes the offset distance a function of position; the spike covers only
  a linear case, not arbitrary maps.
- The spike does not prove manufacturability, only geometric validity and thickness
  accuracy.
- If the chosen construction needs a new dependency for offsetting or Boolean
  operations, that is a separate approval and is out of scope for the spike.
