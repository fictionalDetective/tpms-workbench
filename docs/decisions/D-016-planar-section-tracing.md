# D-016: Planar section tracing uses phase coordinates, adaptive predictor-corrector steps and typed failures

- **Status:** accepted
- **Date:** 2026-12-21
- **Deciders:** project maintainer (delegated to the agent for P1-07)
- **Guide:** §18.2 units and tolerances; §18.4 Primitive 2 (section curve tracing);
  §18.8 P1-07; §20 `tpms-trace` API sketch; §10 dependency direction;
  D-012 presets stay in phase coordinates; D-015 Newton projection

## Context

Guide §18.4 Primitive 2 defines the section scalar `g(y, z) = f(x0, y, z) - c`
on a cut plane, predictor tangent `t = (-g_z, g_y)` normalised, prediction
`q = p + h*t`, a two-dimensional Newton corrector back onto `g = 0`, a step `h`
chosen from local curvature, stopping at self-closure or face-rectangle exit,
and seeds found by a coarse grid sign scan plus bisection along cell edges. The
output is an ordered `f64` polyline with per-point arc length, and the fixed
plane coordinate must stay exact so later B-spline fitting preserves planarity.
Guide §18.8 requires traced curves to satisfy the tolerance and closed loops to
close within `eps = 1e-3 * L` (guide §18.2).

Guide §20 sketches
`trace_section(&SurfaceSpec, Plane, Rect2, &TraceOpts) -> Result<Vec<Polyline>, TraceError>`
but leaves the plane/rectangle representation, tolerances, stepping policy,
seed deduplication, closure snapping and failure variants open. D-012 keeps
preset builders in phase coordinates with cell size `L` and level `c` outside
the AST, and D-015 establishes `SurfaceSpec`, `Field` evaluation in field
coordinates, the phase-unit minimum gradient `1e-6` and the typed-error style.
P1-07 must keep those conventions and add no dependency.

## Decision

**Implement `tpms-trace::trace_section` for axis-aligned planes in field
coordinates, with a curvature-adaptive predictor-corrector, deterministic seed
scan and typed errors for every failure mode.**

- **Coordinates and geometry.** `Plane { axis: Axis, offset: f64 }` maps plane
  coordinates `(u, v)` to 3D as `(offset, u, v)` for `Axis::X`, `(u, offset, v)`
  for `Axis::Y` and `(u, v, offset)` for `Axis::Z`; every traced point keeps the
  normal coordinate exactly `offset`. `Rect2 { min: [f64; 2], max: [f64; 2] }`
  is a finite, strictly increasing closed rectangle. Preset fields stay in phase
  coordinates (D-012); callers map world sections with `X = 2*pi*x/L` and scale
  tolerances. Oblique planes, torus wrapping and periodic edge matching are
  outside P1-07.
- **Tolerance is the in-plane estimated distance.** For each output point,
  `|f(point) - level| / ||grad_plane f(point)|| < spec.tol` strictly, using the
  two gradient components in the plane and an overflow-safe `hypot` norm. This
  is the planar analogue of the §18.2 Newton convergence criterion and does not
  include the out-of-plane gradient component. The default closure radius
  `1e-3` field units is tighter than the phase-equivalent geometric tolerance
  `2*pi*1e-3` for a unit cell, so snapping to the seed satisfies `eps`; callers
  can set `TraceOpts::close_tolerance` to their chosen `eps`.
- **Seed scan and deduplication.** `TraceOpts::seed_grid` is `[24, 24]` by
  default and each dimension is bounded to `1..=1024`. Grid vertices with exact
  `g = 0` and edges whose endpoints strictly straddle zero produce raw seeds;
  sign-changing edges are bisected up to 80 times until their width is at most
  `spec.tol`, then every raw seed is corrected by 2D Newton and drops if it
  leaves the rectangle. Seeds within `max(4*spec.tol, 1e-12)` of an earlier seed
  are duplicates. A seed already within the cover tolerance
  `max(max_step*max_turn/4, close_tolerance, spec.tol)` of a traced segment is
  skipped, so one component is traced once. Output order follows the scan order
  of each curve's first seed.
