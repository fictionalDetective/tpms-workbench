# Algorithm dossier: A9 - least-squares curve fit with banded Cholesky

Status: `implemented` (2026-12-22; P1-12)
Used by: `tpms-fit::fit`; guide tasks P1-12, P1-14

## Purpose

Fit a clamped degree-`p` 3D B-spline curve to parameterized polyline points with both
end points interpolated exactly, solving the banded normal equations of the interior
control points by banded Cholesky in deterministic `f64`.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Section 9.2.2 (least-squares curve
approximation, normal equations N^T N P = R, Equations 9.63-9.67) and Chapter 9's
banded least-squares structure; banded Cholesky factorization and forward/back
substitution from numerical linear algebra practice. Pipeline Section 20 A9 and
Section 21 A9/A10; guide Section 17.3 (banded/sparse, not dense) and Section 18.5
(clamped cubic, endpoints interpolated).

## Interface

- Public entry `fit_curve(points: &tpms_trace::Polyline, opts: &FitOpts) ->
  Result<(BSplineCurve, FitReport), FitError>` (decision D-021). Internally A9 is
  `solve_least_squares(degree, knots, parameters, points, fixed_endpoints) ->
  Result<Vec<[f64; 3]>, FitError>`, plus the reusable banded Cholesky kernel:
  - `banded_cholesky_factor(n, half_bw, lower_band) -> Result<BandedCholesky,
    FitError>` (A9/A10);
  - `BandedCholesky::solve(&self, rhs: &mut [f64]) -> Result<(), FitError>`.
- Inputs: `p` in `1..=5`; clamped knots from A8 of length `n_c + p + 1`; strictly
  increasing parameters from A7 of length `points.len() = m + 1`, with
  `m + 1 >= n_c >= p + 1`; finite 3D points; endpoints fixed to `points[0]` and
  `points[m]` exactly. All inputs are validated by the public wrapper before A9.
- Output: `n_c` finite control points. `ctrl[0] == points[0]` and
  `ctrl[n_c - 1] == points[m]` bitwise (exact interpolation); interior control points
  solve the constrained least-squares problem. `fit_curve` wraps the result in
  `BSplineCurve::new` and evaluates error at the data parameters for `FitReport`.
- Banded kernel contract: `A` is a symmetric positive-definite banded matrix stored as
  its lower triangle, row-major with `half_bw + 1` entries per row (diagonal at offset
  zero, entry `(i, i - delta)` at offset `delta`), `1 <= n` and `half_bw >= 0`; factor
  returns banded `L` with `A = L L^T`; `solve` overwrites an `n`-element RHS with the
  solution. Non-SPD, non-finite pivots, or ill-conditioning are reported as typed
  errors from A10 (`NotPositiveDefinite`, `IllConditioned`), never as NaN or panic.
- Errors: `Spline(SplineError)` if basis/evaluation fails; A10 errors; `NonFiniteSolution`
  if a solved coordinate is not finite; `ToleranceNotMet` from the public refinement
  loop when the budget is exhausted without meeting `FitOpts::tolerance`. No
  `unwrap`/`expect`/panicking data-dependent indexing/`unsafe`.

## Pseudocode

1. Let `n = n_c - 1` be the last control index and `q = n_c - 2` the number of interior
   control points. Allocate `ctrl` of length `n_c`, initialize zeros, set
   `ctrl[0] = points[0]`, `ctrl[n] = points[m]` (bitwise copies).
2. If `q == 0` (degree 1 with two controls), return `ctrl` directly; no system to solve.
3. Allocate the lower-banded normal matrix `G` (`q * (p + 1)` zeros) and RHS
   `rhs: q x 3` zeros.
