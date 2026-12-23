# Algorithm dossier: A12 - Boehm single-knot insertion for shared-edge refinement

Status: `implemented` (2026-12-23, P1-15; approved 2026-12-23 before production code)
Used by: `tpms-fit::refine`; guide tasks P1-15 (edge refinement), later adaptive
resolution
Decision: [D-024](../decisions/D-024-fit-error-estimator-and-refinement.md)

## Purpose

Insert one interior knot into a clamped unit-domain `BSplineCurve` without
changing its shape, increasing its control-point count by one while keeping
the first and last control points bitwise fixed. P1-15 calls it twice per
direction inside `refine_patch_edges` so that `u` and `v` each gain two control
points per refinement step, preserving clamped corners and giving bit-identical
results for bit-identical shared edge curves.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Section 5.2 and Algorithm A5.1
(single knot insertion, Boehm); pipeline §20 A12; guide §18.5 (shared edges and
same resolution `N`); D-023 (clamped unit-domain edge contract).

## Interface

- Public wrapper:
  `refine_patch_edges(edges: &PatchEdges) -> Result<PatchEdges, FitError>`.
  One call inserts two interior knots into each of `c0`/`c1` (same knots, so
  `u` gains two controls) and two into each of `d0`/`d1` (`v` gains two
  controls), returning new curves and no mutation of the input.
- Internal kernel:
  `pub(crate) fn insert_knot(curve: &BSplineCurve, u: f64) -> Result<BSplineCurve, SplineError>`.
  Preconditions: `curve` is a validated clamped B-spline curve of degree
  `p` over `[0, 1]` with control points `P_0..P_n` and knots
  `U_0..U_{n+p+1}`, and `0 < u < 1` does not equal any existing distinct knot
  value. Postconditions: `Q` has `n + 2` control points, knots are `U` with `u`
  inserted once in its sorted position, `Q_0 = P_0` and `Q_{n+1} = P_n`
  bitwise, the curve is still clamped to exact `[0, 1]`, and its value is
  unchanged up to floating-point rounding. A non-finite parameter returns
  `SplineError::NonFiniteParameter`, a parameter outside the open interval
  `(0, 1)` returns `SplineError::ParameterOutsideDomain`, a parameter equal to
  an existing distinct knot (no strict interior span contains it) returns
  `SplineError::InvalidSpan { span }` with the detected span index, and a
  failed `BSplineCurve::new` validation returns its `SplineError`. No panic
  path exists.
- `refine_patch_edges` validates the supplied edges first: all four curves
  have the same degree, paired control counts and bitwise knots, exact
  clamping, and bitwise corners (existing D-023 `FitError` variants
  `EdgeDegreeMismatch`, `EdgeControlCountMismatch`, `EdgeKnotMismatch`,
  `EdgeNotClamped`, `CornerMismatch`). No grid is needed.

## Pseudocode

Single insertion (`insert_knot`):

1. Let `p = curve.degree()`, `U = curve.knots()`, `P = curve.ctrl()`,
   `n = P.len() - 1` (last control index). Reject a non-finite `u` with
   `SplineError::NonFiniteParameter` and `u <= 0.0 || u >= 1.0` with
   `SplineError::ParameterOutsideDomain`.
2. Find the span index `k` with `U_k < u < U_{k+1}` by a bounded linear search
   over interior spans; if no strict span contains `u` (it equals an existing
   distinct knot or the vectors are degenerate), return
   `SplineError::InvalidSpan { span }` for the detected index. Let `s = 0`
   for a simple knot not already present.
3. New knot vector `V` = `U` with `u` inserted after `U_k` (length
   `U.len() + 1`).
4. For `i = 0..=k-p`: `Q_i = P_i` (bitwise).
5. For `i = k-p+1..=k`:
   - `alpha_i = (u - U_i) / (U_{i+p} - U_i)` (denominator is positive
     because `U` is valid, `i <= k`, and `U_k < u < U_{k+1} <= U_{i+p}`);
   - `Q_i[c] = alpha_i * P_i[c] + (1.0 - alpha_i) * P_{i-1}[c]` for each
     coordinate `c = 0..3`, non-fused scalar `f64`.
