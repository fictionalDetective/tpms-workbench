# Algorithm dossier: A1 - knot span search (FindSpan)

Status: `draft` (awaiting maintainer approval)
Used by: planned `tpms-fit::bspline` (A2-A4 evaluation and basis matrices); guide tasks
P1-11, P1-12, P1-14

## Purpose

Find the knot span containing a parameter `u` for a nondecreasing knot vector. It
returns the exact index `k` used by every basis and evaluation routine.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Algorithm A2.1 (FindSpan), with the
right-open convention `U_k <= u < U_(k+1)` and the upper domain end mapped to the last
non-empty span (pipeline §20 A1, §21 A1).

## Interface

Proposed internal contract (names may be finalised in P1-11 without changing semantics):

- Inputs: degree `p` in `1..=5`; last control index `n = ctrl_count - 1`;
  `knots.len() == n + p + 2`; knots finite and nondecreasing; domain
  `[U_p, U_(n+1)]` has positive width; the first and last domain spans are non-empty
  (`U_p < U_(p+1)` and `U_n < U_(n+1)`); `u` finite and inside the domain.
- Output: `span` in `p..=n` with `U[span] <= u < U[span+1]` for `u < U[n+1]`; for
  `u == U[n+1]` it returns `n`, which is the last non-empty span under the preconditions.
- Postcondition: `U[span] < U[span+1]` (never an empty span), exact integer, no tolerance.
- Errors (public validated entry, typed `SplineError`-style error): non-finite parameter
  or knot, decreasing knots, wrong length, unsupported degree, empty end span, parameter
  outside the domain. Validated curve/surface constructors check knot and degree
  invariants once; hot-path callers rely on that invariant and still reject non-finite or
  out-of-domain parameters with a typed error.

## Pseudocode

1. Validate the preconditions (or use the validated spline invariant in the hot path).
2. If `u >= U[n+1]`, return `n`.
3. If `u <= U[p]`, return `p`.
4. Set `low = p`, `high = n + 1`, `mid = low + (high - low) / 2`.
5. While `u < U[mid]` or `u >= U[mid+1]`: if `u < U[mid]` set `high = mid`, else set
   `low = mid`; recompute `mid = low + (high - low) / 2`.
6. Return `mid`.

No recursion. The comparison is on `f64` values with no epsilon snapping.

## Complexity

`O(log(n - p))` comparisons worst case; `O(1)` memory; zero heap allocations. The
uniform-knot direct-arithmetic shortcut is not selected (see below).

## Numerical notes

- Boundary parameters are exact: `u == U[p]` selects `p`; an interior knot selects the
  span on its right, matching the right-open convention; `u == U[n+1]` selects `n`.
- No epsilon snapping is applied, so a parameter is never moved across a repeated knot.
- Repeated interior knots are allowed; the binary search may pass over empty spans and
  returns a non-empty span because `u` lies in `[U[p], U[n+1])`.
- Edge cases: minimal control count (`n == p`, a Bezier segment), repeated interior
  knots of multiplicity 2 up to `p`, uneven spacing (ratio `1e6`), both domain ends, and
  NaN/infinite inputs rejected before comparison.
- `low + (high - low) / 2` avoids index overflow for impractically large `n`.

## Chosen variant and rejected alternatives

- **Chosen:** Algorithm A2.1 binary search with explicit lower/upper endpoint rules and
  exact comparisons. Deterministic, logarithmic in the control-point count and
  independent of knot spacing or multiplicity.
- **Rejected: linear scan** (`O(n)`). Pipeline row A1; slower for large control nets and
  offers no accuracy benefit for the small degrees used here.
- **Rejected: uniform-knot direct arithmetic** (`O(1)`). The fitting vectors are clamped
  at both ends and may contain repeated interior knots; direct indexing needs extra
  span/end checks and has not been shown to win on a profiled hot path. Revisit only
  under a benchmark that shows at least a 1.5x gain with identical spans.
- **Rejected: epsilon snapping at the domain ends** (as in some external crates). It
  changes which span is chosen near tensor-product boundaries and near repeated knots;
  exact right-open rules are sufficient with validated knot vectors.

## Precision tier and tolerance

Deterministic tier: scalar `f64` comparisons with a fixed decision path. The result is an
exact integer; no runtime tolerance or `tol.rs` value is involved. Seeded tests compare
indices exactly.

## Test oracles and invariants

- Linear-scan reference implementation of the same right-open convention (test oracle).
- Seeded property tests over degrees 1 to 5, clamped and general nondecreasing vectors,
  repeated interior knots (multiplicity 2 up to `p`), minimal control count, uneven
  spacing: returned span is in `p..=n`, `U[span] <= u < U[span+1]`, and
  `U[span] < U[span+1]`.
- Exact checks at `u == U[p]`, every knot in the domain, `u == U[n+1]`, and random
  parameters; linear-scan oracle agreement.
- Typed errors for non-finite, decreasing, malformed or out-of-domain inputs; no panic.

## Benchmark plan

Measure lookup time against the linear-scan baseline at control counts `p+1`, `p+4`,
`p+12`, `64` and `256`, with clamped, repeated-knot and uneven vectors; 1,000,000 seeded
lookups, best of three runs; machine block from `cargo xtask env`. Keep binary search
unless the uniform direct-arithmetic shortcut wins by at least 1.5x in a path shown hot
by profiling with identical spans.

## Results

Not yet implemented; production benchmark pending. The D-020 spike prototype used the
same binary search and evaluated a 7x7 bicubic patch; those candidate timings are
feasibility evidence in `docs/reports/P1-11-bspline-core-spike.md`, not an A1 benchmark.

## Approval

Pending maintainer approval (dossier written 2026-12-22, status `draft`).
