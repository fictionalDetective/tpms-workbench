# D-023: Fixed-boundary surface fit contract and separable solve

- **Status:** accepted (maintainer approval delegated for P1-14)
- **Date:** 2026-12-23
- **Deciders:** project maintainer (delegated to the agent for P1-14)
- **Guide:** §17.3 fitting design; §18.5 surface fitting with fixed boundaries and
  `FitReport` invariants; §18.8 P1-14; §20 `tpms-fit` API (`fit_patch`,
  `PatchEdges`, `FitReport`); pipeline §20 A11 and §21 A11; D-018/D-022
  boundary naming and `SampleGrid` layout; D-020/D-021 B-spline and curve-fit
  contracts

## Context

P1-13 (`sample_patch`, D-022) produces a flat, row-major `SampleGrid` for each
`QuadFace`; its grid parameters are `u = i/(nu-1)` and `v = j/(nv-1)`, its
corners are copied from the quad, and its boundary rows/columns are exact
samples of the four boundary curves. P1-12 (`fit_curve`, D-021) produces
clamped unit-domain `BSplineCurve`s whose endpoints are copied bitwise from the
input polyline. Guide §20 names
`fit_patch(g: &SampleGrid, edges: &PatchEdges, s: &SurfaceSpec, o: &FitOpts) ->
Result<(BSplineSurface, FitReport), FitError>` and requires `FitReport` to
always carry the achieved maximum error, mean error, control-point count,
iterations used and the parameter location of the worst error. Guide §18.5
fixes the model: the full tensor-product surface is `S = Bu * P * Bv^T`, the
boundary rows and columns of `P` are fixed from the fitted boundary curves,
and only interior control points are solved, separably in `u` and `v`.
Pipeline §20 A11 requires factoring each of the two small banded systems once
and reusing that factorisation for every column/row and every coordinate, with
complexity `O(nu p^2 + nv q^2)` for factors and `O(n p)` per right-hand side.
Pipeline §21 A11 requires boundary control points bit-identical to the supplied
curves, exact corner interpolation and recovery of a known surface to `1e-10`
for interior control points.

The guide signature still leaves several contracts open: the shape and order
of `PatchEdges`, how edge curves are validated and mapped to fixed surface
controls, how the three `FitOpts` fields that only drive curve refinement apply
to a single edge-driven surface fit, how a two-dimensional worst-error
location is carried by the existing one-dimensional `FitReport`, and what
`SurfaceSpec` means in P1-14 before the P1-15/N5 level-set error estimator
exists. `tpms-fit` depends only on `tpms-trace`, so P1-14 cannot directly
evaluate the field for a geometric estimate.

## Decision

**Implement `tpms-fit::surface::fit_patch` with the guide §20 signature as one
deterministic fixed-boundary separable least-squares solve over the interior
control points, with boundary controls copied bitwise from `PatchEdges`,
clamped unit-domain edge validation, a one-fit `FitReport` extended with a
second worst-parameter coordinate, and typed `FitError` failures.**

- **Public API and `PatchEdges`.** Re-export `fit_patch` and `PatchEdges` from
  `tpms-fit` (with the `surface` module public like `bspline` and `fit`).
  `PatchEdges` is a public-field struct with `c0`, `c1`, `d0`, `d1:
  BSplineCurve` in the D-018/D-022 order and direction: `c0` is the
  `u`-direction boundary at `v = 0` from corner 0 to corner 1, `c1` is the
  `u`-direction boundary at `v = 1` from corner 2 to corner 3, `d0` is the
  `v`-direction boundary at `u = 0` from corner 0 to corner 2, and `d1` is the
  `v`-direction boundary at `u = 1` from corner 1 to corner 3. `fit_patch`
  keeps the exact guide parameter order `(g, edges, s, o)` and returns
  `Result<(BSplineSurface, FitReport), FitError>`.
- **Surface spec scope.** P1-14 fits the supplied `SampleGrid` in its parameter
  coordinates. It accepts `s: &SurfaceSpec` for the guide contract but does not
  evaluate or validate the field in P1-14; the geometric estimator
  `abs(f(S)-c)/abs(grad f(S))` on a denser grid and control-point refinement
  are P1-15/N5. `tpms-fit` therefore still depends only on `tpms-trace`; no new
  product or dev dependency, and no `tpms-field` dependency, is added.
