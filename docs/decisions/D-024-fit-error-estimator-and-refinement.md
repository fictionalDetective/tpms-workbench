# D-024: Fit-error estimator and control-point refinement with a budget

- **Status:** accepted (maintainer approval delegated for P1-15)
- **Date:** 2026-12-23
- **Deciders:** project maintainer (delegated to the agent for P1-15)
- **Guide:** §17.3 fitting design; §18.5 error estimate and refinement loop;
  §18.8 P1-15; §20 `tpms-fit` API (`fit_patch`, `FitOpts`, `FitReport`);
  pipeline §20 N5 and A12; D-018/D-020/D-021/D-023

## Context

P1-14 (D-023) implemented `fit_patch` as one deterministic fixed-boundary
separable least-squares solve. It validates `SurfaceSpec` only syntactically
and measures a Euclidean error over the supplied `SampleGrid`; it does not
evaluate the field, does not run the geometric level-set estimator
`abs(f(S) - c) / ||grad f(S)||` on a denser grid, and does not increase control
counts. `FitOpts::min_control_points` and `max_control_points` are validated
but unused, and D-023 explicitly hands refinement, the denser-grid estimator
and the control-point budget to P1-15/N5.

Guide §18.5 fixes the loop: evaluate the fitted surface on a grid four times
denser than the sample grid, compute the geometric error estimate at every
evaluated point, and while the maximum estimate exceeds `eps` increase the
number of control points in both directions by two and refit. The loop stops
at a maximum control-point budget and reports the achieved error; it must never
silently accept a patch that misses tolerance. For the Phase 1 spike every
patch and every shared edge in a cell uses the same resolution, so refinement
must keep paired and shared boundary curves consistent. `tpms-fit` may depend
only on `tpms-trace`, so the estimator cannot name `tpms_field` types; the
public `SurfaceSpec` exposes the field and its `eval`/`grad` methods.

## Decision

**Keep `fit_patch` as the single fixed-boundary solve, and add a separate
`tpms-fit::refine` layer with a four-times-denser geometric error estimator,
deterministic shape-preserving edge knot insertion (A12 Boehm, two insertions
per direction per step), and a refinement loop bounded by
`FitOpts::max_control_points` that returns the achieved report in
`ToleranceNotMet` when the budget is exhausted.**

- **Public API.** Re-export from `tpms-fit` (module `refine` public, like
  `bspline`, `fit` and `surface`):
  - `estimate_patch_error(surface: &BSplineSurface, spec: &SurfaceSpec<'_>,
    resolution: (usize, usize)) -> Result<PatchErrorEstimate, FitError>`
  - `PatchErrorEstimate { max_error: f64, mean_error: f64, samples: usize,
    worst_parameter: f64, worst_parameter_v: f64 }`
  - `refine_patch_edges(edges: &PatchEdges) -> Result<PatchEdges, FitError>`
  - `fit_patch_refined(g: &SampleGrid, edges: &PatchEdges, spec:
    &SurfaceSpec<'_>, opts: &FitOpts) -> Result<(BSplineSurface, FitReport),
    FitError>`
  - `MAX_ERROR_ESTIMATE_SAMPLES: usize = 4_000_000`, the hard allocation bound
    on a single estimator grid.
- **Unchanged P1-14 contract.** `fit_patch` keeps the guide §20 signature and
  its single-fit semantics, including its Euclidean sample-grid report and its
  `ToleranceNotMet` gate. The validation rules and error variants of D-023 are
  unchanged. `fit_patch_refined` calls the same internal candidate solver
  without the sample-tolerance gate, because the refinement acceptance measure
  is the dense geometric estimate, not the sample-grid Euclidean error.
