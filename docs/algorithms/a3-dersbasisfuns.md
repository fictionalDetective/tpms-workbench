# Algorithm dossier: A3 - basis function derivatives (DersBasisFuns)

Status: `draft` (awaiting maintainer approval)
Used by: planned `tpms-fit::bspline` (surface tangents/normals, derivative evaluation);
guide tasks P1-11, P1-15, P1-16

## Purpose

Compute the basis functions and their first `k` derivatives at one parameter `u`,
reusing the A2 difference triangle, with no heap allocation.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Algorithm A2.3 (DersBasisFuns); pipeline
§20 A3 and §21 A3.

## Interface

- Inputs: `p` in `1..=5`; valid nondecreasing knot vector with non-empty end spans;
  `span` from A1; `u` in the span's domain; derivative order `k >= 0`.
- Output: table `ders[row][r]` for `row = 0..=k`, `r = 0..=p`; row 0 is the A2 basis
  values, row `row` is the `row`-th derivative for control point `span - p + r`.
  Rows above `p` are exactly zero (derivatives of order greater than the degree vanish).
  Fixed stack storage covers `MAX_DEG = 5` and orders up to `MAX_DEG + 1 = 6`; a request
  above that capacity returns a typed unsupported-order error rather than panicking.
- Postconditions: finite values for valid inputs; row 0 matches A2; rows above `p` are
  all zero; no allocation.
- Errors (public validated entry): same typed validation as A1; unsupported order or
  invalid parameter returns a typed error. The hot path assumes validated knots and an
  A1 span.

## Pseudocode

1. Initialise the `ndu` triangular table (`MAX_N x MAX_N`), `left`, `right` and `ders`
   as fixed stack arrays.
2. Build the `ndu` triangle for `j = 1..=p` using the A2 left/right recurrence, storing
   `ndu[j][r] = right[r + 1] + left[j - r]`; use `0.0` when a denominator is exactly
   zero. This yields the `p + 1` basis values in `ndu[r][p]`.
3. Copy row 0: `ders[0][j] = ndu[j][p]` for `j = 0..=p`.
4. For each basis index `r = 0..=p`:
   - Set `a[0][0] = 1`, `s1 = 0`, `s2 = 1`.
   - For `k = 1..=min(order, p)` compute the divided-difference coefficients using the
     `ndu` denominators (zero denominator contributes `0.0`) and accumulate
     `ders[k][r]`; swap `s1`/`s2` after each order.
5. Scale row `k` (`1..=min(order, p)`) by the falling factorial
   `p * (p - 1) * ... * (p - k + 1)`.
6. Leave rows `k > p` at zero and return the table.

No recursion.

## Complexity

About `O(k p^2)` arithmetic operations for order `k` as listed in pipeline §20 A3 (the
triangle construction is `O(p^2)`); `O(k p + p^2)` fixed stack memory; zero heap
allocations. For P1-11's first-derivative path `k = 1` and `p <= 5` are small constants.

## Numerical notes

- Derivatives of order >= 2 subtract divided differences (`a[s1][j] - a[s1][j-1]`), so
  cancellation grows with order; the supported degrees 1 to 5 keep this bounded. Only
  first derivatives are needed for normals in P1-11.
- Least accurate at repeated knots and at the upper domain end, where the valid value is
  the one-sided right-hand limit selected by A1. At knots, finite-difference checks are
  skipped (the function is not smooth there); exact oracle and A13 comparisons are used
  instead.
- Orders above `p` return zeros without division; zero denominators contribute `0.0`
  rather than NaN.
- Edge cases: minimal control count, repeated interior knots up to multiplicity `p`,
  endpoints, uneven spacing, degrees 1 to 5. Non-finite inputs are rejected before the
  loop.
- Scalar non-fused `f64` in the fixed loop order above; the falling-factorial scaling is
  exact for the small integers involved.

## Chosen variant and rejected alternatives

- **Chosen:** Algorithm A2.3 reusing the A2/`ndu` triangle. Computes all required
  derivatives in one pass with stack storage and no extra basis evaluations.
- **Rejected: central finite differences of A2/A4 as the production path.** Extra
  evaluations, step-size sensitivity and cancellation; retained only as a test oracle at
  non-knot parameters (`1e-6` relative tolerance).
- **Rejected: derivative control points (A13) as the basis-derivative routine.** A13 is
  exact and useful for tangents of fitted curves/surfaces, but constructing the
  derivative net for every query costs `O(n p)`; A13 remains a `1e-12` cross-check for
  A3 and a later tangent helper.
- **Rejected: recursive/automatic differentiation of Cox-de Boor.** Slower, recursive
  and harder to keep deterministic under the workspace rules.

## Precision tier and tolerance

Deterministic tier: scalar non-fused `f64`, fixed loop order, stack arrays. Required test
tolerances from pipeline §21: `1e-6` relative against central finite differences at
non-knot parameters and `1e-12` against A13 derivative-control-point evaluation; SciPy
fixture derivatives at `1e-10` (values at `1e-12`). No runtime epsilon or `tol.rs`
value is changed; zero-denominator handling is an exact branch.

## Test oracles and invariants

- Independent recursive derivative of the Cox-de Boor basis (right-open convention) at
  random parameters, knots and both ends; seeded.
- Central finite differences of the A2/A4 evaluator at non-knot parameters within `1e-6`
  relative; test step `h = 1e-6` scaled to the knot domain with guard from knots.
- A13 derivative-control-point curve/surface evaluation within `1e-12`.
- Orders above `p` return exact zeros; row 0 equals A2; degrees 1 to 5; minimal control
  count; repeated interior knots up to multiplicity `p`; uneven spacing; endpoints.
- SciPy fixture `d1` and `d2` derivatives at `1e-10`; typed errors and no panics.

## Benchmark plan

Measure first and second derivative evaluations against the recursive oracle and finite
differences at degrees 1, 3 and 5, control counts `p+1`, `p+4` and `p+12`, and a
bicubic `7x7` patch; 50,000 seeded parameter calls, best of three runs; machine block
from `cargo xtask env`. Keep A3 unless an alternative wins by at least 1.5x in a
profiled hot path with identical accuracy (`1e-12` against the oracle).

## Results

Not yet implemented; production benchmark pending. The D-020 spike prototype used this
first-derivative table in custom surface evaluation; candidate timings are in
`docs/reports/P1-11-bspline-core-spike.md` and are not an A3 benchmark.

## Approval

Pending maintainer approval (dossier written 2026-12-22, status `draft`).