- **Validation before arithmetic.** Validate in this fixed order:
  1. `FitOpts` through the D-021 option rules: degree in `1..=MAX_DEGREE`
     (`UnsupportedDegree`), finite positive tolerance (`InvalidTolerance`), and
     `max_control_points >= min_control_points >= degree + 1`
     (`InvalidControlPointBounds`).
  2. Sample grid: `nu >= 2`, `nv >= 2`, checked `nu * nv == points.len()`
     (`InvalidSampleGrid { nu, nv, len }`), then every grid point finite in
     flat row-major order (`NonFinitePoint { index }`).
  3. Edge degrees: each of `c0`, `c1`, `d0`, `d1` must have degree exactly
     `opts.degree` (`EdgeDegreeMismatch { edge, expected, actual }`); hence the
     fitted surface is `deg_u = deg_v = opts.degree` and the anisotropic case is
     deferred.
  4. Paired control counts: `c1` must have the same control count as `c0`
     (`EdgeControlCountMismatch { edge: C1, expected, actual }`) and `d1` the
     same as `d0` (`edge: D1`); the control counts themselves may differ
     between `u` and `v`.
  5. Paired knots: `c1.knots()` must equal `c0.knots()` bitwise and
     `d1.knots()` equal `d0.knots()` bitwise
     (`EdgeKnotMismatch { edge, index }`, first differing index).
  6. Clamping: each of the four curves must be clamped to the exact unit domain
     `[0, 1]` (first `degree + 1` knots equal `0.0`, last `degree + 1` knots
     equal `1.0`; `EdgeNotClamped { edge }`). This guarantees the endpoint
     basis is a Kronecker delta, so copying curve control points into the
     boundary row/column reproduces the curve exactly.
  7. Corners: in corner order `0 = (0,0)`, `1 = (1,0)`, `2 = (0,1)`,
     `3 = (1,1)`, compare bitwise against the grid corner and both incident
     edge endpoints (`c0.first`/`d0.first`, `c0.last`/`d1.first`,
     `c1.first`/`d0.last`, `c1.last`/`d1.last`). The first mismatch is
     `CornerMismatch { corner, expected, actual }` with the grid corner as
     `expected` and the edge endpoint as `actual`.
  `FitOpts::parameterization`, `min_control_points` and `max_control_points`
  are validated as option syntax but do not drive P1-14: the supplied edge
  curves are authoritative and P1-15 owns candidate counts/refinement and the
  control-point budget. `FitOpts::tolerance` is the absolute Euclidean
  sample-grid acceptance tolerance.
- **Fixed boundary controls and model.** The surface control grid is
  `n_u x n_v` with `n_u = c0.ctrl().len()` and `n_v = d0.ctrl().len()`, stored
  row-major by `u` row then `v` column. Boundary controls are copied bitwise:
  `P[i][0] = c0.ctrl[i]`, `P[i][n_v-1] = c1.ctrl[i]`,
  `P[0][j] = d0.ctrl[j]`, `P[n_u-1][j] = d1.ctrl[j]`. Surface knots are
  `c0.knots()` and `d0.knots()`. The fit model is
  `S(u_i, v_j) = sum_a sum_b Bu[i,a] Bv[j,b] P[a,b]` on the uniform sample
  parameters `u_i = i/(nu-1)`, `v_j = j/(nv-1)`.
- **Separable interior solve (A11).** Let `P_int` be the
  `(n_u-2) x (n_v-2)` interior block, `Bu_int`/`Bv_int` its restricted basis
  matrices, and `R` the sample grid minus the contribution of all fixed
  boundary controls (rows `a in {0, n_u-1}` and columns `b in {0, n_v-1}`,
  each control counted once). Assemble the two lower-banded Gram matrices
  `G_u = Bu_int^T Bu_int` (half-bandwidth `min(p, n_u-3)`) and
  `G_v = Bv_int^T Bv_int` and the right-hand side
  `H = Bu_int^T R Bv_int`. Factor `G_u` and `G_v` once with the existing
  A9/A10 `banded_cholesky_factor` (including the `1e-12` pivot-ratio guard).
  Solve `G_u Z = H` for every column and coordinate using the one `G_u`
  factor, then solve `Z = P_int G_v` row by row using the one `G_v` factor.
  Each factor is reused across all columns/rows and all three coordinates.
  The two solves are expressed as two small banded systems, not one global
  sparse normal system; no dense matrix or global Kronecker system is built.
  If either interior side has length zero (for example degree 1 with two
  controls), there are no free controls and the solve is skipped while all
  boundary-controlled entries are retained. The assembled surface is
  validated through `ControlGrid::new` and `BSplineSurface::new` and evaluated
  with the existing A4 `eval_surface`.
- **Report and acceptance.** `FitReport` keeps its D-021 fields and gains
  `worst_parameter_v: f64`; for a curve fit this new field is always `0.0` and
  `worst_parameter` remains the sole curve parameter. For a surface fit,
  `max_error` and `mean_error` are the Euclidean errors between fitted surface
  and sample grid at every grid point including boundary samples, `control_points
  = n_u * n_v`, `iterations = 1`, `worst_parameter = u_i` and
  `worst_parameter_v = v_j` of the first maximum in row-major `(i, j)` order.
  Non-finite residuals or errors are typed (`NonFiniteError { sample }`). The
  single fit succeeds when `max_error <= opts.tolerance`; otherwise it returns
  `FitError::ToleranceNotMet { report }` with the achieved report, matching the
  D-021 tolerance rule and never silently accepting a patch. This report is a
  sample-grid Euclidean measure, not the P1-15/N5 field-based geometric error
  estimate on a four-times-denser grid.
