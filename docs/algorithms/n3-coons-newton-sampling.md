# Algorithm dossier: N3 - Coons patch plus Newton sampling and fold check

Status: `implemented` (2026-12-22, P1-13; approved 2026-12-22 before production code)
Used by: `tpms-trace::sample`; guide tasks P1-13, P1-14
Decision: [D-022](../decisions/D-022-coons-newton-sampling.md)

## Purpose

Sample a quad's four boundary curves and interior Coons blend on a uniform
`nu x nv` parameter grid, project interior guesses onto the level set, and
reject the patch when any grid cell folds while reporting minimum cell quality.

## Source

Guide §18.4 "Coons-Newton patch sampling" and §20 `tpms-trace` API
(`sample_patch`, `SampleGrid`, `PatchError`); pipeline §20 N3 (reference
oracle: patches on an exact sphere or plane where the surface and a fold-free
parameterisation are known); P1-00 layout experiment report §3 and its
throwaway `layout.py`/`verify.py` prototype (17x17 grid, signed cell area about
the averaged surface normal, scaled Jacobian at the four cell corners,
negative control by swapping interior sides); P1-09 `QuadFace` convention
(D-018).

## Interface

- `sample_patch(spec: &SurfaceSpec<'_>, quad: &QuadFace, res: (usize, usize))
  -> Result<SampleGrid, PatchError>`.
- `SampleGrid { nu, nv, points, min_quality, min_quality_cell,
  max_projection_residual, orientation, area }`; `points` is row-major with
  `index = i * nv + j`, `u = i/(nu-1)`, `v = j/(nv-1)`; `point(i, j)` checks
  bounds.
- Preconditions: finite surface level and positive finite tolerance; each
  resolution dimension in `2..=1_000_000` and product at most `1_000_000`;
  finite quad corners; four valid finite polylines with parallel strictly
  increasing cumulative arc lengths starting at `0.0`; curve endpoints equal
  their designated corners bitwise.
- Postconditions: grid corners equal `quad.corners` exactly; every boundary
  grid point equals the corresponding arc-length curve sample exactly; interior
  points are finite and satisfy the projection tolerance; `orientation` is
  `+1.0` or `-1.0`; `min_quality` is finite; no cell has non-positive signed
  area or scaled Jacobian.
- Errors: typed `PatchError` variants for surface/options, resolution, quad,
  boundary curve, corner mismatch, field evaluation, non-finite points/normals,
  gradient below minimum, projection source, degenerate patch/cell, and fold.

## Pseudocode

1. Validate level, tolerance, resolution, quad corner finiteness.
2. Validate `c0`, `c1`, `d0`, `d1` polylines and bitwise endpoint agreement
   with `[P00, P10]`, `[P01, P11]`, `[P00, P01]`, `[P10, P11]`.
3. Resample each curve at uniform arc-length fractions into arrays of length
   `nu` (`c0`, `c1`) or `nv` (`d0`, `d1`).
4. Allocate the `nu * nv` grid. Write `c0` into row `j = 0`, `c1` into row
   `j = nv - 1`, `d0` into column `i = 0` for `1 <= j < nv - 1`, and `d1` into
   column `i = nu - 1` for `1 <= j < nv - 1`. Boundary points are direct
   curve samples; corners come from `c0`/`c1` and are bitwise `quad.corners`.
5. For each interior `(i, j)`: evaluate the Coons blend using the boundary
   samples at `u_i` and `v_j` and corners `P00, P10, P01, P11`; project the
   guess with `project(spec, guess, &ProjectOpts::default())`; store the
   projected point and update `max_projection_residual`.
6. For every grid point evaluate the gradient once (reusable evaluator),
   require finite components and norm `>= ProjectOpts::default().min_gradient`,
   and store the unit normal.
7. For every cell `(i, j)`:
   - form the area vector
     `0.5 cross(p10-p00, p11-p00) + 0.5 cross(p11-p00, p01-p00)`;
   - normalize the sum of its four corner normals as the cell normal.
8. Compute patch orientation as the sign of
   `dot(sum(area vectors), normalize(sum(all grid normals)))`; reject a
   non-finite or zero orientation.
9. For every cell compute the signed area
   `orientation * dot(area vector, cell normal)` and the scaled Jacobian at
   each of its four corners:
   `dot(cross(du, dv), n_corner) / (|du| |dv|)`, where `(du, dv)` are the two
   cyclic cell edges from that corner. Cell quality is `orientation` times the
   minimum of the four values.
10. If signed area `<= 0` or quality `<= 0`, return `PatchError::Fold` with the
    cell indices and both values. Otherwise track minimum quality/cell and sum
    absolute cell areas.
11. Return `SampleGrid` with the grid, minimum quality/cell, maximum interior
    projection residual, orientation and area.

No recursion. Loops are bounded by the validated resolution; access is checked.

