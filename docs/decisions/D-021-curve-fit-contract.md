# D-021: Curve-fit contract, control-point refinement and conditioning policy

- **Status:** accepted (maintainer approval 2026-12-22; P1-12)
- **Date:** 2026-12-22
- **Deciders:** project maintainer (delegated to the agent for P1-12)
- **Guide:** §17.3 fitting design; §18.2 tolerances; §18.5 curve fitting;
  §18.8 P1-12; §20 `tpms-fit` API sketch (`fit_curve`, `FitReport`);
  pipeline §20 A7-A10 and §21; D-016 (fixed section-plane coordinate);
  D-020 (custom B-spline core)

## Context

Guide §18.5 specifies chord-length parameterisation, a clamped cubic knot
vector, least squares with the end points interpolated and a banded Cholesky
solve. Pipeline §20 sharpens this into A7-A10: optional centripetal
parameterisation, Schoenberg-Whitney knot placement instead of uniform interior
knots, endpoint-eliminated banded Cholesky of the normal equations, and a
pivot-ratio conditioning guard. Guide §20 sketches
`fit_curve(&Polyline, &FitOpts) -> Result<(BSplineCurve, FitReport), FitError>`
but does not fix `FitOpts`/`FitReport` fields, the error taxonomy, the
control-point budget or the conditioning fallback.

`BSplineCurve` already exists in `tpms-fit` with private fields, a validated
`BSplineCurve::new` constructor and read-only getters (P1-11, D-020), and
`tpms-trace` already produces axis-aligned planar `Polyline`s whose fixed
coordinate is exact (D-016). P1-12 must add curve fitting without weakening
those contracts, adding a product dependency, or introducing a second spline
representation.

## Decision

**Implement P1-12 as a deterministic `tpms-fit::fit` module with an absolute
sample-error tolerance, explicit control-point bounds, A7-A10 and typed
failures; return a validated `BSplineCurve` and a complete `FitReport`.**

- **Public API.** Re-export `fit_curve`, `FitOpts`, `FitReport`, `FitError` and
  `Parameterization` from `tpms-fit`, plus the documented default constants.
  `fit_curve(points: &tpms_trace::Polyline, opts: &FitOpts) ->
  Result<(BSplineCurve, FitReport), FitError>` uses the existing
  `BSplineCurve::new`/`degree`/`knots`/`ctrl` API rather than guide §20's
  public-field sketch. `FitOpts` carries `degree` (default `3`),
  `parameterization` (`ChordLength` default, `Centripetal` option),
  `tolerance` (default `1e-3`, finite and strictly positive),
  `min_control_points` (default `4`) and `max_control_points` (default `64`).
  Bounds must satisfy `max >= min >= degree + 1`; `max` is an upper bound and
  the effective budget is capped at `points.len()`. Callers map the guide's
  `eps = 1e-3 * L` to an absolute `tolerance` in polyline coordinate units.
- **Data and parameterisation (A7).** Only `Polyline::points` is fitted;
  `arc_lengths` and `closed` are not trusted or required to be consistent. All
  parameters are recomputed from scaled Euclidean chord distances, with `0.0`
  and `1.0` exact, strict increase checked exactly, and typed errors for
  non-finite points/distances, consecutive duplicates and any normalization
  collapse. Closed polylines whose first point equals their last are valid.
- **Knots (A8).** Interior knots are parameter-count-spaced copies of data
  parameters (`floor(j * count / spans)`), not uniform knots: every knot span
  contains a data parameter, satisfying Schoenberg-Whitney by construction and
  replacing guide §18.5's "uniform interior knots at first" as required by
  pipeline §20/§21. Clamped ends are exact `0.0`/`1.0`.