4. For each interior sample `i = 1..=m - 1` in order:
   - find `span = find_span(n, p, parameters[i], knots)` (A1);
   - compute `N[0..=p]` with A2 on stack arrays;
   - compute the residual target `r = points[i] - N[0] * points[0] - N[p] *
     points[m]` (terms whose global control index is outside `{0, n}` are absent;
     fixed coordinate loop and order);
   - for each active basis `r_idx = 0..=p` with global control index
     `j = span - p + r_idx` in `1..=n_c - 2`:
     - `a = j - 1`; for `c = 0..3`: `rhs[a][c] += N[r_idx] * r[c]`;
     - for each active basis `s_idx = 0..=p` with global control index
       `k = span - p + s_idx` in `1..=n_c - 2` and `k <= j`:
       `b = k - 1`; `G[a, a - b] += N[r_idx] * N[s_idx]` (the band offset is at most
       `p`; entries with `k > j` are added by the symmetric lower-triangle loop when
       those indices pair in the other order, or filled explicitly; the resulting lower
       triangle is exactly `N^T N`).
   - Sample endpoints `i = 0` and `i = m` are skipped: their basis is the identity and
     their controls are already fixed, so they contribute no unknown row.
5. Factor `G` by A9/A10 banded Cholesky:
   - for `i = 0..q`, for `j = max(0, i - p)..=i`:
     `sum = G(i, j) - sum_{k = max(0, i - p)..j - 1} L(i, k) * L(j, k)`;
     if `i == j`, require `sum > 0` and finite (`NotPositiveDefinite { index: i }`),
     set `L(i, i) = sqrt(sum)`; otherwise set `L(i, j) = sum / L(j, j)`;
   - compute diagonal pivots `L(i, i)` minimum and maximum and pass A10's
     `min/max < 1e-12` guard; no factor is returned if the guard fails.
6. For each coordinate `c = 0, 1, 2` in that order (factor reused, not refactored):
   - copy `rhs[0..q][c]` into a work slice;
   - forward solve `L y = b`: for `i = 0..q`,
     `y_i = (b_i - sum_{k = max(0, i - p)..i - 1} L(i, k) * y_k) / L(i, i)`;
   - back solve `L^T x = y`: for `i = q - 1..=0` in descending order,
     `x_i = (y_i - sum_{k = i + 1..=min(q - 1, i + p)} L(k, i) * x_k) / L(i, i)`;
   - reject a non-finite result as `NonFiniteSolution`; store `ctrl[i + 1][c] = x_i`.
7. Planarity exactness: for each coordinate `c = 0, 1, 2`, if all input points have the
   same coordinate value `v`, overwrite every `ctrl[j][c] = v` (bitwise). This is the
   exact solution of the normal equations for that coordinate (all RHS entries and
   endpoint values are `v`), so it preserves LSQ values while making axis-aligned
   planar fits exactly planar.
8. Return `ctrl`.

The public wrapper (`fit_curve`) repeats step 8's fit at control counts
`min, min + 2, ...` up to `min(max_control_points, points.len())`, calling A7 once,
A8/A9 per candidate, evaluating the fitted curve at the data parameters, and accepting
the first candidate whose maximum Euclidean sample error is `<= tolerance`; otherwise it
returns `ToleranceNotMet` with the achieved error, budget count and iteration count.
Coordinates use fixed scalar non-fused `f64` order; no SIMD/thread reduction.

## Complexity

- Normal-equation build: `O(m * p^2)` time and `O(q * p)` band storage; each sample has
  at most `p + 1` active basis values, each pair updates one band entry. No dense
  `q x q` matrix is allocated.
