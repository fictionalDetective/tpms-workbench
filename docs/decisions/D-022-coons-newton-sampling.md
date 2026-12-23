# D-022: Coons-Newton patch sampling uses arc-length boundary samples, interior projection and signed-area fold rejection

- **Status:** accepted
- **Date:** 2026-12-22
- **Deciders:** project maintainer (delegated to the agent for P1-13)
- **Guide:** §18.1 leading hypothesis; §18.4 Primitive 1 and Coons-Newton patch
  sampling; §18.8 P1-13; §20 `tpms-trace` API (`sample_patch`, `SampleGrid`,
  `PatchError`); pipeline §20 N3; D-004 patch layout; D-015 Newton projection;
  D-018 n-gon split; P1-00 layout experiment report

## Context

P1-09 (`split_layout`, D-018) produces 48 self-contained `QuadFace` values for
the gyroid phase cell. Each carries four corners and four arc-length
parameterised boundary curves in the guide's Coons order: `c0` from `corners[0]`
to `corners[1]`, `c1` from `corners[2]` to `corners[3]`, `d0` from `corners[0]`
to `corners[2]` and `d1` from `corners[1]` to `corners[3]`. Guide §18.4 and the
P1-00 prototype define the next step: blend these curves with the Coons
formula, project interior samples with Primitive 1, take boundary samples
directly from the curves, and reject folded cells while reporting the minimum
cell quality. Guide §20 names `sample_patch(s, q, res) -> Result<SampleGrid,
PatchError>` but leaves the grid layout, validation order, fold metric and
typed failures open.

## Decision

**Implement `tpms-trace::sample_patch(&SurfaceSpec, &QuadFace, (usize, usize))
-> Result<SampleGrid, PatchError>` as a deterministic Coons-Newton sampler with
exact curve boundary samples, interior `project` calls, signed-area fold
rejection and a reported minimum scaled Jacobian.**

- **Grid and report types.** `SampleGrid` stores `nu`, `nv`, flat row-major
  `points` (`index = i * nv + j`, parameters `u = i/(nu-1)`, `v = j/(nv-1)`),
  minimum cell `quality`, its `(i, j)` cell, maximum interior projection
  `max_projection_residual`, patch orientation `+1.0`/`-1.0` relative to
  `+grad f`, and total absolute `area`. `point(i, j)` returns a checked grid
  point. `DEFAULT_PATCH_RESOLUTION = (17, 17)` matches the P1-00 prototype;
  each resolution dimension must lie in `2..=1_000_000` and `nu * nv` must not
  exceed `1_000_000`, so every allocation is bounded.
- **Validation before field work.** `sample_patch` checks the level and
  tolerance, then the resolution, then the four corners (finite coordinates),
  then each boundary polyline (at least two finite points, parallel finite
  strictly increasing arc lengths starting at `0.0`), then bitwise agreement
  between each curve endpoint and its designated corner. Boundary curves are
  `c0`, `c1`, `d0`, `d1` in the D-018 order; a mismatch is
  `PatchError::CornerMismatch`. All failures are typed values, never panics.
- **Boundary samples are exact curve samples.** Each boundary curve is
  resampled by uniform arc-length fractions `i/(nu-1)` or `j/(nv-1)` using the
  P1-09 polyline sampler. Boundary grid points are written directly from
  `c0`/`c1`/`d0`/`d1` (with `c0`/`c1` owning the corners); they are never
  blended or projected. Consequently grid corners are bit-identical to
  `QuadFace::corners`, and every boundary grid point equals the corresponding
  curve sample bit-for-bit.
- **Interior Coons blend and projection.** With `P00 = corners[0]`,
  `P10 = corners[1]`, `P01 = corners[2]` and `P11 = corners[3]`, interior
  samples use
  `S(u,v) = (1-v)C0(u) + vC1(u) + (1-u)D0(v) + uD1(v) - [(1-u)(1-v)P00 +
  u(1-v)P10 + (1-u)vP01 + uvP11]` and are projected with `project` using
  `ProjectOpts::default()`. Projection failures carry the quad, sample index
  and source `ProjectError`; non-finite guesses or results are typed.
  `max_projection_residual` is the largest estimated distance returned by
  `project` for interior samples.
