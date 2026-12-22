# Algorithm dossier: A8 - least-squares knot placement (Schoenberg-Whitney)

Status: `implemented` (2026-12-22; P1-12)
Used by: `tpms-fit::fit`; guide tasks P1-12, P1-14

## Purpose

Build the clamped degree-`p` knot vector for a given control-point count and ordered
data parameters so every knot span contains at least one data parameter
(Schoenberg-Whitney condition), avoiding empty spans and singular normal equations.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Section 9.2.2, Equations 9.68 and 9.69
(least-squares knot spacing); interpolation averaging Equation 9.8 is the related
interpolation rule. Pipeline Section 20 A8 and Section 21 A7/A8; guide Section 18.5
(clamped cubic knot vector).

## Interface

- Internal function `placement_knots(degree: usize, control_points: usize, parameters:
  &[f64]) -> Result<Vec<f64>, FitError>`; called by A9 for each candidate control count
  during `fit_curve` refinement.
- Inputs: `p` in `1..=5`; `n_c` control points with `p + 1 <= n_c`; `parameters` from
  A7 with `m + 1 = parameters.len() >= n_c`, finite and strictly increasing with
  `parameters[0] == 0.0` and `parameters[m] == 1.0`. The `n_c <= parameters.len()` rule
  is required for the approximation rule below and matches the endpoint-constrained
  least-squares row count.
- Output: knot vector of length `n_c + p + 1`; first `p + 1` entries exactly `0.0`,
  last `p + 1` entries exactly `1.0`; `S = n_c - p` spans and `S - 1 = n_c - p - 1`
  strictly increasing interior knots:
  `U[p + j] = parameters[floor(j * (m + 1) / S)]` for `j = 1..=S - 1`, using checked
  integer arithmetic for the floor index.
- Postconditions: finite, nondecreasing vector accepted by `BSplineCurve::new`
  (A1-A4); interior multiplicity exactly one; domain `[0, 1]`; every knot span
  `[U[k], U[k + 1])` for `k = p..=n_c - 1` contains at least one data parameter (the
  final span also contains `parameters[m] = 1.0` under the upper-end convention).
- Errors (typed `FitError`): `UnsupportedDegree`, `InvalidControlPointBounds` or
  `TooFewPoints` when `n_c` is out of range for the parameters, non-finite or
  non-increasing parameters (`NonIncreasingParameter`/`NonFinitePoint`), and
  `IndexOverflow` if the checked index arithmetic overflows. No panic paths.

## Pseudocode

1. Validate `p` in `1..=5`, `n_c >= p + 1`, and `parameters.len() >= n_c`; validate
   finite strictly increasing parameters with exact `0.0`/`1.0` ends.
2. Let `count = parameters.len()` (`m + 1`), `spans = n_c - p`.
3. Allocate `knots` of length `n_c + p + 1`, filled with `0.0`.
4. Set the last `p + 1` entries (`n_c..=n_c + p`) to `1.0`.
5. For `j = 1..=spans - 1`:
   - compute `idx = floor(j * count / spans)` with checked multiplication/division;
   - set `knots[p + j] = parameters[idx]` (an exact copy; no averaging).
6. Return `knots`.

No recursion, no numerical root finding, no epsilon comparisons.

## Complexity

`O(n_c + parameters.len())` for validation plus `O(n_c)` construction; the returned knot
vector is the only allocation (`n_c + p + 1` values). Index selection is constant work
per interior knot; no basis evaluation or matrix access.

## Numerical notes

- Interior knots are copied bit-for-bit from data parameters, so each span boundary is
  an actual fit parameter. With A1's right-open convention (`U_k <= u < U_{k+1}`), a
  parameter equal to a knot belongs to the span on its right; the first span contains
  `u_0 = 0`, every later span starts at its selected parameter, and the last span
  contains both its left data parameter and `u_m = 1`. Hence Schoenberg-Whitney holds
  by construction without tolerance snapping.
- Since `n_c <= count` and `p >= 1`, `spans = n_c - p < count`, so
  `floor(j * count / spans)` increases by at least one for each `j`; selected indices
  lie in `1..=count - 2`, strictly inside the parameter list. No interior knot equals
  `0.0` or `1.0`, and no interior knot repeats.
- Even sharply uneven parameter spacing (ratio up to `1e6` in tests) is handled because
  the rule distributes by parameter count, not by physical width; each span gets at
  least one parameter regardless of spacing.
- Minimal control count `n_c = p + 1` gives `spans = 1` and no interior knots (single
  clamped Bezier span). Maximum `n_c = count` still leaves `spans = count - p >= 1`
  and valid interior indices. `n_c > count` is rejected rather than generating an
  empty last span or an underdetermined system.
- `parameters` equality is exact; repeated parameters are rejected by A7 before A8, and
  A8 revalidates its own input for direct internal tests.
- Deterministic: integer index selection and copied `f64` values; no dependence on
  iteration order or rounding beyond the exact index computation.

## Chosen variant and rejected alternatives

- **Chosen:** parameter-count spacing with floor-selected data-parameter indices
  (`d = (m + 1) / (n - p + 1)` in the book's least-squares notation, with
  `n + 1 = n_c` control points), giving strictly interior knots and guaranteed
  Schoenberg-Whitney coverage.
- **Rejected: uniform interior knots** (`j / (S)`). Can leave spans with no data
  parameter for uneven spacing, making the normal matrix singular or badly conditioned
  (pipeline A8 rejected column).
- **Rejected: interpolation averaging Equation 9.8.** It assumes as many control points
  as interpolation data and does not by itself guarantee a non-empty span for every
  approximation knot when `n_c < m + 1`; kept for a future interpolation path, not
  P1-12.
