# D-011: True uniform thickness, gated by the P2-00 spike

- **Status:** accepted, gated by P2-00
- **Date:** 2026-12-19
- **Deciders:** project maintainer
- **Guide:** §5 D-016; §18.3; §19; §20; §24; §29
- **Evidence:** [Purpose, scope and traceability](../purpose.md), P2-00 report (to be
  written)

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
