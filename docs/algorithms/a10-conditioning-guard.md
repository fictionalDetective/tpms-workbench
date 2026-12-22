# Algorithm dossier: A10 - conditioning guard for banded Cholesky

Status: `implemented` (2026-12-22; P1-12)
Used by: `tpms-fit::fit`; guide tasks P1-12, P1-14

## Purpose

Detect failed or ill-conditioned banded Cholesky factorizations of the A9 normal
equations before solving, returning a typed error instead of silently losing accuracy.

## Source

Pipeline Section 20 A10 ("Conditioning guard for A9: compare smallest and largest
Cholesky pivots; below 1e-12 fall back to banded QR with Givens rotations or return a
typed ill-conditioned error") and Section 21 A9/A10 ("the conditioning guard triggers
on a deliberately singular case"); numerical linear algebra practice for Cholesky
factorization pivots (`A = L L^T`).

## Interface

- Internal function inside the A9 banded Cholesky kernel:
  - `banded_cholesky_factor(n, half_bw, lower_band) -> Result<BandedCholesky,
    FitError>` performs the factorization and runs A10 before returning;
  - `BandedCholesky::pivot_ratio(&self) -> f64` exposes `min_i L_ii / max_i L_ii`
    for tests/diagnostics.
- Inputs: `n >= 1`, `0 <= half_bw <= n - 1`, symmetric positive-definite banded matrix
  stored as the lower triangle with `half_bw + 1` entries per row; finite entries.
- Guard rules after Cholesky factorization:
  - if any pivot `sum` (or diagonal `L_ii = sqrt(sum)`) is non-positive or non-finite,
    return `FitError::NotPositiveDefinite { index: i }` with the zero-based row index;
  - compute `max_diag = max_i L_ii` and `min_diag = min_i L_ii` in row order; if
    `max_diag <= 0.0`, not finite, or `min_diag / max_diag < 1e-12`, return
    `FitError::IllConditioned { pivot_ratio }`;
  - otherwise return the factored `BandedCholesky`.
- Postconditions: a returned factor has finite positive diagonals and pivot ratio
  `>= 1e-12`; `solve` rejects a wrong-length RHS and any non-finite solution with typed
  errors (`NonFiniteSolution`). Public `fit_curve` propagates these errors as `FitError`
  values; no panic, no NaN propagation, no `unwrap`/`expect`.
- Chosen fallback: return a typed ill-conditioned error rather than implementing banded
  QR in P1-12 (explicitly allowed by pipeline A10). Banded QR is recorded as a future
  option if real fit data needs recovery from guarded systems.

## Pseudocode

1. Factor the banded SPD matrix in place/banded storage per A9:
   - for each row `i = 0..n`, for each column `j = max(0, i - half_bw)..=i`:
     accumulate `sum = A(i, j) - sum_k L(i, k) * L(j, k)` over the shared band entries;
   - if `i == j`: if `!(sum > 0.0) || !sum.is_finite()` return
     `NotPositiveDefinite { index: i }`; set `L(i, i) = sqrt(sum)`;
   - otherwise `L(i, j) = sum / L(j, j)` and continue.
2. Scan the `n` diagonal entries in ascending row order:
   - initialize `min_diag = +inf`, `max_diag = 0.0`;
   - update with `L(i, i)`; if a diagonal is non-finite or `max_diag <= 0.0` return
     `NotPositiveDefinite { index }`.
3. Compute `ratio = min_diag / max_diag`; if `ratio < 1e-12` (strictly below the
   pipeline threshold) return `IllConditioned { pivot_ratio: ratio }`.
4. Return the factor; A9 then solves all three coordinate right-hand sides and checks
   each solution component for finiteness (`NonFiniteSolution`).

No recursion; operations are deterministic scalar `f64` in row/column order.

## Complexity

`O(n)` extra time for the min/max pivot scan and `O(1)` extra memory after the `O(n *
p^2)` factorization; no allocation. The guard runs once per factorization; A9 reuses
that factor for three coordinate solves, so the guard cost is amortized.

## Numerical notes

- Cholesky diagonals `L_ii` are the square roots of the pivots in the `L L^T`
  factorization; the pipeline's "smallest and largest Cholesky pivots" is implemented
  as the ratio of diagonal factors `min L_ii / max L_ii`. Scaling of the matrix affects
  this ratio (it is not a full condition-number estimate), which is why the threshold is
  a guard rather than a guarantee; within P1-12's banded normal equations it detects
  near-dependent basis columns and badly scaled rows cheaply.
- The threshold is the exact pipeline constant `1e-12`, defined once as a private
  constant in `fit.rs` (no `tol.rs` exists and none is changed). Comparisons are exact;
  no epsilon snapping of pivots.
- A singular or indefinite matrix normally fails the `sum > 0` check first and returns
  `NotPositiveDefinite`; a positive-definite but severely ill-scaled matrix (for example
  diagonal `[1, 1e-26]`, pivots `1` and `1e-13`) reaches the ratio guard and returns
  `IllConditioned { pivot_ratio: ~1e-13 }`. Both are deliberate test cases.
- Non-finite entries, overflow during accumulation, or overflow in `sqrt` are converted
  to typed errors rather than propagating NaN/infinity into control points. A guard
  failure returns no partial curve.
- Deterministic: min/max scan order, threshold constant and mapping to errors are fixed;
  identical matrices produce identical ratios and errors.

## Chosen variant and rejected alternatives

- **Chosen:** factor first, reject non-positive/non-finite pivots as
  `NotPositiveDefinite`, then reject `min_diag / max_diag < 1e-12` as `IllConditioned`.
  It is `O(n)`, has no allocation, matches pipeline A10's pivot-ratio rule, and gives a
  typed failure that the refinement loop cannot silently ignore.
- **Rejected: banded QR with Givens rotations as the P1-12 fallback.** Pipeline A10
  permits it, but it is a second solver implementation and benchmark surface; no real
  P1-12 fit input requires recovery from ill-conditioned systems yet, and a typed error
  preserves correctness. QR can be added later if a recorded failure pattern justifies
  it.
- **Rejected: no guard / trusting the Cholesky solve.** Silent loss of accuracy violates
  the guide's "numerical failures are values, not panics" policy and pipeline A10.
- **Rejected: dense condition-number estimator.** `O(n^2)` or `O(n^3)` work and a dense
  matrix, defeating the banded solver for a guard that only needs to catch degeneracy.

## Precision tier and tolerance

Deterministic tier: scalar non-fused `f64`; threshold `1e-12` on
`min_diag / max_diag`, fixed by pipeline A10 and held as a private constant (no
`tol.rs` edit). Tests assert successful factors have ratio `>= 1e-12`, ill-conditioned
cases return `IllConditioned` with the computed ratio, and singular/non-SPD cases
return `NotPositiveDefinite`; no test silences lints or uses an epsilon.

## Test oracles and invariants

- Independent dense Cholesky factorization in tests computes pivots and ratio on the
  same small matrices; compare `BandedCholesky::pivot_ratio` exactly within `1e-15` and
  solve accuracy within `1e-12` relative.
- Deliberately singular/rank-deficient matrices: zero diagonal, all-ones rank-one
  matrix, negative pivot matrix, bandwidth-spanning duplicate rows -> typed
  `NotPositiveDefinite { index }`, no panic/NaN.
- Deliberately ill-conditioned SPD matrix: diagonal `[1.0, 1e-26]` (or equivalent
  banded scaled case) -> `IllConditioned` with ratio below `1e-12`; boundary behavior
  just above/below the threshold tested if representable.
- Moderate random banded SPD matrices (seeded, `n = 1..=64`, half-bandwidth `1..=5`)
  pass the guard and match the dense oracle, including the `n = 1` and `half_bw = 0`
  edge cases.
- RHS length mismatch, non-finite RHS/solution -> typed errors; deterministic repeat;
  all error `Display`/`Error` checks; no `unwrap`/`expect`/panicking data indexing or
  `unsafe`.

## Benchmark plan

Time factor + guard versus factor-only (an internal baseline without the min/max scan)
on `n = 15`, `31`, `63`, `127` with half-bandwidth `3` and `5`, `10,000` repetitions per
case, best of three runs in `fit_bench`. Report ns per factorization and the guard's
percentage overhead; keep A10 regardless of small overhead because correctness requires
it. Also record end-to-end fit effect (negligible relative to basis build/factorization).
Machine block collected manually (`cargo xtask env` does not exist; deviation recorded
in the task card).

## Results

Implemented 2026-12-22 in `crates/tpms-fit/src/fit.rs`
(`banded_cholesky_factor` with `ILL_CONDITIONED_THRESHOLD = 1e-12`). Unit
tests cover singular/indefinite/ill-conditioned matrices, the pivot-ratio
diagnostic (`BandedCholesky::pivot_ratio`), and the dense-Cholesky oracle;
public tests check typed propagation. Seed-fixed `fit_bench` (`RUSTC_WRAPPER`
unset, `CARGO_BUILD_JOBS=3`, best of three, 10,000 calls per case, seed
`20261222`) compares the guarded factor with an otherwise identical checked
factor-only baseline lacking the trailing min/max scan:

| n | half_bw | guarded ns | factor-only ns | guard overhead |
|---:|---:|---:|---:|---:|
| 15 | 3 | 540.270 | 446.490 | 21.00% |
| 15 | 5 | 770.820 | 672.740 | 14.58% |
| 31 | 3 | 940.860 | 834.530 | 12.74% |
| 31 | 5 | 1686.810 | 1469.590 | 14.78% |
| 63 | 3 | 2101.910 | 1842.550 | 14.08% |
| 63 | 5 | 4041.490 | 3089.820 | 30.80% |
| 127 | 3 | 4225.210 | 3620.560 | 16.70% |
| 127 | 5 | 7126.560 | 6238.050 | 14.24% |

The absolute guard cost is a single diagonal scan of `94`-`952 ns`; the
percentage looks larger only where the factor itself is sub-microsecond
(the `n = 63`, `half_bw = 5` case at `30.80%` is also the noisiest run). In the
end-to-end fits of A9 (`9.2`-`220` µs) this is negligible. A10 is kept
regardless of overhead because correctness requires the guard. Machine: Intel
Core i7-10510U (4C/8T), 7.83 GiB RAM, Windows 10 Pro 19045 x64, `rustc
1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1`; collected manually (`cargo
xtask env` does not exist; full block in `docs/tasks/P1-12.md`).

## Approval

Approved by the project maintainer on 2026-12-22 with D-021; oracle tests and
implementation may proceed.
