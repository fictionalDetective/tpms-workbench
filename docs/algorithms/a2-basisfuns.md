# Algorithm dossier: A2 - basis function values (BasisFuns)

Status: `draft` (awaiting maintainer approval)
Used by: planned `tpms-fit::bspline` (A3, A4, fitting basis matrices); guide tasks P1-11,
P1-12, P1-14

## Purpose

Compute the `p + 1` non-zero degree-`p` B-spline basis functions at a parameter `u` in
one knot span, without recursion and without heap allocation.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Algorithm A2.2 (BasisFuns), with the
left/right difference arrays; pipeline §20 A2 and §21 A2.

## Interface

- Inputs: `p` in `1..=5`; valid nondecreasing knot vector with non-empty end spans;
  `span` returned by A1; `u` in `[U[span], U[span+1])` (or the upper-end rule of A1).
- Output: `p + 1` values `N[0..=p]`, where `N[r]` is the basis function for control
  point `span - p + r`; values outside this active window are not computed and are zero
  by definition.
- Postconditions: every value is finite and non-negative; values sum to 1 within
  `1e-13` absolute; at most `p + 1` basis functions are non-zero globally.
- Errors (public validated entry): invalid degree/knots/span/parameter reported as typed
  errors (same validation layer as A1). The internal hot path assumes validated knots
  and an A1 span; it performs no allocation and no panic-capable indexing on
  data-dependent paths.

## Pseudocode

1. Initialise `N[0] = 1`, `left[1..=p]`, `right[1..=p]` on fixed stack arrays of length
   `MAX_DEG + 1 = 6`.
2. For `j = 1..=p`:
   - `left[j] = u - U[span + 1 - j]`, `right[j] = U[span + j] - u`, `saved = 0`.
   - For `r = 0..j`:
     - `denom = right[r + 1] + left[j - r]`.
     - `temp = if denom == 0.0 { 0.0 } else { N[r] / denom }`.
     - `N[r] = saved + right[r + 1] * temp`.
     - `saved = left[j - r] * temp`.
   - `N[j] = saved`.
3. Return `N[0..=p]` (rows above `p` remain zero).

No recursion.

## Complexity

`O(p^2)` arithmetic operations and `O(p)` stack memory per call; zero heap allocations.
With `p <= 5` the loops have a compile-time upper bound.

## Numerical notes

- Every update is a non-negative sum/product of values in `[0, 1]`; there is no
  subtractive cancellation. Partition of unity holds up to rounding (`~1e-15` observed
  in the spike oracle cross-check).
- At repeated interior knots some `denom` terms are exactly zero because the associated
  basis function is outside the active support; that term contributes `0.0` (no NaN).
- The knot convention is right-open from A1, so values at a knot are the right-hand
  limit; `u == U[n+1]` uses the last non-empty span and yields the last basis value 1.
- Edge cases: minimal control count (`p + 1`), endpoints, every knot, multiplicity up to
  `p`, uneven spacing (ratio `1e6`), degrees 1 to 5. Non-finite inputs are rejected.
- All arithmetic is scalar non-fused `f64` in the fixed loop order above.

## Chosen variant and rejected alternatives

- **Chosen:** Algorithm A2.2 with left/right arrays and a zero-denominator guard. Only
  `p + 1` values are computed, on the stack, with non-negative operations and no
  recursion.
- **Rejected: recursive Cox-de Boor definition.** Exponential time and recursion; kept
  only as the independent test oracle.
- **Rejected: dense precomputed basis table per curve/surface.** Memory-heavy and
  allocates; useful only for the separate grid-evaluation path A5, not for a single
  parameter query.
- **Rejected: Oslo/piecewise-polynomial recomputation per query.** More state and
  complexity for no accuracy gain at degrees 1 to 5.

## Precision tier and tolerance

Deterministic tier: scalar non-fused `f64` with the fixed pseudocode order. Required
test tolerances from pipeline §21: partition of unity and recursive-oracle agreement at
`1e-13` absolute. No runtime epsilon or `tol.rs` value is changed; zero-denominator
handling is an exact `== 0.0` branch.

## Test oracles and invariants

- Independent recursive Cox-de Boor oracle (`N_{i,p}(u)` with the same right-open
  convention) at random parameters, every knot, and both domain ends; seeded.
- Invariants on each call: non-negative values, finite values, sum to 1 at `1e-13`
  absolute, at most `p + 1` non-zero values in the active window.
- Degrees 1 to 5; minimal control count; repeated knots of multiplicity 2 up to `p`;
  uneven spacing; endpoints and knots; deterministic repeat.
- SciPy fixture values (`bspline_scipy.json`) cross-check A4 evaluation at `1e-12`;
  typed errors for invalid inputs; no panics.

## Benchmark plan

Compare against the recursive oracle and a simple non-recursive baseline at degrees 1,
3 and 5 for control counts `p+1`, `p+4`, `p+12` and `64`; 200,000 seeded parameter calls
per size, best of three runs; machine block from `cargo xtask env`. Keep A2 unless an
alternative (for example the uniform cubic fast path A6) wins by at least 1.5x in a
profiled hot path with identical accuracy within `1e-14`.

## Results

Not yet implemented; production benchmark pending. The D-020 spike prototype used A2
inside its custom surface evaluation; candidate timings are in
`docs/reports/P1-11-bspline-core-spike.md` and are not an A2 benchmark.

## Approval

Pending maintainer approval (dossier written 2026-12-22, status `draft`).