6. For `i = k+1..=n+1`: `Q_i = P_{i-1}` (bitwise; in particular
   `Q_{n+1} = P_n` and `Q_{k+1} = P_k`).
7. Return `BSplineCurve::new(p, V, Q)?.`

Edge refinement (`refine_patch_edges`):

1. Validate the four edge curves (common degree, paired control counts/knots
   bitwise, clamping, bitwise corners).
2. For direction `u` (`c0`, `c1`): repeat twice:
   - collect the distinct knot values of the current vector; consider spans
     `[a, b]` with `0 <= a < b <= 1` and `b - a > 0`;
   - select the widest span by exact `f64` width, earliest span on a tie;
   - `u = (a + b) / 2.0`; require `a < u < b`;
   - apply `insert_knot` to both `c0` and `c1` at `u`. Both start with
     bitwise-equal knots, so the same span and midpoint are chosen and the
     resulting knot vectors stay bitwise equal.
3. For direction `v` (`d0`, `d1`): the same two insertions.
4. Return the new `PatchEdges`. First/last controls of every curve are
   unchanged bitwise, so the four corners still agree bitwise.

All loops are bounded by the knot/control count. Tie-breaking is by lowest
span index; knot midpoints are exact dyadic values for uniform/dyadic inputs
and deterministic for any valid input.

## Complexity

- One insertion: `O(n + p)` time (knot scan and one pass over the control
  point window) and `O(n + p)` new memory for the returned curve.
- `refine_patch_edges`: two insertions for each of four curves, each on the
  current count, `O(n_u + n_v)` time and memory; no field evaluations and no
  least-squares solve.
- Hot path is a single linear scan plus at most `p + 1 <= 6` alpha blends per
  insertion; no allocation beyond the new knot/control vectors.

## Numerical notes

- Deterministic non-fused scalar `f64` only; no `mul_add`, no reordering, no
  threads/randomness.
- `alpha_i` lies in `[0, 1]` for `U_k < u < U_{k+1}` and a valid knot vector;
  the denominator is strictly positive for every participating `i`.
- The first and last control points and all knots outside the inserted
  position are copied bitwise; clamping (`p + 1` copies of `0.0` and `1.0`) is
  preserved because `u` is strictly inside `(0, 1)`.
- Exact arithmetic shape preservation is tested against floating-point values
  with an explicit absolute/relative tolerance; the algorithm does not promise
  bitwise equality of the new interior controls, only shape equality within
  rounding and exact preservation of the endpoints.
- Because both paired curves in a direction start with bitwise-equal knots,
  their span choice, midpoint and new knot vector are identical; shared edge
  curves refined from the same bits stay bit-identical. Nothing is refitted
  from the sample grid, so corners cannot drift.

## Rejected alternatives

| Alternative | Why it lost |
| --- | --- |
| Refit edge curves from grid boundary samples at the new control count | Changes the supplied boundary geometry, needs a parameterization/knot-placement choice and can break watertight corners or shared-edge identity; D-023 makes edge curves authoritative. |
| Degree elevation to add control points | Changes degree and requires a shared degree decision plus compatibility with the fixed `FitOpts::degree`; Boehm keeps the degree fixed. |
| Insert knots at the error maximum | Error maxima differ between neighboring patches and opposite edges, so shared edges would receive different knots at the same resolution; widest-span bisection is symmetric and deterministic. |
| Rebuild a clamped uniform curve from the same corner data | Loses the supplied knot distribution and shape; not shape-preserving. |

## Reference oracles and tests

- Independent Cox-de Boor evaluation (recursive basis in test code, not the
  production fast path) of the curve before and after insertion at a grid of
  parameters on both sides of `u`, requiring absolute difference within
  `1e-12 * max(1, |P|)` and exact equality at endpoints.
- Known analytic cases: degree-1 line with a midpoint insertion (exact linear
  interpolation), quadratic/cubic Bezier with one insertion (closed-form
  de Casteljau control points), and an existing clamped curve built by the
  P1-12 tests; check control counts, knot vectors sorted/clamped, first/last
  controls bitwise, `BSplineCurve::new` validation.
