# Algorithm dossier: A3 - basis function derivatives (DersBasisFuns)

Status: `implemented` (P1-11, 2026-12-22)
Used by: `tpms-fit::bspline`; guide tasks P1-11, P1-15, P1-16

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

Implemented in `crates/tpms-fit/src/bspline.rs`: `basis_derivatives_const`, the
`ndu` triangle, `fill_derivative_column`, `finish_derivative_rows` with falling-factorial
scaling, and public `basis_derivatives` (degree/order/knot/parameter/span validation
and degree dispatch 1-5). Curve derivatives use the same kernels through
`eval_curve_derivs`. Tests in `crates/tpms-fit/tests/bspline.rs` (23 passed, 0 failed)
verify the recursive derivative oracle, central finite differences, A13
derivative-control-point nets, exact-zero rows above the degree, partitions/endpoints,
repeated and uneven knots, and SciPy fixture derivatives.

Benchmark run 2026-12-22: `cargo run --release -p tpms-fit --example bspline_bench`
(`RUSTC_WRAPPER` unset, `CARGO_BUILD_JOBS=3`), 50,000 seeded parameter calls per case,
best of three runs. `curve` rows use clamped curves; `patch7x7` is a bicubic surface
with repeated interior knots and first derivatives on both axes. Times are ns per call;
FD is a central difference with `h = 1e-6` based on the independent evaluator.

| case | degree | `n_ctrl` | order | A3 ns | recursive ns | FD ns | vs recursive | vs FD |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| curve | 1 | 2 | 1 | 28.724 | 27.832 | 24.988 | 0.97x | 0.87x |
| curve | 1 | 2 | 2 | 30.304 | 10.852 | 59.520 | 0.36x | 1.96x |
| curve | 1 | 5 | 1 | 33.440 | 49.054 | 30.590 | 1.47x | 0.91x |
| curve | 1 | 5 | 2 | 35.154 | 20.418 | 63.208 | 0.58x | 1.80x |
| curve | 1 | 13 | 1 | 40.046 | 57.980 | 37.882 | 1.45x | 0.95x |
| curve | 1 | 13 | 2 | 40.850 | 26.682 | 59.734 | 0.65x | 1.46x |
| curve | 3 | 4 | 1 | 86.536 | 143.138 | 48.792 | 1.65x | 0.56x |
| curve | 3 | 4 | 2 | 101.892 | 156.890 | 170.656 | 1.54x | 1.67x |
| curve | 3 | 7 | 1 | 93.480 | 239.910 | 57.136 | 2.57x | 0.61x |
| curve | 3 | 7 | 2 | 127.706 | 275.880 | 171.456 | 2.16x | 1.34x |
| curve | 3 | 15 | 1 | 98.972 | 290.296 | 65.256 | 2.93x | 0.66x |
| curve | 3 | 15 | 2 | 126.172 | 287.710 | 170.926 | 2.28x | 1.35x |
| curve | 5 | 6 | 1 | 122.140 | 520.502 | 81.132 | 4.26x | 0.66x |
| curve | 5 | 6 | 2 | 159.768 | 572.886 | 217.766 | 3.59x | 1.36x |
| curve | 5 | 9 | 1 | 125.902 | 1077.936 | 90.896 | 8.56x | 0.72x |
| curve | 5 | 9 | 2 | 179.002 | 1216.430 | 246.608 | 6.80x | 1.38x |
| curve | 5 | 17 | 1 | 135.354 | 1409.556 | 100.652 | 10.41x | 0.74x |
| curve | 5 | 17 | 2 | 185.626 | 1459.690 | 242.310 | 7.86x | 1.31x |
| patch7x7 | 3 | 7x7 | 1 | 166.806 | 868.968 | 261.338 | 5.21x | 1.57x |

A3 is `1.54x-10.41x` faster than the recursive oracle on degree 3/5 cases and `5.21x`
faster on the bicubic patch; at degree 1 the recursive oracle is trivial and the table
overhead makes A3 slower (`0.36x-0.97x`). Central differences are faster than A3 for
some first-derivative curve cases (`0.56x-0.95x`) but are explicitly not an equivalent
alternative: they lose accuracy from `1e-12` to `1e-6`, require extra evaluations and
fail at knots. A3 therefore remains the chosen production path under the dossier rule.
Measured accuracy: all recursive-oracle, finite-difference (`1e-6` relative), A13
(`1e-12`) and SciPy derivative (`1e-10`) checks passed; no test failure or non-finite
value was observed.

Machine block (manual collection: `cargo xtask env` does not exist in this repository;
deviation recorded in the task card): Windows 10 Pro `10.0.19045` 64-bit; Intel Core
i7-10510U (4 cores / 8 logical, 1.80 GHz); TIMI RedmiBook 14, 7.8 GiB RAM; `rustc`
1.100.1 (`20ddd0171`, 2026-11-25, `x86_64-pc-windows-msvc`, LLVM 23.1.5); `cargo`
1.100.1 (`3acc79c0c`, 2026-11-05).

## Approval

Approved by the maintainer on 2026-12-22 as drafted (dossier written
2026-12-22). Production implementation and benchmark are P1-11.
