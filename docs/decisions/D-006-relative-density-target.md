# D-006: Relative density is a target input in every mode

- **Status:** accepted
- **Date:** 2026-12-19
- **Deciders:** project maintainer
- **Guide:** §5 D-011; §19 (v0.1 scope); §20; §24; §29
- **Evidence:** [Purpose, scope and traceability](../purpose.md)

> **Numbering.** Guide §5 calls this decision **D-011**. In this repository the next
> free number after D-005 is **D-006**; the mapping is kept in
> [`docs/decisions/index.md`](index.md).

## Context

The guide treated relative density as a measured volume fraction: the user set a level
and a field-offset thickness, and the Inspector reported the resulting porosity. The
product purpose lists relative density beside wall thickness as a property the user
configures. For architected materials, target density is usually the design intent, and
wall thickness is the means of reaching it.

## Decision

Relative density is a first-class target in Uniform, Gradient and Heterogeneous modes.
The application calibrates thickness or level per cell/region to meet the target within
a stated tolerance, then reports both the target and the achieved relative density. The
calibration is a deterministic job with a bounded iteration count and a typed failure
when the target is infeasible. The UI never shows only a nominal value.

## Consequences

- The engine gains a density-calibration stage and a volume-fraction estimator.
- The Inspector and CSV records carry target density, achieved density, tolerance and
  the calibrated thickness/level.
- A target that cannot be met (too thin, self-intersecting offset, or outside the
  allowed range) is reported as a value with a suggested range, not a panic.
- Density and thickness are coupled: the user chooses which one is the driver, and the
  other is reported as achieved.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Report density only | Does not match the stated purpose and forces trial-and-error design |
| Target density only in Uniform mode | Inconsistent product behaviour across the three environments |
| Solve density by scaling thickness without validation | Can create self-intersecting or unmanufacturable walls; hides infeasibility |
