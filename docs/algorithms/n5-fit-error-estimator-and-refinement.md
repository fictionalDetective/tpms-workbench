# Algorithm dossier: N5 - Fit-error estimator and bounded refinement loop

Status: `implemented` (2026-12-23, P1-15; approved 2026-12-23 before production code)
Used by: `tpms-fit::refine`; guide tasks P1-15 (reference checker in P1-16)
Decision: [D-024](../decisions/D-024-fit-error-estimator-and-refinement.md)

## Purpose

Estimate the geometric error of a fitted B-spline patch against the implicit
level set on a grid four times denser than the sample grid,
`abs(f(S) - c) / ||grad f(S)||`, and drive deterministic control-point
refinement (`+2` in `u` and `v` per step, using A12 knot insertion on the
boundary curves) until the estimate meets `FitOpts::tolerance` or the
per-direction `FitOpts::max_control_points` budget is exhausted. The estimator
and the loop are separate public entry points so the estimate can be tested
on its own and compared with a slow reference checker in P1-16.

## Source

Guide §18.5 "Error estimate and refinement loop" and "Surface fitting with
fixed boundaries"; guide §20 `tpms-fit` API; pipeline §20 N5 ("Fit-error
estimator, `abs(f(S))` divided by the gradient norm") and A12; D-003 (denser
grid/refit policy); D-023 (fixed-boundary solve, `PatchEdges` validation,
`FitReport`); D-024.

## Interface

- `estimate_patch_error(surface: &BSplineSurface, spec: &SurfaceSpec<'_>,
  resolution: (usize, usize)) -> Result<PatchErrorEstimate, FitError>`.
  - `resolution = (dense_u, dense_v)` with both sides at least 2 and checked
    product `<= MAX_ERROR_ESTIMATE_SAMPLES` (`4_000_000`); otherwise
    `InvalidEstimateResolution { nu, nv }`.
  - `spec.level` must be finite (`InvalidLevel { level }`); `spec.tol` is not
    used by the estimator.
  - Returns `PatchErrorEstimate { max_error, mean_error, samples,
    worst_parameter, worst_parameter_v }` where `samples = dense_u *
    dense_v`, `max_error` and `mean_error` are the maximum and arithmetic mean
    of the per-node estimates, and `worst_parameter`/`worst_parameter_v` are
    the `(u, v)` of the first strict maximum in row-major `(i, j)` order.
  - Failures: `Spline` for surface evaluation, `FieldEvaluation { sample }`
    when `spec.field.eval`/`grad` fails, `NonFiniteField { sample }` for a
    non-finite level/field value/gradient component/norm, `DegenerateGradient
    { sample, gradient_norm }` when the gradient norm is finite and either not
    positive or strictly below `tpms_trace::DEFAULT_MIN_GRADIENT` (`1e-6`),
    and `NonFiniteError { sample }` for a non-finite residual, error, sum or
    mean.
- `fit_patch_refined(g: &SampleGrid, edges: &PatchEdges, spec:
  &SurfaceSpec<'_>, opts: &FitOpts) -> Result<(BSplineSurface, FitReport),
  FitError>`.
  - Dense resolution is derived as `(4*(g.nu - 1) + 1, 4*(g.nv - 1) + 1)`
    with checked arithmetic.
  - Validates `FitOpts` (D-021 rules), grid, edges, `spec.level`, resolution and
    the initial edge counts per direction against `opts.max_control_points`
    (`InitialControlPointsOverBudget { u, v, max }`).
  - Returns the accepted surface and a `FitReport` whose `max_error`,
    `mean_error`, `worst_parameter` and `worst_parameter_v` are the dense
    geometric estimate fields, `control_points = n_u * n_v` of the accepted
    candidate, and `iterations` = number of candidate fits attempted.
  - If the final candidate still has `max_error > opts.tolerance` when no
    further `+2` step fits inside the per-direction budget, returns
    `Err(FitError::ToleranceNotMet { report })` with that final report; it never
    returns `Ok` for a patch missing tolerance.
- `refine_patch_edges(edges: &PatchEdges) -> Result<PatchEdges, FitError>`
  (A12) inserts two knots per direction per call and is the only way the loop
  changes boundary controls. Preconditions and errors are listed in the A12
  dossier; clamped corners stay bitwise fixed.

