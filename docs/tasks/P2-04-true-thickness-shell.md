# P2-04 - True-thickness offset-shell productionisation (candidate 3 hybrid)

Guide: 18.3, 19, 20, 24, 29.7; 18.8 P2-00
Depends on: P2-00, P2-02
Decisions: [D-011](../decisions/D-011-true-thickness.md) (updated by the P2-00
addendum), [D-008](../decisions/D-008-multi-body-assembly.md),
[D-027](../decisions/D-027-planar-caps-and-closed-sheet-cells.md),
[D-032](../decisions/D-032-numerical-volume-check.md),
[D-039](../decisions/D-039-export-exchange-layer.md)
**Status: planned (card written from the P2-00 outcome, 2026-01-02).**
**Estimate: 12-16 developer-days** (revised Phase 2 offset-shell entry; see
the [P2-00 report](../reports/P2-00-thickness-experiment.md)).

## Goal

Replace the P2-00 throwaway prototype and the `TrueUniformPending` refusal
with the accepted candidate 3 hybrid in production: true physical wall
thickness in Uniform and Gradient modes (and per-region targets in
Heterogeneous compounds), including `t(x)`. Keep the normalised-distance
field for preview, feasibility guards and thickness measurement, and build
the export B-rep by normal-projected offset sampling and fixed-boundary,
fixed-knot B-spline refit on the existing layout topology.

This task does not add a Boolean union, a general self-intersection trimmer,
a new external dependency, `unsafe`, production `unwrap`/`expect`/panicking
data indexing, or lint silencing, and does not edit `docs/guide/*`,
`rust-toolchain.toml` or `tol.rs`.

## Estimate breakdown

| Work item | Days |
| --- | --- |
| Generalise the candidate 3 construction and curvature/feasibility guard to production fields and cells (typed errors, feasible-range reporting, boundary-constrained refit, topology compatibility checks) | 7-9 |
| Integrate true-thickness mode with gradient and multi-cell compounds, thickness inspection and CSV reporting; remove the `TrueUniformPending` refusal and update UI copy | 3-4 |
| Performance work toward the 24 "few seconds" goal (parallel patch fitting, layout reuse/caching or cheaper constant path) and the `f32` STL sliver fix | 2-3 |
| **Total** | **12-16** |

## Acceptance criteria

- **Construction.** The production pipeline builds the candidate 3 hybrid
  shell for a constant target and a linear-in-`x` target on the gyroid
  `L = 10 mm` cell with the P2-00 seeds; measured normal wall thickness at the
  fitted skin samples is within `max(0.02 mm, 2 % of target)` on every sample
  (minimum/mean/max reported), matching or improving on the P2-00 maxima
  (`0.002765345 mm` const, `0.004399780 mm` linear).
- **Generalisation.** At least one non-gyroid supported preset (Schwarz P;
  Schwarz D only after carry-over B closes) and one spatially varying target
  other than linear-in-`x` pass the same thickness tolerance and validation
  checks, or a recorded fallback (labelled nominal field offset or STL-only
  true thickness) is selected for that case with the failure evidence in the
  report. No silent downgrade.
- **Feasibility guard.** Before construction the pipeline estimates the
  mid-surface curvature on the fitted cell, reports the feasible symmetric
  thickness range (`t < 2 R_min` with the stated sampling), refuses a target
  beyond it with a typed error carrying the feasible range, and shows that
  range in the UI/CSV. No target is silently clamped.
- **Topology.** Every exported STEP is a valid closed manifold compound with
  consistently oriented shells and no edge used other than twice; FreeCAD
  26.3.0 `check(True)` is clean with no healing; the reported body count and
  `single_solid` stay honest (D-008/D-037 carry-over A remains separate).
- **STL.** Watertight per shell at the production default `0.01 mm` chordal
  tolerance (the P2-00 `f32` planar-cap sliver at `0.01`/`0.02 mm` is fixed
  or guarded with a typed error and recorded fallback), millimetres, and
  deterministic.
- **Density.** STEP volume against the independent 300^3 midpoint integral
  within 1 % (D-032), for constant and varying targets.
- **Determinism.** Repeated runs and repeated exports are byte-identical for
  STEP, STL and CSV, with equal measured statistics.
- **Engine/UI.** `ThicknessMode::TrueUniform` is accepted in the engine
  pipeline and app for supported modes; the UI, CSV and project archive label
  the thickness mode, measured min/mean/max and target; the
  `TrueUniformPending` error path is removed or kept only for genuinely
  unsupported modes with updated copy.
- **Cost.** Per-cell offset-shell construction and fit is measured on the
  reference host (4C/8T, release). Goal: a few seconds per cell. If the goal
  is missed, record the measured baseline, the overrun and a revised estimate
  in `docs/performance.md` and the task evidence; the P2-00 baseline to beat
  is about `30 s` per cell single-threaded.
- **Gate.** Workspace gate, FreeCAD checks and docs pass; SPDX headers on new
  Rust/Python files; `tpms-cli` stays zero-external-dependency.

## Limits carried from P2-00

- P2-00 proved one gyroid cell with constant and linear-in-`x` targets only;
  arbitrary `t(x, y, z)`, other families, multi-cell assemblies and interface
  caps still need evidence.
- The linear `t(x)` target is not cell-periodic; a general non-periodic
  topology strategy (continuation from a compatible constant cell or
  non-periodic tracing) must be specified before Gradient mode ships.
- The curvature limit is sampled; the sampling density and margin must be
  stated wherever the feasible range is shown.
- P2-00 remains a geometric validity and thickness-accuracy spike, not a
  manufacturability claim.
