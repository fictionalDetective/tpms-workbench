# D-015: Newton projection uses a minimal `Field` view and typed failure modes

- **Status:** accepted
- **Date:** 2026-12-21
- **Deciders:** project maintainer (delegated to the agent for P1-06)
- **Guide:** §18.2 units and tolerances; §18.4 Primitive 1 (point projection);
  §18.8 P1-06; §20 `tpms-field` / `tpms-trace` API sketch; §10 dependency direction;
  D-012 presets stay in phase coordinates

## Context

Guide §18.4 Primitive 1 defines Newton point projection with an explicit list of
failure modes: gradient below the minimum, a runaway step, or more than 30
iterations, returned as `Result` values rather than panics. Guide §20 sketches
`SurfaceSpec<'a> { field: &'a Field, level: f64, tol: f64 }` and
`project(&SurfaceSpec, [f64; 3], &ProjectOpts) -> Result<Projected, ProjectError>`,
and §10 / the P0-10 architecture test allow `tpms-trace` to depend on `tpms-field`
and nothing else locally.

`tpms-field` has an `Arena`, parser, presets, evaluators and symbolic gradients,
but no `Field` aggregate yet. P1-04 deliberately deferred the full §20 `Field`
wrapper because it mentions `parse`, `preset`, `content_hash` (blake3) and
`to_wgsl`, which need dependencies and contracts outside the current spike
(D-012). `tpms-trace` still needs one owned value that carries an expression root,
its three gradient roots and parameter values so projection does not take raw
arena details in its public signature.

## Decision

**Add a minimal owned `Field` view to `tpms-field`, and implement
`tpms-trace::project` in field coordinates with typed configuration, evaluation
and convergence errors.**

- **`tpms-field::Field` owns what projection needs.** `Field::new(arena, root,
  params) -> Result<Field, ExprError>` computes and stores the three symbolic
  gradient roots (so `i32::MIN` exponents and unknown roots fail at construction),
  and stores parameter values for evaluator calls. It exposes `arena`, `root`,
  `gradient_roots`, `params`, `eval`, `grad`, `eval_with` and `grad_with`; the
  `_with` methods reuse a caller's `ScalarEvaluator` so Newton iterations do not
  allocate a value buffer per evaluation. The §20 `parse`, `preset`, `content_hash`
  and `to_wgsl` members remain deferred to a later wrapper task (D-012).
- **Projection operates in the field's coordinate system.** For preset fields that
  is phase coordinates per D-012; the caller maps world points with
  `X = 2*pi*x/L` and scales physical tolerances. `SurfaceSpec.tol` is the strict
  upper bound on the estimated distance `|f - c| / ||grad f||` in those
  coordinates. `ProjectOpts` carries `max_iterations` (default 30),
  `min_gradient` (default `1e-6`, the §18.2 phase-unit minimum) and `max_step`
  (default a quarter of the phase cell, `0.25 * 2*pi`); `max_step` is the runaway
  threshold because the §18.4 requirement says "a fraction of the cell size"
  without fixing the fraction.
- **Newton update and checks are ordered and panic-free.** Each iteration
  evaluates `f` and `grad f`, rejects non-finite values, checks the gradient norm
  with an overflow-safe `hypot` norm and the strict `norm < min_gradient` rule,
  computes the signed distance estimate `(f(p) - c) / ||grad f(p)||`, returns
  success when its absolute value is strictly below `tol`, rejects its magnitude
  strictly above `max_step` as `Runaway`, and rejects exhaustion as
  `MaxIterations`. The update is
  `p - ((f(p) - c) / ||grad f(p)||) * (grad / ||grad f(p)||)`, which is
  algebraically the §18.4 formula but avoids squaring a small or huge gradient.
  Configuration errors
  (`InvalidLevel`, `InvalidTolerance`, `InvalidMaxIterations`, `InvalidMinGradient`,
  `InvalidMaxStep`, `InvalidStart`) and evaluation errors are typed values.
- **`tpms-trace` takes only an internal path dependency on `tpms-field`.**
  The dependency carries the workspace version `0.0.0` so the wildcard ban in
  `deny.toml` passes. No external dependency, no manifest-wide dependency policy
  change, and no new `unsafe`.

## Consequences

- P1-06 has a stable public projection API matching §20's naming (`SurfaceSpec`,
  `ProjectOpts`, `Projected`, `ProjectError`, `project`) that P1-07, P1-08 and
  P1-13 can call without duplicating Newton mechanics or touching arena internals.
- `Field::new` performs the symbolic differentiation once; repeated projections
  reuse the gradient roots, and `eval_with` / `grad_with` reuse one evaluator
  buffer per `project` call.
- Projection reports exactly why it failed: typed configuration/evaluation errors,
  non-finite field/residual/gradient/iterate, `GradientTooSmall`, `Runaway` and
  `MaxIterations`, with the iteration index and relevant point/value. No failure
  path uses `unwrap`, `expect`, indexing that can panic or floating-point
  assertions.
- `Field` is intentionally incomplete relative to the full §20 sketch;
  `Field::parse`, `Field::preset`, `content_hash` and `to_wgsl` still need their
  own decision when their dependencies and consumers exist.
- The default runaway threshold is tied to phase-cell width `2*pi`; callers
  working in other coordinate scales must set `ProjectOpts::max_step` explicitly
  rather than assuming a physical cell size.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Implement the full §20 `Field` now (`parse`, `preset`, blake3 `content_hash`, `to_wgsl`) | Pulls new hash/WGSL dependencies and Phase 2 contracts into a 1.5-day projection task; P1-04 already recorded the deferral in D-012 |
| Pass `&Arena`, root ids and parameter slices directly through `SurfaceSpec` | Leaks arena layout into `tpms-trace` and every later task, and diverges from §20's `field: &'a Field` contract once `Field` exists |
| Project in world/cell coordinates inside `tpms-trace` | Duplicates the `2*pi/L` scaling that D-012 assigns to the caller and requires cell-size state in a task the guide scopes to Newton projection |
| Return `Option` or string errors for failure | Loses the explicit failure modes (gradient too small, runaway, iteration limit, non-finite values, bad configuration) and makes recovery in layout/tracing guesswork |
| Use `dot(grad, grad)` directly for the denominator | Overflows or underflows at extreme finite gradients; the hypot norm plus normalised direction keeps the same Newton formula stable |