- **Dense estimator grid (N5).** For a sample grid `nu x nv` the default dense
  resolution is `dense_u = 4*(nu - 1) + 1`, `dense_v = 4*(nv - 1) + 1`: four
  subintervals per sample interval, i.e. grid spacing four times finer,
  including both endpoints and every original sample parameter. The estimator
  takes an explicit `resolution` so it can be tested on its own; `resolution`
  must have both sides at least 2 and checked product at most
  `MAX_ERROR_ESTIMATE_SAMPLES` (`InvalidEstimateResolution { nu, nv }`). At
  each dense node in row-major `(i, j)` order with `u = i/(dense_u - 1)` and
  `v = j/(dense_v - 1)`:
  1. `S = eval_surface(surface, u, v)` (A4, mapped to `FitError::Spline`);
  2. `value = spec.field.eval(S)` and `gradient = spec.field.grad(S)`; a
     field error is `FieldEvaluation { sample }` (the `EvalError` payload is
     not nameable without a `tpms-field` dependency, so this variant has no
     source);
  3. require `spec.level`, the field value and all gradient components finite
     (`NonFiniteField { sample }`); compute the overflow-safe norm
     `gx.hypot(gy).hypot(gz)`;
  4. reject a non-finite norm with `NonFiniteField { sample }`, and a finite
     non-positive norm or a norm strictly below
     `tpms_trace::DEFAULT_MIN_GRADIENT` (`1e-6`) with
     `DegenerateGradient { sample, gradient_norm }`;
  5. compute `residual = abs(value - level)` and
     `error = residual / gradient_norm`; a non-finite residual, error, running
     sum or mean is `NonFiniteError { sample }`;
  6. accumulate the sum in fixed row-major order and keep the first strict
     maximum, recording its `(u, v)`; `mean_error = sum / samples`.
  `spec.tol` is the projection tolerance used by P1-13 sampling and is not the
  fit acceptance threshold; `opts.tolerance` is `eps`. A non-finite
  `spec.level` is `InvalidLevel`.
- **Edge refinement (A12 Boehm).** `refine_patch_edges` validates that the four
  curves have one common degree, paired bitwise knots and control counts,
  exact `[0, 1]` clamping and bitwise shared corners (the existing D-023
  edge/corner errors), then inserts one new knot into each curve of a pair so
  that each direction gains exactly two control points per call. Each
  insertion picks the midpoint of the widest distinct-knot span in `(0, 1)`
  (lowest span index on a tie) and applies Boehm's single-knot insertion
  `Q_i = alpha_i * P_i + (1 - alpha_i) * P_{i-1}` with
  `alpha_i = (u - U_i) / (U_{i+p} - U_i)` in deterministic non-fused
  scalar `f64`. The insertion is shape-preserving and exact in exact
  arithmetic, leaves the first and last control points bitwise unchanged, and
  keeps the curve clamped. Two calls to `refine_patch_edges` from the same
  bitwise edge produce bit-identical results, so neighbors that begin with the
  same shared edge curve and run the same number of steps keep that shared edge
  bit-identical; refinement never refits boundary curves from grid samples.
- **Refinement loop and budget.** `fit_patch_refined` validates `FitOpts`,
  grid, edges, `spec.level` and the derived dense resolution up front, then
  requires `n_u <= opts.max_control_points` and `n_v <= opts.max_control_points`
  for the initial edge counts (`InitialControlPointsOverBudget { u, v, max }`).
  `opts.min_control_points` and `opts.parameterization` are validated by the
  D-021 option rules but do not change the supplied starting edges; the edge
  curves are authoritative. `opts.max_control_points` is a per-direction cap.
  Each candidate iteration performs one fixed-boundary fit with the current
  edges (through the same validation and separable solve as `fit_patch`), then
  runs the dense estimator at the derived resolution and forms
  `FitReport { max_error: estimate.max_error, mean_error: estimate.mean_error,
  control_points: n_u * n_v, iterations, worst_parameter:
  estimate.worst_parameter, worst_parameter_v: estimate.worst_parameter_v }`.
  The candidate is accepted only when `report.max_error <= opts.tolerance`; the
  surface and report are returned. Otherwise, if either direction would
  exceed the cap after adding two control points (`n_u + 2 > max` or
  `n_v + 2 > max`), the loop stops and returns
  `FitError::ToleranceNotMet { report }` with the achieved report of that last
  candidate; otherwise it refines the edges by one `refine_patch_edges` step,
  increments `iterations`, and refits. `iterations` counts candidate fits
  attempted (1 initially). A bad patch is never returned as `Ok`; the achieved
  maximum error, mean error, control-point count, iteration count and worst
  dense-grid `(u, v)` are always reported.