- Banded Cholesky factor: `O(q * p^2)` time, `O(q * p)` storage; band stride is
  `p + 1` (4 for cubic, matching guide Section 18.5's "bandwidth 4").
- Three coordinate solves reuse one factorization: `O(q * p)` time per coordinate,
  `O(q)` work vector; total `O(q * p)`.
- One candidate fit is `O(m * p^2 + q * p^2)` time and `O(m + q * p)` memory
  (parameters, knots, band, controls). For typical cubic curves `p = 3` is a small
  constant.
- Refinement repeats the fit for `O(log(count / min))` / `O(B / 2)` budget steps; each
  candidate is independent and deterministic.

## Numerical notes

- The normal equations square the condition number (pipeline A9); clamped cubic basis
  matrices with valid Schoenberg-Whitney knots are well conditioned in `f64`, and A10
  guards near-singular systems instead of trusting them blindly.
- Endpoints are fixed by elimination (subtracting `N_0 P_0 + N_n P_n` from each interior
  target) rather than by large weights, so the endpoint interpolation is exact without
  distorting the normal matrix. Endpoint basis identities make the skipped endpoint rows
  contribute no interior unknown.
- Parameters exactly at an interior knot use A1's right-open span and A2's right-hand
  limit; samples at `u = 0` and `u = 1` are handled by exact endpoint controls.
- The interior unknown count `q = n_c - 2` includes `q = 0` for a degree-1 line; the
  zero-size system is bypassed. With `n_c <= m + 1` and Schoenberg-Whitney coverage the
  normal matrix is SPD for non-degenerate data; rank-deficient data reaches A10's typed
  failure.
- Planarity: all coordinates share the same basis and banded factor, so a plane relation
  `n · Q_i = d` is preserved by the linear solve up to rounding; constant coordinates
  are overwritten with the input constant for exact axis-aligned planarity. A tilted
  plane's fitted control points and evaluated curve stay within the stated test
  tolerance of the plane.
- Uneven point spacing is handled by A7/A8; repeated parameters/zero-length chords are
  rejected before A9. Closed polylines with first point equal to last are valid and
  produce coincident fixed endpoints.
- All arithmetic is scalar non-fused `f64` in the loop order above (deterministic
  tier); no `f64::mul_add`, no `unsafe`, no panics.

## Chosen variant and rejected alternatives

- **Chosen:** banded Cholesky of the endpoint-eliminated normal equations, half-bandwidth
  `p` with `p + 1` stored lower entries per row, one factorization reused for all three
  coordinates. Matches pipeline A9, guide Section 17.3/18.5, and the D-020 custom-core
  decision (zero runtime dependencies).
- **Rejected: dense normal-equation Cholesky.** `O(q^3)` time and `O(q^2)` memory; kept
  only as the independent test oracle for small matrices. Pipeline A9 rejected dense
  solve.
- **Rejected: `faer` or a generic sparse solver.** Adds a product dependency and solver
  overhead for a constant bandwidth `p <= 5`; D-020 keeps the core self-contained and
  no dependency approval exists.
- **Rejected: banded QR as the default.** Slower at cubic and unnecessary for valid
  knots; banded QR remains the pipeline's permitted fallback but P1-12 chooses A10's
  typed ill-conditioned error (dossier A10) and records that limit.
- **Rejected: unconstrained LSQ with penalties on endpoints.** Distorts the normal
  matrix and cannot make endpoint interpolation exact; elimination of fixed endpoints is
  cleaner and matches "end points interpolated" in guide Section 18.5.

## Precision tier and tolerance

Deterministic tier: scalar non-fused `f64`, fixed sample and active-basis accumulation
order, single reused banded factor. Required tolerances from pipeline Section 21 A9/A10:
control points recovered from data sampled from a spline with the same knots within
`1e-10`, normal-equation residual `1e-12` relative, and banded Cholesky equals a dense
Cholesky oracle on random banded SPD matrices within `1e-12` relative. The fit
acceptance tolerance is the caller's `FitOpts::tolerance` in input coordinate units
(default `1e-3`, matching the guide's `1e-3 * L` relative tolerance when scales are
mapped; see D-021); no `tol.rs` value is changed or introduced. SciPy reference fixture
(dev-only, if committed) compares control points at `1e-10`.

## Test oracles and invariants

- **Dense Cholesky oracle:** naive dense factorization/solve in tests on seeded random
  banded SPD matrices (`n = 1..=64`, half-bandwidth `1..=5`), comparing banded solve to
  dense solve within `1e-12` relative and checking `A = L L^T` / residuals; includes
  `q = 1`, `q = 2`, diagonal and maximal-band cases.
- **Known-spline recovery:** build a target curve with A8 knots for a chosen `p`/`n_c`,
  sample points at chosen strictly increasing parameters, solve A9 with those parameters
  and knots, and require all control points to match the target within `1e-10`
  (endpoints bit-exact); check the normal-equation residual `<= 1e-12` relative.
- **Endpoints/planarity:** fixed controls bit-identical to first/last input points;
  evaluated endpoints match them exactly/within `1e-15`; constant-coordinate plane
  yields exactly constant control coordinates; a tilted plane keeps control points and
  dense curve samples within `1e-12` (or stated tight tolerance) of the plane; planar
  circle/polyline stays planar after `fit_curve`.
- **Public fit acceptance:** analytic section-like polylines (circle/ellipse in a plane,
  gyroid-like sinusoidal curve, helix/uneven spacing, closed polyline) fitted with
  `fit_curve` under a stated tolerance (e.g. `eps = 1e-3 * L` mapped to test units),
  checking achieved max/mean error, worst parameter, control count, iterations, and
  deterministic repeat; fixed `min == max` gives `iterations == 1`; budget exhaustion
  returns `ToleranceNotMet`.
- **Edge cases:** degrees 1-5; minimal controls `p + 1`; maximum controls equal to sample
  count; two-point degree-1 line; single point, duplicate consecutive points, non-finite
  points, uneven spacing, closed first==last; `FitOpts` validation errors
  (`UnsupportedDegree`, `InvalidTolerance`, `InvalidControlPointBounds`, `TooFewPoints`);
  every error `Display`/`Error` check; no panics.
- **A10 guard:** deliberately singular/rank-deficient matrix -> `NotPositiveDefinite`;
  ill-scaled SPD matrix with pivot ratio below `1e-12` -> `IllConditioned`; moderate SPD
  matrices pass; guard tested through the same factor kernel and via a deliberately
  degenerate fit input where possible.
- **Cross-implementation fixture (dev-only):** `tools/oracle/gen_fit_fixtures.py`
  (SPDX, NumPy/SciPy dev tooling, seeded) emits `crates/tpms-fit/tests/fixtures/
  fit_scipy.json` with explicit clamped knots, parameters, points and dense least-squares
  reference control points computed by NumPy/SciPy; Rust tests compare A9 controls at
  `1e-10`. No fixture number is typed by hand and SciPy/NumPy are never shipped. If
  fixture generation is impractical in this task, the reason is recorded in the task
  card and the in-repo oracle above remains mandatory.

## Benchmark plan

Use the dev-only `crates/tpms-fit/examples/fit_bench.rs` (`RUSTC_WRAPPER` unset,
`CARGO_BUILD_JOBS=3`, seeded, best of three). Time A9/A10 banded factor + 3-RHS solve and
end-to-end `fit_curve` at degrees 3 and 5, band half-widths 3/5, control counts
`7/15/31/63` and sample counts `65/257/1,025`, `1,000`–`10,000` repetitions per case.
Baseline: independent dense normal-equation Cholesky (and a naive dense solve) on the
same inputs. Record ns per fit/call and speedups in Results; keep A9 unless an alternative
wins by at least `1.5x` in a profiled path with identical results within `1e-12`.
Machine block collected manually (`cargo xtask env` does not exist; deviation recorded in
the task card). A7/A8 have their own measurements in their dossiers; the example also
prints the end-to-end fit time used in the per-task table.

## Results

Implemented 2026-12-22 in `crates/tpms-fit/src/fit.rs` (`solve_least_squares`,
`assemble_normal_equations`, `solve_interior_coordinates`,
`banded_cholesky_factor`, `BandedCholesky::solve`). Tests verify the committed
`SciPy` fixture (26,555-byte CRLF working file, SHA-256
`fa77be9a8ea3c147d81a4f44df0f290791b843d127b2f552864f2b0385945f88`;
25,120-byte LF Git blob, SHA-256
`947768abdfa758e67527dcc1a24f6eeb854f5f5c1d4eea90a467de3c9605d96b`) within
`1e-10`, dense-Cholesky equality within `1e-12` relative, and known-spline
recovery within `1e-10` with normal-equation residual `<= 1e-12` relative.

Seed-fixed `crates/tpms-fit/examples/fit_bench.rs` (`RUSTC_WRAPPER` unset,
`CARGO_BUILD_JOBS=3`, best of three, seed `20261222`). Factor + three-RHS solve
on random banded SPD matrices (2,000 calls per case):

| n | half_bw | banded ns | dense ns | speedup |
|---:|---:|---:|---:|---:|
| 5 | 3 | 736.500 | 946.600 | 1.29x |
| 5 | 4 | 796.200 | 949.800 | 1.19x |
| 13 | 3 | 1482.150 | 3180.350 | 2.15x |
| 13 | 5 | 1798.900 | 2476.500 | 1.38x |
| 29 | 3 | 2940.150 | 10768.650 | 3.66x |
| 29 | 5 | 3862.250 | 10745.600 | 2.78x |
| 61 | 3 | 7662.700 | 60693.550 | 7.92x |
| 61 | 5 | 9791.450 | 60902.300 | 6.22x |

End-to-end `fit_curve` versus an independent dense normal-equation Cholesky
baseline doing the same A7/A8, curve construction and sample-error evaluation
(1,000 calls per case):

| samples | degree | n_ctrl | banded ns | dense ns | speedup |
|---:|---:|---:|---:|---:|---:|
| 65 | 3 | 7 | 9187.200 | 11455.800 | 1.25x |
| 65 | 3 | 15 | 10433.700 | 15307.800 | 1.47x |
| 65 | 3 | 31 | 12362.400 | 29598.500 | 2.39x |
| 65 | 3 | 63 | 15536.000 | 96164.600 | 6.19x |
| 65 | 5 | 7 | 12627.900 | 14871.700 | 1.18x |
| 65 | 5 | 15 | 15000.000 | 19267.900 | 1.28x |
| 65 | 5 | 31 | 17612.200 | 33952.200 | 1.93x |
| 65 | 5 | 63 | 21919.900 | 96111.100 | 4.38x |
| 257 | 3 | 7 | 32516.600 | 38297.600 | 1.18x |
| 257 | 3 | 15 | 35366.000 | 46777.200 | 1.32x |
| 257 | 3 | 31 | 38444.900 | 70551.000 | 1.84x |
| 257 | 3 | 63 | 42799.600 | 146911.200 | 3.43x |
| 257 | 5 | 7 | 45886.100 | 52063.300 | 1.13x |
| 257 | 5 | 15 | 51980.300 | 62266.900 | 1.20x |
| 257 | 5 | 31 | 57578.400 | 89926.300 | 1.56x |
| 257 | 5 | 63 | 60693.200 | 164423.500 | 2.71x |
| 1025 | 3 | 7 | 127075.500 | 140175.000 | 1.10x |
| 1025 | 3 | 15 | 134137.900 | 172771.700 | 1.29x |
| 1025 | 3 | 31 | 135289.700 | 223993.600 | 1.66x |
| 1025 | 3 | 63 | 148227.100 | 368281.500 | 2.48x |
| 1025 | 5 | 7 | 181702.500 | 200457.400 | 1.10x |
| 1025 | 5 | 15 | 203760.900 | 231932.800 | 1.14x |
| 1025 | 5 | 31 | 207762.500 | 296866.400 | 1.43x |
| 1025 | 5 | 63 | 220395.900 | 445593.900 | 2.02x |

The banded solver wins in every measured configuration, with the advantage
growing with control count; the dense baseline is kept only as a test/benchmark
oracle. No alternative met the 1.5x replacement rule, so banded Cholesky stays.
Machine: Intel Core i7-10510U (4C/8T), 7.83 GiB RAM, Windows 10 Pro 19045 x64,
`rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1`; collected manually
(`cargo xtask env` does not exist; full block in `docs/tasks/P1-12.md`).

## Approval

Approved by the project maintainer on 2026-12-22 with D-021; oracle tests and
implementation may proceed.