- **Rejected: adaptive error-driven knot insertion (A12/Boehm).** Deferred to the later
  refinement work; P1-12 refinement changes the control count by whole-vector refits
  per guide Section 18.5, and knot insertion is not yet approved or implemented.

## Precision tier and tolerance

Deterministic tier: exact `f64` knot copies and integer index arithmetic; no runtime
tolerance or `tol.rs` value. Tests check knot length, exact clamping
(`0.0`/`1.0` bit equality), strict interior increase, and Schoenberg-Whitney span
coverage exactly (membership comparisons, no epsilon). Pipeline A7/A8 tolerance is
"exact".

## Test oracles and invariants

- Independent naive oracle recomputes
  `floor(j * count / spans)` in a test helper (using a different direct loop) and checks
  exact equality with A8 for seeded parameters, degrees 1-5, and every valid
  `n_c` from `p + 1` to `parameters.len()`.
- Structural invariants on every result: length `n_c + p + 1`; first/last `p + 1` knots
  exactly `0.0`/`1.0`; strict increase over interior knots; `BSplineCurve::new` accepts
  the resulting `(p, knots, n_c controls)` shape.
- Schoenberg-Whitney direct check: for every span `k = p..=n_c - 1`, there exists a
  parameter `u` with `U[k] <= u < U[k + 1]` (with `u_m = 1.0` satisfying the last span's
  upper-end rule); count parameters per span and assert each is at least one.
- Hand cases: minimal `n_c = p + 1` (no interior knots), maximal `n_c = count`, two
  points with degree 1, uneven parameters (spacing ratio `1e6`), large parameter list.
- Typed failures: unsupported degree, too few parameters, too few controls, reversed or
  non-finite parameters, `n_c > parameters.len()`. No panic, no NaN.

## Benchmark plan

Time A8 on parameter counts `17`, `65`, `257` and `1,025` with control counts
`p + 1`, `7`, `15` and `31` (degree 3 and degree 5), `10,000` calls per case, best of
three runs, in the dev-only `fit_bench` example. Compare against a floating-point
`floor(j as f64 * (count as f64 / spans as f64))` baseline on the same inputs and record
ns per call; keep the integer/checked rule unless a baseline wins by `1.5x` with
identical indices and guaranteed exact span coverage. Machine block collected manually
(`cargo xtask env` does not exist; deviation in the task card).

## Results

Implemented 2026-12-22 in `crates/tpms-fit/src/fit.rs` (`placement_knots`).
Seed-fixed `crates/tpms-fit/examples/fit_bench.rs` (`RUSTC_WRAPPER` unset,
`CARGO_BUILD_JOBS=3`, best of three runs, 10,000 calls per case, seed
`20261222`); every measured case matched the floating baseline's indices on the
seeded inputs:

| params | degree | n_ctrl | checked ns/call | float ns/call |
|---:|---:|---:|---:|---:|
| 17 | 3 | 4 | 72.660 | 62.330 |
| 17 | 3 | 7 | 89.670 | 76.050 |
| 17 | 3 | 15 | 121.820 | 101.820 |
| 17 | 5 | 6 | 82.610 | 66.410 |
| 17 | 5 | 7 | 83.550 | 71.310 |
| 17 | 5 | 15 | 113.180 | 98.400 |
| 65 | 3 | 4 | 129.150 | 65.210 |
| 65 | 3 | 7 | 138.620 | 78.440 |
| 65 | 3 | 15 | 166.830 | 104.440 |
| 65 | 3 | 31 | 213.070 | 162.140 |
| 65 | 5 | 6 | 125.630 | 63.980 |
| 65 | 5 | 7 | 127.970 | 70.550 |
| 65 | 5 | 15 | 156.660 | 95.060 |
| 65 | 5 | 31 | 206.010 | 156.440 |
| 257 | 3 | 4 | 284.600 | 62.120 |
| 257 | 3 | 7 | 284.400 | 72.510 |
| 257 | 3 | 15 | 313.700 | 98.350 |
| 257 | 3 | 31 | 370.830 | 157.410 |
| 257 | 5 | 6 | 276.770 | 62.070 |
| 257 | 5 | 7 | 279.860 | 68.120 |
| 257 | 5 | 15 | 308.620 | 191.460 |
| 257 | 5 | 31 | 352.140 | 143.810 |
| 1025 | 3 | 4 | 850.940 | 59.960 |
| 1025 | 3 | 7 | 856.120 | 70.030 |
| 1025 | 3 | 15 | 884.840 | 95.430 |
| 1025 | 3 | 31 | 892.140 | 149.950 |
| 1025 | 5 | 6 | 878.820 | 57.480 |
| 1025 | 5 | 7 | 854.130 | 64.210 |
| 1025 | 5 | 15 | 882.050 | 92.680 |
| 1025 | 5 | 31 | 947.460 | 153.100 |

The checked integer rule is slower mainly because it revalidates the full
parameter vector (`O(parameters.len())`) on every call, whereas the float
baseline only computes the interior indices; that validation is part of A8's
direct-call contract. The float `floor(j * (count / spans))` baseline also
does not guarantee exact floor indices or Schoenberg-Whitney coverage for
arbitrary counts. It is therefore not an admissible alternative under the
dossier's rule, and the integer/checked variant is kept. Machine: Intel Core
i7-10510U (4C/8T), 7.83 GiB RAM, Windows 10 Pro 19045 x64, `rustc 1.100.1
(20ddd0171 2026-11-25)`, `cargo 1.100.1`; collected manually (`cargo xtask env`
does not exist; full block in `docs/tasks/P1-12.md`).

## Approval

Approved by the project maintainer on 2026-12-22 with D-021; oracle tests and
implementation may proceed.