## Pseudocode

Estimator (`estimate_patch_error`):

1. Reject non-finite `spec.level` (`InvalidLevel`); validate `resolution`
   (`dense_u >= 2`, `dense_v >= 2`, checked product `<=
   MAX_ERROR_ESTIMATE_SAMPLES`); set `last_u = dense_u - 1`, `last_v =
   dense_v - 1`, `count = dense_u * dense_v`.
2. Initialize `sum = 0.0`, `max_error = 0.0`, `worst_u = 0.0`, `worst_v = 0.0`.
3. For `i = 0..dense_u` and then `j = 0..dense_v` (row-major, fixed):
   - `u = i / last_u`, `v = j / last_v` as `f64`;
   - `sample = i * dense_v + j` (checked);
   - `S = eval_surface(surface, u, v)?` (A4; `Spline` on failure);
   - `value = spec.field.eval(S)` and `gradient = spec.field.grad(S)`;
     any field error is `FieldEvaluation { sample }`;
   - if `level`, `value`, or any gradient component is non-finite:
     `NonFiniteField { sample }`;
   - `gradient_norm = gx.hypot(gy).hypot(gz)`; if the norm is non-finite:
     `NonFiniteField { sample }`; if it is non-positive or strictly below
     `1e-6`: `DegenerateGradient { sample, gradient_norm }`;
   - `residual = abs(value - level)`, `error = residual / gradient_norm`; a
     non-finite residual/error is `NonFiniteError { sample }`;
   - if `error > max_error` (strict `>`), set `max_error = error`,
     `worst_u = u`, `worst_v = v`;
   - `sum += error`; non-finite sum is `NonFiniteError { sample }`.
4. `mean_error = sum / count as f64`; non-finite mean is `NonFiniteError`.
5. Return `PatchErrorEstimate { max_error, mean_error, samples: count,
   worst_parameter: worst_u, worst_parameter_v: worst_v }`.

Refinement loop (`fit_patch_refined`):

1. `validate_options(opts)?`; `validate_grid(g)?`; validate edges with the
   D-023 rules (`validate_edges(g, edges, opts.degree)?`); require
   `edges.c0.ctrl().len() <= opts.max_control_points` and
   `edges.d0.ctrl().len() <= opts.max_control_points`
   (`InitialControlPointsOverBudget`); reject non-finite `spec.level`;
   derive `resolution = (4*(g.nu - 1) + 1, 4*(g.nv - 1) + 1)` checked.
2. `current = edges.clone()`, `iterations = 1`.
3. Loop (bounded by the per-direction budget; each non-terminal iteration
   increases `n_u` or `n_v` by 2):
   - `n_u = current.c0.ctrl().len()`, `n_v = current.d0.ctrl().len()`;
   - fit the candidate surface with the same validation and separable solve as
     `fit_patch`, without the sample Euclidean tolerance gate;
   - `estimate = estimate_patch_error(&surface, spec, resolution)?`;
   - `report = FitReport { max_error: estimate.max_error, mean_error:
     estimate.mean_error, control_points: n_u.checked_mul(n_v)?, iterations,
     worst_parameter: estimate.worst_parameter, worst_parameter_v:
     estimate.worst_parameter_v }`;
   - if `report.max_error <= opts.tolerance`: return `Ok((surface, report))`;
   - if `n_u.checked_add(2)` or `n_v.checked_add(2)` is missing or exceeds
     `opts.max_control_points`: return
     `Err(FitError::ToleranceNotMet { report })`;
   - `current = refine_patch_edges(&current)?`; `iterations += 1`.
4. The loop terminates because each continuation raises `n_u` and `n_v` by 2
   with both bounded above by `opts.max_control_points`.

No recursion. Every index is checked or bounded by validated dimensions.

## Complexity

- Estimator: `O(dense_u * dense_v)` surface evaluations and field value/grad
  evaluations, `O(1)` extra memory besides the field evaluator's own buffers;
  `dense_u * dense_v` is about `16 * nu * nv` for the default four-times-denser
  grid. Worst-case loop workload is `O(iterations * (surface solve +
  estimator))`, with candidate counts increasing by 2 in both directions.
- Boundary refinement per step: `O(n_u + n_v)` (A12), negligible beside the
  solve and estimator.