- **Predictor-corrector and step adaptation.** At a sample, the unit tangent is
  `(-g_v, g_u) / ||grad_plane g||`. A predictor `q = p + h*t` is corrected with
  the 2D Newton update `q <- q - (g/||G||) * (G/||G||)`, accepting only strict
  `|g|/||G|| < spec.tol` within `max_corrections` (default 30) updates and
  requiring an in-plane gradient norm at least `min_gradient` (default `1e-6`).
  The corrected tangent is oriented along travel; if the turn from the previous
  direction exceeds `4 * max_turn`, the step is halved down to `min_step`
  (bounded at 32 retries). The next step is
  `0.7*used_step + 0.3*target`, where `target` is
  `clamp(max_turn / (turn/chord), min_step, max_step)` (or `max_step` when
  curvature is negligible). Defaults are `initial_step = 0.05`,
  `min_step = 1e-5`, `max_step = 0.1`, `max_steps = 100_000` and
  `max_turn = 0.05` radians in phase-coordinate units.
- **Closure and exit.** Each uncovered seed is traced forward and backward.
  A direction closes when, after at least one step, the segment from the
  current point to the next corrected point passes within `close_tolerance` of
  the seed and the corrected tangent keeps positive alignment (`dot > 0.5`)
  with the seed tangent. The polyline ends by snapping its final point exactly
  to the seed, so `closed = true`, first and last points are bit-identical and
  the closure distance is zero. Otherwise a corrected point leaving `Rect2`
  clips the chord to the first rectangle side and solves `g = 0` on that side
  with 1D Newton; the open polyline joins the backward and forward halves and
  ends on the boundary. Cumulative Euclidean chord lengths give `arc_lengths`.
- **Typed failure values.** `TraceError` has `Eval(EvalError)`, configuration
  variants (`InvalidLevel`, `InvalidTolerance`, `InvalidPlaneOffset`,
  `InvalidRect`, `InvalidOptions`), non-finite value/point variants
  (`NonFiniteField`, `NonFiniteResidual`, `NonFiniteGradient`,
  `NonFinitePoint`), and runtime failures (`GradientTooSmall`,
  `CorrectionFailed`, `StepFailed`, `MaxStepsExceeded`). Configuration is
  validated before field evaluation. No data-dependent indexing, `unwrap`,
  `expect`, `unsafe` or unbounded loop is used; only `Eval` exposes a source.

## Consequences

- P1-08, P1-12 and P1-18 receive deterministic planar polylines with exact plane
  coordinates, cumulative arc length and exact closed loops, without duplicating
  Newton mechanics or arena access. The single new module stays inside
  `tpms-trace`; no crate dependency was added.
- Ordinary closed loops satisfy the tolerance at every point and close exactly
  on their seed; open curves exit with an endpoint solved on the rectangle
  boundary. The seeded analytic circles test all three plane axes and the
  preset tests exercise the four built-in fields.
- The coarse seed grid can miss a component smaller than a grid cell that
  contains no grid vertex of the opposite sign, or a component touching the
  grid only at a non-sign-changing tangency. Near-tangent boundary exits can
  report `CorrectionFailed` or `StepFailed` rather than guess a point. These are
  explicit typed outcomes, not silent corrupt curves; callers can refine
  `seed_grid` or `min_step` for difficult sections.
- All tolerances and step defaults are in field coordinates; callers using a
  physical cell scale must scale them with the D-012 mapping. The closure snap
  guarantees `first == last` but does not alter the arc-length definition: the
  last chord is included in the cumulative length as traced.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Trace in world coordinates with cell size inside `tpms-trace` | Duplicates the `X = 2*pi*x/L` mapping owned by D-012 and conflicts with `SurfaceSpec`/`Field` phase coordinates (D-015) |
| Use the full 3D gradient for the 2D corrector | Moves points off the cut plane and uses a normal component that `g(u, v)` does not contain; the guide specifies the 2D gradient and exact fixed coordinate |
| Project each predicted point back to the plane with `project` | Adds out-of-plane drift and needs extra plane-snap logic; 2D Newton keeps the plane fixed by construction |
| Fixed predictor step | Cannot satisfy the guide's local-curvature step choice; large steps miss closure or cross folds, small steps waste steps on straight arcs |
| Return `Option`/panic on singular gradients or step exhaustion | Layout code needs recovery and the guide requires `Result` failures, never panics |
| Leave closed curves open near the seed or snap without an alignment check | Leaves a closure error above `eps` or can close prematurely on a near self-approach with reversed tangent |
| Support oblique planes and periodic wrapping now | Not required by P1-07/P1-08 section layout and would add frame state and torus handling before the layout builder needs it |