- `refine_patch_edges` invariants: paired knot vectors bitwise equal after
  each call, +2 control points in each direction, corners bitwise unchanged,
  repeated calls deterministic and equal for cloned edges, invalid edge
  inputs produce the D-023 typed errors.
- Test oracle code lives in `crates/tpms-fit/tests/edge_refine.rs` (pure, no
  field needed); public `fit_patch_refined` tests live in
  `crates/tpms-engine/tests/` alongside P1-14's `fit_patch.rs` because they
  construct `SurfaceSpec`.

## Results

P1-15 implemented in `crates/tpms-fit/src/refine.rs` (`insert_knot`,
`find_strict_span`, `insert_knot_value`, `insert_knot_controls`,
`widest_span_midpoint`, `refine_curve_pair`, `refine_patch_edges`, re-exported
from `crates/tpms-fit/src/lib.rs`) using the `pub(crate)` edge validators
shared with the A11 solver in `crates/tpms-fit/src/surface.rs`. No new
dependency, no `unsafe`, no `unwrap`/`expect`/panicking data-dependent indexing
and no lint silencing.

- **Implementation** - `insert_knot` rejects non-finite `u` with
  `SplineError::NonFiniteParameter` and `u <= 0.0 || u >= 1.0` with
  `SplineError::ParameterOutsideDomain`, locates the strict span
  `U_k < u < U_{k+1}` (returning `SplineError::InvalidSpan { span }` for an
  existing knot value), inserts `u` after `U_k`, copies `Q_i = P_i` bitwise for
  `i <= k - p`, blends
  `Q_i = alpha_i * P_i + (1.0 - alpha_i) * P_{i-1}` with
  `alpha_i = (u - U_i) / (U_{i+p} - U_i)` for `i = k - p + 1..=k` in
  deterministic non-fused scalar `f64`, copies `Q_i = P_{i-1}` bitwise for
  `i >= k + 1`, and returns `BSplineCurve::new(p, V, Q)`. `refine_patch_edges`
  validates the four curves (common degree, paired control counts, paired
  bitwise knots, exact clamping, bitwise corners), then inserts two knots per
  direction: the widest distinct-knot span by exact `f64` width with lowest
  span index on a tie and midpoint `(a + b) / 2.0`, applying the same `u` to
  both curves of the pair (`c0`/`c1`, then `d0`/`d1`).
- **Deviation corrected before commit** - the initially approved D-024/A12
  draft carried the wrong denominator `U_{i+p} - U_{i-1}`; before the first
  commit both dossier and decision were corrected to the standard Boehm
  denominator `U_{i+p} - U_i`, matching the implementation, and verified by
  the independent Cox-de Boor oracle below.
- **Tests** - `crates/tpms-fit/tests/edge_refine.rs` (5 tests, all pass):
  - degree-1 bilinear edges refine to exact knots `[0, 0, 0.25, 0.5, 1, 1]`
    and controls `[0, 0.25, 0.5, 1]` within `1e-15` on all four edges, clamped
    unit bits intact;
  - cubic edges (6 controls): two steps give 8 then 10 controls and +2 knots
    per step; first/last controls are bitwise unchanged; independent recursive
    Cox-de Boor values of the original and refined curves agree at 65
    parameters including both endpoints within `1e-12 * max(1, |P|)`; `c0`/`c1`
    and `d0`/`d1` knot vectors stay bit-equal and corners stay bit-equal;
  - determinism: repeated calls are bit-identical, and a shared cubic passed to
    neighbour A (`c1`) and neighbour B (`c0`) stays bit-identical after one
    refinement;
  - invalid edge pairs return the D-023 typed errors: `EdgeDegreeMismatch`,
    `EdgeControlCountMismatch`, `EdgeKnotMismatch`, `EdgeNotClamped` (`-0.0`
    first knot) and `CornerMismatch`;
  - refined edges construct a valid 8x8 degree-3 `BSplineSurface` whose
    boundary evaluation matches the curves and oracle at `1e-12`.
- **Timing** - `cargo test -p tpms-fit --test edge_refine`: 5 passed, 0
  failed, 0.00 s (debug). No release benchmark required for P1-15.
