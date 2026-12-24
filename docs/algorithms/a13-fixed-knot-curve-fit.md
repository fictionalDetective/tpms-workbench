# Algorithm dossier: `A13 fixed-knot curve fit`

- **Status:** approved (maintainer approval delegated for P1-17)
- **Date:** 2026-12-23
- **Guide:** §18.5 same-resolution shared edges; pipeline §20 A7, A9, A10

## Purpose

Fit an ordered polyline with an endpoint-constrained least-squares B-spline
whose degree and clamped knot vector are supplied by the caller. P1-17 uses one
common knot vector for every canonical skin edge in a cell so opposite edges
and neighbouring patches have bit-identical knots and control-point counts at
each global resolution step.

## Source

Reuses the approved A7 parameterisation, A9 endpoint-eliminated banded normal
equations and A10 conditioning guard already implemented in
`crates/tpms-fit/src/fit.rs`. No new numerical kernel or dependency is added.

## Interface

```rust
pub fn fit_curve_fixed_knots(
    points: &Polyline,
    degree: usize,
    knots: &[f64],
    parameterization: Parameterization,
) -> Result<(BSplineCurve, FitReport), FitError>;
```

Preconditions: `1 <= degree <= 5`, `points` has at least two finite points with
strictly positive consecutive chords, and `degree`, `knots` and the control
count satisfy `BSplineCurve::new` validation (`knots.len() == controls + degree
+ 1`, controls `>= degree + 1`, controls `<= points.len()`).

## Pseudocode

```
validate degree/points/knots through BSplineCurve rules
parameters = A7(points, parameterization)
controls = A9_solve(degree, knots, parameters, points)  // A10 guards inside
curve = BSplineCurve::new(degree, knots, controls)
report = evaluate_report(curve, points, parameters, iterations = 1)
return (curve, report)
```

The first and last control points are copied bitwise from the first and last
input points. Labels are `iterations = 1`, `control_points = knots.len() -
degree - 1`; `max_error`/`mean_error`/`worst_parameter` are computed at the A7
data parameters in row-major data order.

## Complexity

Same as one A9 solve: `O(n p^2)` basis/work units for `n` samples and degree
`p`, plus `O(n p)` evaluation for the report, with `O(controls * p)` banded
storage. No candidate search loop.

## Numerical notes

Scalar non-fused `f64` in fixed orders. Knot values are copied bitwise into the
result. A caller that needs reversal-invariant knots must supply a symmetric
clamped vector; `tpms-brep` constructs one with exact dyadic mirror pairs. The
solver never reparameterises or silently changes the supplied knots.

## Chosen variant and rejected alternatives

Chosen: add a thin fixed-knot entry point around the existing A9 solver.

| Alternative | Why it lost |
| --- | --- |
| Refit every edge independently with `fit_curve` | A8 places knots from each edge's own chord parameters, so paired and shared edges do not keep the same control counts/knots. |
| Refine per patch with `fit_patch_refined` | P1-15 refines a patch independently; neighbours would diverge at shared edges and opposite quad edges need paired resolution. |
| Reimplement a second least-squares solver in `tpms-brep` | Duplicates tested A9/A10 numerics and risks divergent rounding/guards. |

## Precision tier and tolerance

Deterministic scalar non-fused `f64`; fixed loop order. No tolerance is applied
inside this function: the caller decides acceptance from the dense geometric
estimator N5, exactly as P1-15 separates fitting candidates from their error
acceptance.

## Test oracles and invariants

- A straight line with clamped fixed knots is reproduced within `1e-12`.
- Kept knots are bitwise identical to the supplied vector.
- First and last controls are bitwise input endpoints, including signed zero.
- Report max/mean recomputed independently with A4 evaluation matches within
  `1e-12` relative.
- Invalid degrees, knot counts, non-finite/non-monotone knots, duplicate points
  and too many controls return typed `FitError` values with no panic.
- Repeated calls are bitwise deterministic.

## Benchmark plan

No new benchmark: the entry point runs one A9 solve whose benchmark is already
recorded in `docs/algorithms/a9-lsq-cholesky.md`.

## Results

Implemented with P1-17; direct tests in `crates/tpms-fit/tests/fixed_knots.rs`
and shared-edge invariants in `crates/tpms-brep/tests/topology.rs`.

## Approval

Accepted 2026-12-23 as part of D-026 before production code in `tpms-brep` was
written.