## Complexity

- Time: `O(nu + nv)` boundary resampling, `O((nu-2)(nv-2) * I)` field
  evaluations for Newton projection (`I` projection iterations, at most
  `ProjectOpts::max_iterations`), `O(nu*nv)` gradient evaluations and
  `O((nu-1)(nv-1))` cell geometry.
- Memory: `O(nu*nv)` grid points, normals and per-cell area vectors; no
  per-sample allocation in the projection loop beyond the returned grid
  (projection itself uses one reusable evaluator). Resolutions are capped at
  one million points.

## Numerical notes

- Boundary samples are direct arc-length curve samples and are never projected,
  preserving shared edges and corner bits. Interior Coons guesses are projected
  with the P1-06 deterministic `project` implementation; a failed projection is
  surfaced with its `ProjectError` source and sample index.
- Cell normals use the exact field gradient at grid points, not finite
  differences. Summing four unit normals can cancel on a folded/twisted patch;
  a zero or non-finite sum is a degenerate cell/patch error rather than a
  silently assigned sign.
- Degenerate cells (zero edge, non-finite area vector/normal/quality) are
  rejected; the fold test uses strict `<= 0` for signed area and quality.
- Orientation is derived from the patch's total area vector and mean grid
  normal, so both `+1` and `-1` orientations relative to `+grad f` are valid;
  a patch is folded only when a cell disagrees with that orientation or its
  corner mapping is locally inverted.
- The fold/quality checks are discrete at the sampled cells and corners; they
  are not a continuous self-intersection proof. Boundary curves inherited from
  P1-09 lie on the level set only to the tracing/resampling tolerance, and
  `sample_patch` deliberately does not re-project them.
- No fused multiply-add or reassociation; deterministic scalar `f64` and fixed
  loop order give bit-identical results across runs.

## Chosen variant and rejected alternatives

- **Chosen:** direct curve boundary samples, interior Coons blend projected by
  `project`, unit grid normals, signed cell area about the cell-normal sum,
  scaled Jacobian quality at the four cell corners and orientation from the
  patch total. This matches the P1-00 prototype and guide §18.4, and reuses
  D-015's typed projection.
- **Rejected: project boundary samples too.** Moves shared edges off the
  supplied curves and breaks bitwise boundaries.
- **Rejected: resample boundaries by blending corners.** Discards the actual
  traced/interior curves and cannot guarantee boundary equality.
- **Rejected: fold-check only the total patch area or centre normal.** A local
  fold can cancel globally; every cell and corner must be checked.
- **Rejected: average cell normal without exact field normals.** Depends on
  triangulation and loses the prototype's exact-normal quality definition.
- **Rejected: configurable projection/adaptive refinement in P1-13.** Guide §20
  fixes the three-argument contract; P1-14 owns fitting/refinement.

## Precision tier and tolerance

Deterministic scalar `f64` tier with fixed loop order; no fused operations.
Boundary samples and corners are exact copies. Interior projection tolerance is
`SurfaceSpec::tol` as implemented by P1-06 `project`; gradient normals use
`ProjectOpts::default().min_gradient`. No runtime tolerance or `tol.rs` value is
changed. Expected test tolerances: boundary/corner exactness bitwise; plane
oracle within `1e-12`; sphere interior residual below `SurfaceSpec::tol`
(`1e-10`); gyroid fold count exact zero and quality/area reported.

## Test oracles and invariants

- Plane oracle: a unit square patch on `z = 0` (`f = z`) has exact boundary
  samples, exact corners, `min_quality = 1`, orientation `+1`, area `1`, and
  zero interior projection residual at non-square resolutions.
- Sphere oracle: a curved patch on `x^2 + y^2 + z^2 - 1 = 0` with exact
  spherical-coordinate boundary samples samples fold-free, preserves boundary
  samples, and projects every interior point onto the sphere within tolerance.
- Gyroid test cell: build layout and split (P1-08/P1-09), sample all 48 quads
  at `17 x 17`; expect 0 folds, orientation `-1`, minimum quality near `0.86`
  (P1-00 prototype `0.8552`), normalized total area near `3.0918`, and maximum
  interior projection residual below `1e-10`.
- Boundary exactness: every boundary grid point equals an independent
  arc-length sampling of its curve bit-for-bit; all four grid corners equal
  `quad.corners`.
- Fold negative control: a planar quad whose `d0` boundary bulges across the
  patch is rejected with `PatchError::Fold`; the detector is not vacuous. A
  symmetric bow-tie is rejected as `DegeneratePatch` and a repeated-point
  boundary with fabricated arc lengths as `DegenerateCell`.
- Typed failures and `Display`/`Error` source behavior for invalid level,
  tolerance, resolution, quad, boundary curve, corner mismatch, field
  evaluation, projection, gradient and degenerate/fold cases; deterministic
  repeated sampling.

