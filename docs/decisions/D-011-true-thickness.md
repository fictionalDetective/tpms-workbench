# D-011: True uniform thickness, gated by the P2-00 spike

- **Status:** accepted (2026-12-19); P2-00 gate passed (2026-01-02), no
  fallback selected; production implementation assigned to P2-04
- **Date:** 2026-12-19
- **Deciders:** project maintainer (delegated to the agent for P2-00; evidence
  in the report)
- **Guide:** §5 D-016; §18.3; §19; §20; §24; §29
- **Evidence:** [Purpose, scope and traceability](../purpose.md),
  [P2-00 thickness experiment report](../reports/P2-00-thickness-experiment.md),
  `experiments/p2-00-thickness/` (prototype, `seeds.json`, `verify/verify.txt`)

> **Numbering.** Guide §5 calls this decision **D-016**. In this repository it is
> **D-011**; the mapping is kept in [`docs/decisions/index.md`](index.md).

## Context

The guide's sheet solid is `abs(f - c) <= t`, where `t` is a field offset. The physical
wall thickness is approximately `2t / abs(grad f)`, so it varies across the surface. The
product purpose lists wall thickness as a consistent geometric property. True uniform
thickness requires offset surfaces, which are not TPMS level sets, may self-intersect in
high-curvature regions, and are not exactly representable as polynomial B-splines.

## Decision

v0.1 targets **true physical wall thickness** in all three modes, including a spatially
varying target `t(x)`. Because this is a new high-risk geometry workstream, it is gated
by **P2-00**, a 5-10 day spike with criteria written before the experiment:

- compare a normalised-distance shell, normal-projected offset sampling with B-spline
  fitting, and a practical hybrid;
- measure thickness error, self-intersections, shell closure, STEP validity in FreeCAD
  and STL watertightness;
- accept only if the stated tolerance is met on a constant-thickness cell and a linear
  `t(x)` case.

If the spike fails, the fallback is **nominal field-offset thickness with explicit UI
labelling**, or **STL-only true thickness with STEP nominal**. The fallback is a recorded
product decision; it is never a silent downgrade. The guide and task table are updated
with the spike result before Phase 2 implementation proceeds.

## Consequences

- Phase 2 gains an offset-shell construction, thickness validation and a new set of
  tolerances.
- The UI shows measured min/mean/max thickness and whether the model is true-thickness
  or nominal fallback.
- The Phase 2 estimate is re-baselined after P2-00; v0.1 dates are not fixed before it.
- If true thickness is infeasible for some regions, the app reports the feasible range
  and refuses to claim compliance.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Keep field-offset thickness only | Does not meet the stated purpose; already the guide's known limitation |
| True thickness in Uniform mode only | Inconsistent across the three environments and still leaves gradient/hetero misleading |
| Implement offset shells without a spike | Highest risk of late rework; the criteria would be written after seeing results |

## P2-00 outcome (2026-01-02)

The gating spike
([`P2-00-uniform-thickness-spike.md`](../tasks/P2-00-uniform-thickness-spike.md),
[report](../reports/P2-00-thickness-experiment.md)) passed **all**
pre-recorded acceptance criteria on the seeded gyroid cell (`L = 10 mm`,
`c = 0`, fit tolerance `0.01 mm`): constant `t = 0.30 mm` and linear
`t(x) = 0.20 + 0.02 x mm`, thickness tolerance `max(0.02 mm, 2 %)`, STL
chordal tolerance `0.03 mm`, 300^3 independent midpoint volume at the 1 %
gate, FreeCAD 26.3.0 without healing, and repeated-run determinism
(`verify/verify.txt`, 29/29 checks).

- **No fallback is selected.** v0.1 still targets true physical wall
  thickness in all modes, including spatially varying `t(x)`. The recorded
  fallbacks (nominal field offset with explicit labelling; STL-only true
  thickness with nominal STEP) remain documented contingencies only.
- **Accepted construction: candidate 3 hybrid.** Use the normalised-distance
  field `d = f / ||grad f||` (`|d| <= t/2`, traced as
  `g = f^2 - (t/2)^2 ||grad f||^2 <= 0`) to trace/seed the shell, sample the
  normal-projected offset of the fitted skin, and refit each skin patch with
  fixed boundary curves and fixed knots, with edge curves constrained to the
  cap/source planes. Keep the field for preview, feasibility checks and
  thickness measurement and the B-spline B-rep for export. No Boolean union
  and no new dependency are needed.
- **Rejected for standalone production:** candidate 1's field shell and
  direct control-net continuation are kept only as reference/fallback paths
  (linear direct max thickness error `0.006688 mm` vs `0.004400 mm` for
  candidate 3; exact-field first-order bias `0.001176-0.002739 mm`).
  Candidate 2 (standalone offset fit with trimming) was rejected before a
  full B-rep build because trimming needs a general kernel/new dependency;
  its sampling step is retained in candidate 3.
- **Feasibility guard is mandatory.** Sample the mid-surface curvature,
  report the feasible symmetric thickness range (`t < 2 R_min`; sampled
  gyroid `kappa_max = 0.544139 1/mm`, `R_min = 1.837765 mm`, feasible
  `t < 3.675531 mm`) and refuse targets outside it with a typed error. Never
  claim compliance outside the feasible range; the P2-00 limit is a seeded
  sample, not a proof.
- **Recorded limits and follow-ups.** P2-00 covers one gyroid cell with
  constant and linear-in-`x` targets only; linear `t(x)` is non-periodic and
  was reached by topology continuation from the constant cell; STL at
  `0.01`/`0.02 mm` hits an `f32` planar-cap sliver rejection (seeded
  transcript uses `0.03 mm`); the measured construction+fit baseline is about
  `30 s` per cell single-threaded, an overrun of the 24 "a few seconds"
  initial goal recorded with a revised estimate. All of these are production
  acceptance items in
  [`P2-04-true-thickness-shell.md`](../tasks/P2-04-true-thickness-shell.md)
  (12-16 developer-days; revised Phase 2 estimate 145-165 developer-days
  while P2-04 is open).
- **Gating status.** The `TrueUniform` refusal in `tpms-engine`/`tpms-app`
  stays in place until P2-04 lands; P2-00 itself changes no production code.
  Gyroid corner pockets (three closed solids) remain a specimen/topology
  question under D-037 carry-over A, not a P2-00 failure.

## Revisit if

- A supported family, arbitrary `t(x, y, z)` or multi-cell specimen violates
  the thickness tolerance, the curvature feasibility guard or the closed
  manifold contract after P2-04; then record the failing case and select one
  of the recorded fallbacks explicitly.
- A production target cannot meet the 24 cost goal after P2-04; record the
  overrun and update the performance baseline and estimate.