- No dense basis matrices or stored dense grids; row-major streaming only.

## Numerical notes

- Deterministic non-fused scalar `f64`, fixed row-major loop order; no
  reordering, threads, time or randomness.
- The gradient norm uses the overflow-safe `hypot` chain (`gx.hypot(gy)
  .hypot(gz)`), matching P1-06.
- The estimate is a first-order distance estimate, not an exact nearest-point
  distance: it can over- or under-estimate where the surface is strongly
  curved or `||grad f||` varies. P1-16 owns the slow brute-force reference
  checker and the stated agreement margin; P1-15 tests the estimator against
  an independent oracle on analytic/sampled cases and documents the residual
  gap as a known limit.
- The mean is accumulated in row-major order and divided once by the sample
  count, so results are reproducible bit-for-bit for identical inputs.
- Both paired and opposite edge curves refine from their own supplied bits;
  deterministic span selection means shared edges remain bit-identical when
  neighbors refine identical starting curves for the same number of steps.
- `opts.min_control_points` and `opts.parameterization` are validated by the
  D-021 option rules but not used to start or parameterize the supplied-edge
  fit; `FitOpts::tolerance` is `eps`.

## Rejected alternatives

| Alternative | Why it lost |
| --- | --- |
| Reuse `fit_patch` directly inside the loop | `fit_patch` returns `ToleranceNotMet` without the surface when the sample-grid Euclidean error exceeds tolerance, but the loop must evaluate the dense geometric estimator on that surface. An internal candidate solver keeps one implementation and separates the two acceptance measures. |
| Estimate error only at the sample grid nodes | Guide §18.5 requires a four-times-denser grid so level-set drift between samples is visible; accepting on sample nodes alone would be the P1-14 Euclidean measure, not N5. |
| Use a signed volume or midpoint quadrature instead of `abs(f(S)-c)/||grad f(S)||` | Guide §17.3/§18.5 and pipeline N5 fix the first-order residual/gradient estimate; quadrature does not explain how far the fitted point is from the level set. |
| Store a dense `SampleGrid` for the estimator | Unneeded memory and it would need `min_quality`, orientation and area fields that the estimator does not compute; streaming row-major avoids a second public grid type. |
| Adaptive per-patch knot insertion at worst-error locations | Shared edges and same-resolution `N` across the cell forbid per-patch knots in the spike (D-024); deferred to a later decision. |
| Accept the best candidate seen so far when the budget expires | The guide requires reporting the achieved error and never silently accepting; `ToleranceNotMet` carries the last candidate's report, and the loop's deterministic increasing counts mean the last candidate is the achieved one. |

## Reference oracles and tests

- **Independent estimator oracle** (test-only, no production fast path):
  sample the fitted surface on a much finer barycentric/parametric grid,
  project/measure nearest-point distance to the level set by dense brute force
  (or for an analytic sphere/plane field use the exact distance formula), and
  compare with `estimate_patch_error` on a few patches. P1-16 extends this to
  the slow reference checker and property tests; P1-15 checks the estimator
  against exact analytic distances and a brute-force dense-point reference
  within a stated margin and records the margin in the task record.
- **Known-answer cases:** a field whose zero set is a plane and a fitted
  surface displaced by a known constant yield exact `abs(f)/|grad f|`
  estimates and known mean/worst `(u, v)`; a fitted surface that reproduces
  the level set gets `max_error` near round-off; the worst node tie-breaking is
  first row-major.
- **Refinement acceptance and budget:** a patch initially above tolerance but
  reachable within the budget returns `Ok` with increased `control_points` and
  `iterations > 1`; a budget too small for the requested tolerance returns
  `Err(ToleranceNotMet { report })` with the final achieved error and does not
  return `Ok`; a patch already within tolerance returns after one iteration
  with the original edge counts (no knots inserted); initial edges over budget
  return `InitialControlPointsOverBudget`.
- **Shared-edge invariants:** two adjacent patches built from identical shared
  edge curves and refined for the same number of steps have bit-identical
  shared edge controls and knots; corners remain the exact grid corners; the
  fitted surface boundary controls are bitwise the refined edge controls
  (A12 + A11).