- **Typed errors.** New `FitError` variants: `InvalidLevel { level }`,
  `InvalidEstimateResolution { nu, nv }`, `FieldEvaluation { sample }`,
  `NonFiniteField { sample }`, `DegenerateGradient { sample, gradient_norm }`
  and `InitialControlPointsOverBudget { u, v, max }`. All existing P1-14
  variants and the A9/A10, spline and grid errors are reused. `Display` and
  `Error` cover every variant; `Spline` remains the only variant with a
  `source`. No new dependency is added: field evaluation uses
  `SurfaceSpec::field.eval`/`grad` without naming `tpms_field` types, and
  `tpms-fit` keeps only `tpms-trace`.
- **No unsafe or panics.** All indexing is checked or proven in range via
  checked arithmetic; arithmetic is deterministic non-fused scalar `f64` in
  fixed loop order; no randomness, threads or time-dependent behaviour.

## Consequences

- A caller can evaluate the N5 estimator independently (for a heatmap, tests
  or future P1-16 reference comparisons), refine edges by one uniform +2 step
  for shared-resolution cell orchestration, or run the full bounded refinement
  loop in one call. `fit_patch` callers see no change.
- Refinement is uniform in `u` and `v`: each step adds two control points in
  both directions and inserts knots by widest-span bisection, not by locating
  the worst error. This is deterministic and shared-edge symmetric, and it is
  what "same resolution `N` for every patch and every shared edge" requires;
  error-localized or adaptive per-patch insertion is deferred to a later
  decision.
- `FitReport` from `fit_patch_refined` measures the dense geometric level-set
  estimate (with the four-times-denser grid derived from the sample grid),
  whereas `FitReport` from `fit_patch` measures Euclidean sample-grid error.
  The two entry points and their docs state which measure they return.
- On budget exhaustion `ToleranceNotMet { report }` carries the final
  candidate's achieved dense error, control count and worst `(u, v)`, so UI and
  CI can display why the patch was rejected without a partial `Ok` result.
- P1-16 can reuse `estimate_patch_error` on a few patches and compare it with
  its brute-force nearest-point reference checker within a stated margin.
- Public refinement tests that construct a `SurfaceSpec`/`Field` live in
  `crates/tpms-engine/tests/` for the same architecture reason as P1-14;
  `tpms-fit` tests cover option/budget/edge errors that need no field and pure
  unit tests of knot insertion through the public `refine_patch_edges`.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Make `fit_patch` itself run the refinement loop and dense estimator | D-023 defines `fit_patch` as the single fixed-boundary solve with a Euclidean sample-grid report; changing it would break the P1-14 contract and hide which error measure a report carries. A separate `fit_patch_refined` keeps both measures explicit and testable. |
| Refit boundary curves from grid boundary samples at each candidate count | Moving shared boundary geometry can break watertightness or silently change corners; D-023 makes supplied edge curves authoritative. Boehm insertion preserves the supplied boundary shape exactly and refines a shared edge identically on both sides. |
| Insert knots at the last worst-error parameter | Neighboring patches and opposite edges can choose different knots, breaking shared-edge knot/control identity at the same resolution; widest-span midpoint bisection is symmetric, deterministic and simple to reproduce in tests. |
| Adaptive per-patch control counts or degree elevation | Guide §18.5 requires the same resolution `N` for every patch and shared edge in the spike; adaptive resolution needs a later decision and shared-edge reconciliation. |
| Accept the last candidate when the budget is exhausted | Contradicts the P1-15 acceptance ("never silently accepts a bad patch"); `ToleranceNotMet { report }` reports the achieved error explicitly. |
| Add `tpms-field` to `tpms-fit` to carry `EvalError` in `FitError` | The architecture permits `tpms-fit` to depend only on `tpms-trace`; field evaluation through `SurfaceSpec` is enough and the typed `FieldEvaluation { sample }` variant stays source-free. |
| Stop refining on the first candidate whose sample-grid Euclidean error meets tolerance | The acceptance measure for P1-15 is the geometric level-set estimate on the denser grid; sample-grid Euclidean error can miss level-set drift between samples. |