## Benchmark plan

No release benchmark is required for P1-13: acceptance is deterministic
correctness (no folds, exact boundaries, oracle planes/spheres), matching
P1-06 to P1-10. Sampling cost is reported from the 48-quad 17x17 gyroid test;
a later P1-14/P1-15 patch-fitting benchmark will measure end-to-end sampling and
fitting if a faster variant is proposed. Hardware block is the manual machine
block recorded in P1-12/P1-13 task cards because `cargo xtask env` does not
exist.

## Results

P1-13 implemented in `crates/tpms-trace/src/sample.rs` with re-exports from
`crates/tpms-trace/src/lib.rs`; `split.rs` exposes the existing P1-09 curve
validation, `fraction` and `point_at` helpers as `pub(crate)`. The crate adds no
dependency and no `unsafe`.

- **Tests** - new `crates/tpms-trace/tests/sample.rs` with 13 integration
  tests. `cargo test -p tpms-trace` runs 59 tests (7 layout, 11 project, 13
  sample, 9 split, 11 trace, 8 validate), all passing; the workspace gate runs
  269 tests across 29 binaries with 0 failures, 0 skipped.
- **Plane oracle** - unit square on `z = 0` (`f = z`), 5x4 and 2x2 grids:
  boundary samples and corners bitwise equal to an independent arc-length
  resampler, `min_quality = 1` within `1e-12`, orientation `+1`, area `1`
  within `1e-12`, maximum projection residual exactly `0.0`, checked
  `SampleGrid` index/point accessors and deterministic repeat.
- **Sphere oracle** - 9x9 patch on `x^2 + y^2 + z^2 - 1 = 0` with
  theta `[0.5, 1.0]` and phi `[0.25, 0.75]`: boundaries bitwise exact, every
  sample radius within `1e-9` of `1`, maximum projection residual below
  `1e-10`, orientation `+1`, quality in `(0.5, 1]`, area within `5e-3` of the
  analytic patch area.
- **Gyroid test cell** - 48 quads at `17 x 17` (12,288 cells): 0 folds, all
  orientations `-1`, minimum quality `0.860766` at face 7 / side 0 / cell
  `(9, 5)`, total phase-space area `122.060558` (normalized by `(2*pi)^2`:
  `3.091830`), maximum projection residual `6.433e-11`. The P1-00 prototype
  reported minimum quality `0.8552`, normalized area `3.091830` and residual
  `9.797e-13`; the quality difference is explained by the consistent cyclic
  corner edge orientation in D-022 (the prototype mixed the `p00` corner sign
  relative to the other three corners). All boundaries matched independent
  arc-length sampling bitwise and repeated sampling was identical.
- **Negative and typed failures** - twisted planar quad returns `Fold`;
  symmetric bow-tie returns `DegeneratePatch`; collapsed repeated-point curve
  returns `DegenerateCell`; missing-parameter field returns `Eval` at 2x2 and
  `Projection { sample: (1, 1), source: ProjectError::Eval(UnknownParam) }` at
  3x3; gradient-overflow field returns `NonFiniteNormal`; huge plane returns
  `NonFinitePoint`; `f = z^2` returns `GradientTooSmall`; validation order,
  malformed boundary curves, all eight curve endpoints (including `-0.0`),
  `Display`/`Error::source` and defaults are covered.
- **Performance** - no release benchmark is required for P1-13; the gyroid test
  exercises 48 quads / 12,288 cells in about 0.8 s in the debug test profile
  including boundary/determinism checks.
- **Gate and docs** - `cargo xtask check --full` (2026-12-23): 6 stages PASS
  (fmt, clippy, test, spdx 58 files, deny, doc) with 269 tests run, 269 passed,
  0 skipped. `cargo xtask docs`: PASS, 127 HTML pages; independent relative
  href scan checked 2,122 links with 0 broken (site-root paths excluded). CI,
  docs workflow and live-site evidence are recorded in `docs/tasks/P1-13.md`.

## Machine block (manual, 2026-12-22)

`cargo xtask env` does not exist in this repository, so the machine block was
collected manually from `rustc -Vv`, `cargo --version` and CIM queries:

- `rustc 1.100.1 (20ddd0171 2026-11-25)`, commit hash
  `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, commit date `2026-11-25`, host
  `x86_64-pc-windows-msvc`, LLVM `23.1.5`
- `cargo 1.100.1 (3acc79c0c 2026-11-05)`
- Intel Core i7-10510U CPU @ 1.80 GHz, 4 cores / 8 logical processors
- 8,412,450,816 bytes RAM (7.83 GiB)
- Microsoft Windows 10 Pro, version 10.0.19045, build 19045, 64-bit

## Approval

Approved by the maintainer on 2026-12-22 as drafted (delegated to the agent for
P1-13); production implementation and verification followed in P1-13.
