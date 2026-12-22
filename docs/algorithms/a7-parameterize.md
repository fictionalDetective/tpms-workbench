# Algorithm dossier: A7 - curve parameterization (chord length and centripetal)

Status: `implemented` (2026-12-22; P1-12)
Used by: `tpms-fit::fit`; guide tasks P1-12

## Purpose

Turn an ordered 3D polyline into strictly increasing parameters in `[0, 1]` for
least-squares curve fitting. Chord length is the default; centripetal is the optional
choice for sharp turns.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Section 9.2.1, Equations 9.4-9.6
(chord-length and centripetal parameterization); guide Section 18.5 ("Parameterise the
traced points by chord length"); pipeline Section 20 A7 and Section 21 A7/A8.

## Interface

- Internal function `parameterize(points: &[[f64; 3]], kind: Parameterization) ->
  Result<Vec<f64>, FitError>`; public callers select the rule through
  `Parameterization::{ChordLength, Centripetal}` in `FitOpts` (decision D-021).
- Inputs: at least two finite 3D points in a `tpms_trace::Polyline`; every consecutive
  chord length finite and strictly positive; the total parameter weight finite and
  positive. `Polyline::arc_lengths` is not trusted or used; distances are recomputed from
  the points so a stale or inconsistent cached array cannot affect the fit.
- Output: `parameters.len() == points.len()`; `parameters[0] == 0.0` and
  `parameters[last] == 1.0` exactly; every later parameter is strictly larger than its
  predecessor.
- Errors (all typed `FitError`, no panics): `TooFewPoints`, `NonFinitePoint { index }`,
  `DuplicatePoint { index }` for a zero-length consecutive chord, `NonFiniteDistance
  { index }` if a chord or the accumulated total overflows, and
  `NonIncreasingParameter { index }` if normalization collapses two distinct weights to
  the same `f64` value. All validation happens before any division.

## Pseudocode

1. Reject fewer than two points and any non-finite coordinate.
2. For each segment `i = 1..m` (with `m = points.len() - 1`):
   - compute `d_i = distance_3d(points[i], points[i - 1])` with a scaled norm
     (`dx`, `dy`, `dz` scaled by their maximum magnitude, then `hypot`-style
     evaluation) so huge or tiny finite coordinates neither overflow nor underflow
     prematurely;
   - reject `d_i == 0.0` (`DuplicatePoint { index: i }`) and non-finite `d_i`;
   - set the positive increment `w_i = d_i` for chord length or `w_i = sqrt(d_i)` for
     centripetal.
3. Accumulate `total = sum(w_i)` in segment order; reject a non-finite or non-positive
   total.
4. Set `parameters[0] = 0.0`; for `i = 1..m - 1` set
   `parameters[i] = prefix[i] / total`; set `parameters[m] = 1.0` exactly.
5. Check every parameter is finite and strictly greater than its predecessor; return the
   parameter vector.

No recursion; scalar non-fused `f64` in the fixed order above (no fused multiply-add,
no reassociation of the prefix sum).

## Complexity

`O(m)` time for `m + 1` points and `O(m)` storage for the returned vector; no temporary
`Vec`s and no matrix storage. The distance scale and square root are constant work per
segment. `fit_curve` calls A7 once per candidate fit, not per sample inside A9.

## Numerical notes

- Chord length gives parameters proportional to Euclidean arc length and is the guide
  default for smooth TPMS section curves. Centripetal (`w_i = sqrt(d_i)`) reduces
  overshoot and parameter bunching at sharp turns (pipeline A7).
- Scaling before squaring avoids overflow/underflow for finite coordinates around
  `1e-150..1e150`; a zero scaled norm is the only zero-length case.
- Pinning the last parameter to exactly `1.0` keeps the clamped knot domain exact while
  the previous normalized parameter remains below one.
- Distinct points can still round to equal normalized parameters when one segment
  dominates; this is rejected as `NonIncreasingParameter` instead of producing a
  non-increasing knot placement or NaN later.
- A closed `Polyline` whose final point equals its first point is valid: only
  consecutive zero-length chords are rejected, and the closing segment has positive
  length. A single point, all-identical points and non-finite coordinates fail cleanly.
- Uniform parameters and `Polyline::arc_lengths` shortcuts are deliberately not used;
  see alternatives below.
- Deterministic tier: identical points and options give bit-identical parameters.

## Chosen variant and rejected alternatives

- **Chosen:** chord length by default with centripetal as an explicit option, computed
  from points with scaled Euclidean distances and a pinned final parameter. Matches
  guide Section 18.5 and pipeline A7, handles uneven spacing and sharp turns, and
  keeps all failure cases typed.
- **Rejected: uniform parameters** (`u_i = i / m`). Ignores point spacing and fits
  unevenly sampled traced curves poorly (pipeline A7 rejected column).
- **Rejected: reuse `Polyline::arc_lengths` directly.** The cached array is a trace
  output and is not revalidated by `fit_curve`; recomputing per-segment distances is
  cheap, guaranteed consistent with the fitted points, and required to detect
  zero-length segments.
- **Rejected: arc-length resampling of the input polyline.** Adds an interpolation step
  and changes the data being fitted without improving the least-squares system; the
  tracer's points are already an ordered dense sampling.

## Precision tier and tolerance

Deterministic tier: scalar non-fused `f64` in a fixed accumulation order. Endpoint
parameters are exact (`0.0` and `1.0`); strict increase is checked exactly (no epsilon).
The seeded oracle comparison uses `1e-14` absolute tolerance against an independent
naive implementation (pipeline Section 21 A7/A8 requires strict increase and exact
Schoenberg-Whitney coverage, checked separately in A8). No runtime epsilon or `tol.rs`
value is involved; no `tol.rs` change is proposed.

## Test oracles and invariants

- Independent naive parameterization written in the test suite: direct per-segment
  chord/centripetal sums and division; compare on seeded random polylines within
  `1e-14` absolute and check exact `0.0`/`1.0` endpoints.
- Strictly increasing parameters on every valid input; finite values; length matches
  points; deterministic repeat.
- Hand cases: two points, unit square (chord vs centripetal distinguish uneven
  spacing), collinear points, closed polyline (last point equals first), very uneven
  spacing, large/small finite coordinates (`~1e150` and `~1e-150` where representable).
- Typed failures: fewer than two points, single point, consecutive duplicate points,
  non-finite point, total-chord overflow, and a deliberately constructed normalization
  collision (`NonIncreasingParameter`). No NaN, no panic.

## Benchmark plan

Time A7 on `17`, `65`, `257` and `1,025`-point seeded polylines for both rules,
`10,000` calls per case, best of three runs, in the dev-only `fit_bench` example. Compare
the scaled-distance implementation and `sqrt` centripetal weight against a naive
`powf(0.5)`/unscaled baseline on the same inputs; record ns per call in Results. Keep
chord/centripetal unless an alternative wins by at least `1.5x` with identical output
within `1e-14`. Machine block collected manually (the repository has no
`cargo xtask env`; deviation recorded in the task card).

## Results

Implemented 2026-12-22 in `crates/tpms-fit/src/fit.rs` (`parameterize`), reached
through `fit_curve`. Seed-fixed `crates/tpms-fit/examples/fit_bench.rs`
(`RUSTC_WRAPPER` unset, `CARGO_BUILD_JOBS=3`, best of three runs, 10,000 calls per
case, seed `20261222`):

| points | rule | scaled ns/call | naive ns/call |
|---:|---|---:|---:|
| 17 | chord | 399.050 | 86.340 |
| 17 | centripetal | 421.670 | 106.710 |
| 65 | chord | 1379.380 | 194.720 |
| 65 | centripetal | 1493.130 | 274.540 |
| 257 | chord | 5676.680 | 643.990 |
| 257 | centripetal | 5704.170 | 928.500 |
| 1025 | chord | 21757.700 | 2577.270 |
| 1025 | centripetal | 22053.210 | 3603.750 |

The production path includes the A7 finite-coordinate/duplicate/overflow
validation and the scaled distance norm; the naive baseline is the direct
unscaled `sqrt`/`powf(0.5)` sum without validation. On these benchmark inputs
both agree within `1e-12`, but the naive baseline is not an admissible
replacement: it overflows/underflows for the extreme finite coordinates the
scaled norm must handle and omits the typed-error checks. The scaled/validated
A7 variant is kept. Machine: Intel Core i7-10510U (4C/8T), 7.83 GiB RAM,
Windows 10 Pro 19045 x64, `rustc 1.100.1 (20ddd0171 2026-11-25)`,
`cargo 1.100.1`; collected manually because `cargo xtask env` does not exist
(full block in `docs/tasks/P1-12.md`).

## Approval

Approved by the project maintainer on 2026-12-22 with D-021; oracle tests and
implementation may proceed.
