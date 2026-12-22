# Algorithm dossier: A2 - basis function values (BasisFuns)

Status: `implemented` (P1-11, 2026-12-22)
Used by: `tpms-fit::bspline`; guide tasks P1-11, P1-12, P1-14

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

Implemented in `crates/tpms-fit/src/bspline.rs`: `basis_funs_const` (stack
left/right/values arrays, zero-denominator guard) and public `basis_funs` (degree,
knots, parameter and span validation plus degree dispatch 1-5). Tests in
`crates/tpms-fit/tests/bspline.rs` (23 passed, 0 failed) verify recursive-oracle
agreement, finite non-negative values, partition of unity and zero slots above the
degree over degrees 1-5, repeated knots, uneven spacing, endpoints and knots.

Benchmark run 2026-12-22: `cargo run --release -p tpms-fit --example bspline_bench`
(`RUSTC_WRAPPER` unset, `CARGO_BUILD_JOBS=3`), 200,000 seeded parameter calls per case,
best of three runs. Times are ns per call; speedups are against the independent
recursive Cox-de Boor oracle and a simple heap-allocated runtime-degree baseline.

| degree | `n_ctrl` | A2 ns | recursive ns | heap/runtime ns | vs recursive | vs heap |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 2 | 3.542 | 23.560 | 144.327 | 6.65x | 40.74x |
| 1 | 5 | 3.579 | 27.276 | 151.807 | 7.62x | 42.42x |
| 1 | 13 | 3.578 | 31.236 | 165.051 | 8.73x | 46.14x |
| 1 | 64 | 3.582 | 30.375 | 155.413 | 8.48x | 43.39x |
| 3 | 4 | 12.431 | 116.224 | 184.364 | 9.35x | 14.83x |
| 3 | 7 | 12.741 | 205.974 | 185.276 | 16.17x | 14.54x |
| 3 | 15 | 12.986 | 233.618 | 169.087 | 17.99x | 13.02x |
| 3 | 64 | 12.741 | 245.850 | 185.982 | 19.30x | 14.60x |
| 5 | 6 | 25.797 | 494.508 | 204.420 | 19.17x | 7.92x |
| 5 | 9 | 25.559 | 1041.493 | 197.904 | 40.75x | 7.74x |
| 5 | 17 | 25.669 | 1322.281 | 187.547 | 51.51x | 7.31x |
| 5 | 64 | 25.719 | 1480.132 | 195.364 | 57.55x | 7.60x |

A2 wins `6.65x-57.55x` against the recursive oracle and `7.31x-46.14x` against the
heap-allocated baseline, so the chosen algorithm is kept. All measured A2 oracle and
partition-of-unity checks passed at the `1e-13` absolute tolerance; no test failure or
non-finite/negative value was observed.

Machine block (manual collection: `cargo xtask env` does not exist in this repository;
deviation recorded in the task card): Windows 10 Pro `10.0.19045` 64-bit; Intel Core
i7-10510U (4 cores / 8 logical, 1.80 GHz); TIMI RedmiBook 14, 7.8 GiB RAM; `rustc`
1.100.1 (`20ddd0171`, 2026-11-25, `x86_64-pc-windows-msvc`, LLVM 23.1.5); `cargo`
1.100.1 (`3acc79c0c`, 2026-11-05).

## Approval

Approved by the maintainer on 2026-12-22 as drafted (dossier written
2026-12-22). Production implementation and benchmark are P1-11.