- **Typed errors:** field evaluation failure, non-finite field/gradient,
  degenerate/zero gradient, non-finite residual/mean, invalid level,
  invalid estimate resolution/cap, `Display`/`source`, and determinism under
  repeated calls. Public `fit_patch_refined`/`estimate_patch_error` tests live
  in `crates/tpms-engine/tests/refine_patch.rs` (needs `Field`); pure edge
  refinement tests live in `crates/tpms-fit/tests/edge_refine.rs`.

## Results

P1-15 implemented in `crates/tpms-fit/src/refine.rs`
(`MAX_ERROR_ESTIMATE_SAMPLES`, `PatchErrorEstimate`, `estimate_patch_error`,
`fit_patch_refined`, re-exported from `crates/tpms-fit/src/lib.rs`) with the
shared candidate solver `fit_patch_candidate` and validators in
`crates/tpms-fit/src/surface.rs`, the six new typed `FitError` variants and
`Display` arms in `crates/tpms-fit/src/fit.rs`, and the example error sanity
list updated in `crates/tpms-fit/examples/fit_bench.rs`. `fit_patch` keeps its
P1-14 behavior. No new dependency (`tpms-fit` keeps only `tpms-trace`), no
`unsafe`, no `unwrap`/`expect`/panicking data-dependent indexing and no lint
silencing.

- **Implementation** - `estimate_patch_error` validates `spec.level` then the
  resolution (`>= 2` each, checked product `<= 4_000_000`), streams dense nodes
  row-major with `(u, v) = (i / (dense_u - 1), j / (dense_v - 1))`, evaluates
  the surface with A4, evaluates field value and gradient through
  `SurfaceSpec`, checks all components finite, computes the norm with the
  overflow-safe `gx.hypot(gy).hypot(gz)`, rejects norms below
  `tpms_trace::DEFAULT_MIN_GRADIENT` (`1e-6`) as
  `DegenerateGradient { sample, gradient_norm }`, computes
  `abs(value - level) / norm`, records the first strict maximum and a
  fixed-order sum/mean. `fit_patch_refined` validates options -> grid -> edges
  -> level -> derived dense resolution `(4*(nu-1)+1, 4*(nv-1)+1)` -> initial
  counts against `max_control_points`, then loops: candidate fit through the
  shared A11 solve without the sample Euclidean tolerance gate, dense
  estimate, report (`control_points = n_u * n_v`, `iterations` = candidate
  fits attempted starting at 1), accept iff `max_error <= opts.tolerance`,
  return `ToleranceNotMet { report }` when `n_u + 2` or `n_v + 2` exceeds the
  per-direction cap, else `refine_patch_edges` and retry.
- **Tests** - `crates/tpms-engine/tests/refine_patch.rs` (9 tests, all pass):
  - analytic plane oracle: tilted bilinear patch gives max `0.1`, mean `0.05`,
    20 samples and first row-major worst `(u, v) = (1.0, 0.0)`; a flat patch
    displaced by `0.02` gives `abs(0.02)` within `1e-15` with worst `(0.0,
    0.0)`;
  - sphere oracle: the independent formula `abs(r^2 - 1) / (2 r)` matches max,
    mean, worst `(u, v)` and sample count over 35 nodes within `1e-12`;
  - **dense brute-force reference margin**: 161x161 nearest-point cloud over
    the unit sphere patch `[-0.12, 0.12]^2` (25,921 points) compared at those
    35 nodes gives estimator max `0.0787968178`, mean `0.0495049095` versus
    brute-force max `0.0818988668`, mean `0.0509147144`; recorded gaps **max
    `0.0031020490`**, **mean `0.0014098048`** against the test bound `5e-3`
    (first-order estimate versus nearest-point cloud; residual gap is the
    documented N5 limit, P1-16 extends the checker);
  - refinement acceptance: product bump `z = 0.5 + 0.05 sin(pi u) sin(pi v)`
    on a 21x21 sample grid (dense 81x81 = 6,561 samples), planar `z = 0.5`
    cubic edges, tolerance `3e-3`, budget 12: `iterations = 2`,
    `control_points = 36` (6x6), max error `2.996578e-4`, mean `7.512797e-5`,
    worst `(0.4875, 0.4875)`; report bit-matches a fresh dense estimate,
    boundary controls bit-match two `refine_patch_edges` steps, and a repeated
    call is bit-identical;
  - budget exhaustion: same fixture, tolerance `1e-9`, budget 8: returns
    `ToleranceNotMet { report }` with `iterations = 3`, `control_points = 64`
    (8x8), achieved max `6.302959e-5`, mean `9.964743e-6`, and bit-identical
    error/worst location from a recomputed third-candidate `fit_patch` plus
    estimator; budget 4 returns the initial 16-control report at iteration 1;
    never `Ok`;
  - already-good patch: fitted plane accepts at iteration 1 with 16 control
    points, max/mean `<= 1e-12` and surface controls bit-equal to `fit_patch`;
  - adjacent patches on a 1-periodic-in-`y` bump (21x21 each, tolerance `3e-3`,
    budget 12) refine in equal iteration counts and keep their shared column
    controls and `u` knots bit-identical;
  - validation order (options -> grid -> edges -> level -> over-budget initial
    edges), typed candidate/estimator failures (`CornerMismatch`,
    `DegenerateGradient`, `FieldEvaluation`, `NonFiniteField`, `NonFiniteError`,
    `InvalidLevel`, `InvalidEstimateResolution`) and `Display`/`source` for the
    six new variants (`Spline` remains the only source).