- **Normals, orientation, folds and quality.** The field gradient is evaluated
  once per grid point with the reusable evaluator; gradients must be finite and
  have norm at least `ProjectOpts::default().min_gradient`, and are normalised
  to unit normals. Each cell's area vector is
  `0.5 cross(p10-p00, p11-p00) + 0.5 cross(p11-p00, p01-p00)`. The cell normal
  is the normalised sum of its four corner normals. Patch orientation is the
  sign of `dot(sum(area vectors), normalised sum of all grid normals)`; a
  non-finite or zero orientation is `DegeneratePatch`. The signed cell area is
  `orientation * dot(area vector, cell normal)`. Quality is `orientation` times
  the minimum over the four cell corners of
  `dot(cross(du, dv), n_corner)/(|du| |dv|)` using each corner's exact gradient
  normal and taking the two cell edges from that corner in cyclic boundary
  order (`p00 -> p10 -> p11 -> p01`), so the four raw values share the same
  geometric sign for a regular cell. This follows the P1-00 scaled-Jacobian
  definition while fixing the prototype's mixed corner edge orientation. A
  patch is rejected with
  `PatchError::Fold { cell, signed_area, quality, .. }` if any cell has a
  non-positive signed area or non-positive quality; accepted grids report the
  minimum quality and its cell.
- **Typed failures.** `PatchError` has `InvalidLevel`, `InvalidTolerance`,
  `InvalidResolution { nu, nv }`, `InvalidQuad { face, side }`,
  `InvalidBoundary { face, side, curve }`, `CornerMismatch { face, side, curve,
  corner, expected, actual }`, `Eval(EvalError)`, `NonFinitePoint { face, side,
  sample, point }`, `NonFiniteNormal { face, side, point, gradient }`,
  `GradientTooSmall { face, side, point, gradient_norm }`, `Projection { face,
  side, sample, source }`, `DegeneratePatch { face, side }`, `DegenerateCell
  { face, side, cell }` and `Fold { face, side, cell, signed_area, quality }`;
  `Display` and `Error` are implemented and only `Eval` and `Projection` expose
  a source. `BoundaryCurve` names `C0`, `C1`, `D0`, `D1`.
- **Scope and dependencies.** `tpms-trace` adds no dependency and no `unsafe`.
  Sampling stays in field coordinates (presets remain phase coordinates per
  D-012); callers map world coordinates and tolerances. No fitting, adaptive
  resolution, surface evaluation or cap generation is added in P1-13.

## Consequences

- P1-14 receives a flat, deterministic `SampleGrid` with exact boundary
  samples and corners suitable for boundary-fixed surface fitting, plus the
  minimum quality, orientation, area and maximum projection residual needed for
  diagnostics and regression tests.
- The gyroid test cell (48 quads at 17x17) reproduces the P1-00 prototype's
  no-fold result, negative orientation relative to `+grad f`, minimum scaled
  Jacobian near `0.861` and normalized total quad area `3.091830` (reported in
  the P1-13 task card). The small quality difference from the prototype's
  `0.8552` is the consistent cyclic corner edge orientation, which checks all
  four corners instead of mixing their sign. A deliberately twisted planar quad
  is rejected, proving the fold detector is not vacuous.
- Exact boundary samples mean boundary curves are not re-projected by
  `sample_patch`; any boundary residual is inherited from the supplied curve
  and must be handled by the caller or P1-14's fitting contract. Fold checks
  are discrete at the sampled cells and corners, not a continuous
  self-intersection proof.
- The sampler fixes resolution per call and does not refine adaptively; the
  P1-14 fit loop may request denser grids. Schwarz D still has no split layout
  (D-018), so P1-13's gyroid acceptance is the test cell.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Project boundary samples as well as interior samples | Would move shared edges off the fitted/ traced curves and break exact boundary correspondence; guide §18.4 says boundary samples come directly from the boundary curves |
| Recompute boundary curves by blending the four corners instead of sampling the supplied polylines | Ignores the actual arc-length curves and would change shared boundaries; corners and boundary samples must match `QuadFace` exactly |
| Fold-check using a fixed `+grad f` sign per patch only | A patch may legitimately be oriented `-1` relative to `+grad f` (the gyroid faces are); orientation must be derived from the patch itself and folds detected relative to that orientation |
| Reject only on total patch area or a single centre normal | A local fold can cancel in the total or hide between samples; every cell's signed area and corner scaled Jacobian must be checked |
| Use the averaged cell normal without field normals | Loses the exact surface normal convention of the P1-00 prototype and makes quality depend on triangulation; evaluating the unit gradient at each grid point is deterministic and matches the prototype |
| Add configurable projection options or adaptive resolution to `sample_patch` | Guide §20 fixes the three-argument signature and P1-14 owns refinement; defaults are the P1-06 `ProjectOpts::default()` and the P1-00 17x17 convention |
| Return `Option`/panic or silently clamp invalid curves | Later fitting and QA need typed diagnostics with face/side/curve/cell indices; no path may panic on malformed input |