- **Typed errors.** Extend `FitError` with `InvalidSampleGrid`,
  `EdgeDegreeMismatch`, `EdgeControlCountMismatch`, `EdgeKnotMismatch`,
  `EdgeNotClamped`, `CornerMismatch`, `NonFiniteError` and the existing
  `ToleranceNotMet` report; reuse existing option, non-finite point, spline and
  A9/A10 banded errors. `BoundaryCurve` from `tpms-trace` names the offending
  edge. `Display` and `Error` are updated for every variant; only `Spline`
  exposes a source. All arithmetic is panic-free with no `unsafe`,
  `unwrap`/`expect`, data-dependent panicking indexing or lint silencing, and
  all arithmetic is deterministic non-fused scalar `f64` in fixed order.
- **C0 scope and watertightness.** The fit enforces position continuity only:
  boundary control points are the exact supplied curve control points, so two
  neighbours that receive the same boundary curve (cloned or identically
  constructed) get bit-identical shared control points. No G1 tangent
  continuity, knot insertion/degree elevation, per-patch adaptive resolution,
  corner projection or refitting of the supplied boundary curves is performed.

## Consequences

- P1-15 can fit edges at a chosen control count, call `fit_patch`, and either
  obtain a patch whose report is within tolerance or receive the achieved
  report in `ToleranceNotMet`; refinement and the denser-grid level-set
  estimator remain a separate, testable layer.
- Shared patch edges are watertight by construction only when callers supply
  the same boundary curve on both sides and both patches use the same edge
  knots/degrees; validation rejects inconsistent pairs instead of silently
  reconciling them.
- The `FitReport` extension is a small public-API change: curve tests and the
  dev benchmark must set/read `worst_parameter_v = 0.0`. It preserves every
  D-021 field and lets the UI heatmap and CI locate a surface worst sample in
  2D without replacing `FitReport` with a second report type.
- The `FitOpts` refinement fields and `SurfaceSpec` field are intentionally not
  used by P1-14; a caller must not expect `fit_patch` to increase control
  counts or evaluate the field. P1-15 must document its refinement and budget
  contract before using them.
- Boundary approximation error is included in the P1-14 report because every
  grid point is measured; if boundary curves are only approximate fits of the
  sample boundary, a patch can fail tolerance even with exact interior
  interpolation. That is deliberate and makes the achieved boundary cost
  visible.
- The fixture tests for the public `fit_patch` entry live in
  `crates/tpms-engine/tests/` because constructing the guide-mandated
  `SurfaceSpec` requires a `tpms_field::Field`; `tpms-fit` itself keeps only
  its allowed `tpms-trace` dependency (dev dependencies are scanned by the
  architecture test) and `tpms-engine` is allowed to depend on field, trace and
  fit.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Solve one global sparse least-squares system for all interior controls | Guide §18.5 and pipeline A11 require the separable tensor-product solve and factoring each small banded system once; a global solver loses the structure and increases cost. |
| Refit boundary curves inside `fit_patch` from grid boundary rows/columns | Boundary control points must be bit-identical to the supplied curves and shared edges must stay exact; refitting would move shared geometry and hide edge mismatches. |
| Accept arbitrary knot domains or non-clamped edge curves | Copying curve control points into a boundary row/column equals the curve only when endpoint basis functions are deltas; arbitrary domains need a different fixed-boundary conversion and were not approved. |
| Return a new `SurfaceFitReport` type or change `worst_parameter` to a pair | Guide §20 fixes `FitReport`; adding one `worst_parameter_v` field preserves curve callers and still gives the surface's 2D worst location. |
| Make P1-14 run the P1-15 refinement loop or evaluate `abs(f(S)-c)/abs(grad f(S))` | Field access belongs to P1-15/N5 (pipeline §20 N5); P1-14 cannot add `tpms-field` as a dependency and must keep the single-fit report honest about what it measured. |
| Return `Ok` when sample error exceeds tolerance and rely on the caller to inspect the report | Contradicts the D-021 tolerance contract and risks silently accepting a bad patch; `ToleranceNotMet { report }` reports the achieved error explicitly. |
| Add G1 tangent constraints or adaptive per-patch control counts | Guide §18.5 states C0 is what STEP B-rep solids require; same-resolution edges and refinement are P1-15 orchestration, not P1-14. |