- **Timing** - `cargo test -p tpms-engine --test refine_patch`: 9 passed, 0
  failed, 0.52 s (debug, dominated by the 161x161 brute-force reference); no
  release benchmark required for P1-15.
- **P1-16 reference checker and property tests** - test-only
  `crates/tpms-engine/tests/reference_error.rs` (4 tests, all pass) implements
  the D-025 slow checker and seeded property harness; no production code or
  public API changes. `ReferenceLevelSet` parametrizes the exact scale-1 level
  sets (plane `z = level`, unit sphere near `+X` and product bump
  `z = 0.5 + A sin(pi x) sin(w y)`) and finds nearest distances by brute force:
  a 33x33 coarse grid scan followed by seven 11x11 zoom scans around the best
  point, using only point positions and squared distances (never field
  gradients or the estimator). Sweep parameters: plane cases 9x9 nodes, sphere
  cases 7x5, bump fits 5x5 samples -> 17x17 dense nodes. `SplitMix64` seeds are
  `0x5eed1601` (estimator), `0x5eed1602` (adjacent refined patches) and
  `0x5eed1603` (single fits); `AGREEMENT_MARGIN = 5e-3`.
  - **Checker sanity (1 test):** plane distances at `0.3`/`0.4` within `1e-5`,
    sphere inner/outer distances within `1e-6`, bump on-surface distance
    `<= 1e-5`.
  - **Seeded estimator agreement (2 planes, 2 spheres, 2 bumps):** plane max
    gaps `1.295e-12`/`6.007e-13` (mean gaps `5.088e-12`/`3.604e-12`); sphere
    case 0 estimator `3.496564315e-2` vs brute `3.557675452e-2` (max gap
    `6.111114e-4`, mean gap `5.571940e-4`), case 1 `5.193497571e-2` vs
    `5.328268839e-2` (max gap `1.347713e-3`, mean gap `1.249505e-3`); bump
    case 0 max `2.891483070e-3` (max gap `0`, mean gap `5.706081e-8`), case 1
    max `2.197499875e-3` (max gap `0`, mean gap `5.701634e-8`). The largest
    observed max gap is `1.347713e-3`; all max/mean gaps and the one-sided
    underestimate bound are `<= 5e-3`; repeated plane estimates are bitwise
    identical.
  - **Seeded shared-boundary/corner invariants (3 adjacent cases):** amplitudes
    in `[0.03, 0.08]` on 13x13 sample grids of the 1-periodic product bump,
    cubic `z = 0.5` edges, tolerance `3e-3`, budget 12; both translated
    patches report equal iterations, keep shared column controls and `u` knots
    bit-identical, copy expected refined edge controls/knots bitwise, and
    evaluate all four corners bitwise equal to grid corners.
  - **Seeded single-fit invariants (12 cases):** planar fits with seeded
    degrees 1..=5 and control counts; boundaries and knots copied bitwise,
    corners bitwise exact, and planar fit report `max_error <= 1e-10`.
  - **Timing** - `cargo test -p tpms-engine --test reference_error`: 4 passed,
    0 failed, 0.71 s (debug). No release benchmark required for P1-16.