- **Fit and refinement (A9/A10).** Endpoints are fixed bitwise to the first and
  last input points and eliminated from the normal equations. Interior control
  points are solved by banded Cholesky (half-bandwidth `p`, one factor reused
  for all three coordinates, scalar non-fused `f64` in fixed order) and
  wrapped with `BSplineCurve::new`. Refinement tries candidate control counts
  from `min_control_points`, adding `2` at each retry, clamping to the
  effective budget, and accepts the first whose maximum Euclidean distance at
  the A7 parameters is `<= tolerance`. Exhaustion returns
  `ToleranceNotMet { report }` with the final candidate's achieved report.
  A non-positive/non-finite pivot returns `NotPositiveDefinite`; a Cholesky
  diagonal pivot ratio `min/max < 1e-12` returns `IllConditioned` (the
  pipeline's permitted typed-error fallback; banded QR is not implemented in
  P1-12).
- **Report.** `FitReport` carries `max_error`, `mean_error` (Euclidean sample
  errors at the A7 parameters, including the exact endpoints), `control_points`,
  `iterations` (candidate fits attempted) and `worst_parameter` (the first data
  parameter attaining the maximum).
- **Planarity.** Because the solve is coordinatewise and the basis forms a
  partition of unity, inputs in any plane remain in that plane up to rounding.
  For an axis-aligned section plane, any input coordinate constant across all
  points is written bitwise into every control point, so the fitted curve keeps
  that coordinate exactly (the P1-12 "planar curves stay planar" acceptance).
  No arbitrary-plane detection or snapping is added.
- **Errors and scope.** `FitError` is a typed error enum covering option
  validation, parameterisation, knot/index overflow, wrapper `SplineError`,
  banded-system shape/finiteness, `NotPositiveDefinite`, `IllConditioned`,
  `NonFiniteSolution` and `ToleranceNotMet`. All arithmetic is panic-free with
  no `unsafe`, `unwrap`/`expect` or data-dependent panicking indexing.
  `tpms-fit` adds only the allowed internal path dependency on `tpms-trace`;
  the banded Cholesky helper stays crate-internal for P1-12 and low-level
  A9/A10 tests live under `#[cfg(test)]` in `src/fit.rs`, while public
  behaviour is tested in `crates/tpms-fit/tests/fit.rs`.

## Consequences

- P1-12 gets a stable curve-fit API and a complete error/report surface that
  P1-13 (Coons-Newton sampling) and P1-14/P1-15 can call without reworking
  tolerance or endpoint semantics.
- Defaults are bounded (`max_control_points = 64`) and explicit; callers with
  small polylines or non-cubic degrees must set compatible bounds rather than
  relying on hidden clamps.
- A10 returns a typed error instead of silently solving an ill-conditioned
  normal system. If real traced section curves later hit the guard, adding
  banded QR is a new decision, not an unrecorded fallback.
- Axis-aligned section curves from `tpms-trace` preserve their fixed coordinate
  bitwise through fitting, which is directly useful for cap faces and shared
  patch boundaries. Oblique planar fits are planar only to floating-point
  rounding, matching the basis partition-of-unity argument.
- The guide's public-field `BSplineCurve` sketch and uniform-knot suggestion
  remain superseded by D-020/P1-11 and pipeline A8; no guide file is edited.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Public `FitOpts`/`FitReport` fields left open until P1-14 | P1-12's acceptance needs an explicit tolerance and budget; changing the contract after curve fitting ships would churn callers and tests. |
| Relative tolerance based on polyline length with no caller input | Hides the `eps = 1e-3 * L` mapping inside `tpms-fit`, mixes coordinate scales, and conflicts with the guide's caller-owned tolerance policy. |
| Uniform interior knots | Can leave spans without data parameters and make the normal system singular; pipeline A8 requires Schoenberg-Whitney spacing. |
| Banded QR fallback in P1-12 | A second solver and benchmark surface not yet justified by traced data; pipeline A10 explicitly allows returning a typed ill-conditioned error. |
| Silently clamp or ignore invalid control-point bounds | Hides caller mistakes and can produce misleading `iterations`/`control_points`; typed validation errors are clearer. |
| Project every fitted control point onto an inferred arbitrary plane | Requires plane detection heuristics, changes the least-squares solution and can break exact normal-equation residuals; axis-aligned section planes are preserved exactly without it. |
