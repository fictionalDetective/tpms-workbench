# P1-11 - B-spline core feasibility spike: custom implementation versus curvo and truck-geometry

Guide: §5 decision D-003, §8 dependency policy, §17.3, §18.5, §18.8 P1-11,
§20 `tpms-fit` contracts, pipeline §19 (spike rules), §20 A1-A4, §21, §22
� Role GEO � Decision: [D-020](../decisions/D-020-bspline-core.md) (proposed)

## Verdict

**Recommendation: keep the B-spline core as a custom implementation in
`tpms-fit` (status proposed, awaiting maintainer approval).** Both external
candidates pass the licence, maintenance and numerical-accuracy criteria on
the seeded patch, but **neither supplies the separable fixed-boundary surface
fit or a banded solver**; either would still require an in-project fitter,
typed validation wrapper and allocation control. The custom prototype adds
**zero product dependencies**, builds clean in **1.70 s**, allocates nothing
in point/derivative evaluation, and is faster in the hot path than both
candidates. No product code or manifest was changed by this spike, and no
production B-spline implementation has started.

## Question and criteria

The guide's D-003 asks whether `tpms-fit` should own its B-spline core or
depend on `curvo` or `truck-geometry`, before P1-11: fit one patch both ways
and compare knot/solver control, licence and maintenance. The repository
records this as D-020 because guide D-003 collides with the Phase 0 ADR.
Criteria C1-C5 were written in D-020 before the spike:

- **C1:** crate and transitive default-feature licences on the D-002 allowlist,
  crates.io only, no unapproved product dependency.
- **C2:** repository not archived; release or commit within 12 months and
  current issue/PR activity observed 2026-12-21.
- **C3:** clamped bicubic tensor-product surface with arbitrary nondecreasing
  knots (including repeated interior knots) and finite 3D control points;
  deterministic positions/derivatives; and either the separable/banded
  fixed-boundary fitter or enough access to own it without reimplementing the
  core.
- **C4:** same seeded patch, positions at most `1e-12` and first derivatives at
  most `1e-10` from an independent slow de Boor/Cox-de Boor oracle; no panics;
  record fit residuals, API/source lines and timing.
- **C5:** dependency count, clean release build time, hot-path allocation and
  typed errors without `unwrap`/`expect`.

Decision rule: adopt an external crate only if it passes C1-C5 and offers a
clear fitting/numerics advantage; otherwise keep the custom core in `tpms-fit`.

## Method and environment

Environment (observed 2026-12-21/22): Windows 10 Pro `10.0.19045` 64-bit,
Intel Core i7-10510U (4 cores / 8 logical), 7.8 GiB RAM, `rustc`/`cargo`
1.100.1 (`20ddd0171` / `3acc79c0c`), Python 3.13.7, NumPy 2.3.3, SciPy 1.18.1.
Build commands unset `RUSTC_WRAPPER` and set `CARGO_BUILD_JOBS=3`; the
standalone experiment is not a workspace member and is never shipped.

Experiment files (`experiments/p1-11-bspline-spike/`): README; `src/main.rs`
(custom A1-A4 prototype, independent recursive oracle, banded Cholesky
fixed-boundary separable fit, seeded target surface, feature-gated candidate
evaluation, timing); `Cargo.toml`/`Cargo.lock`; and `out/` logs for each
feature variant, cargo trees and build times.

1. **Patch and fit.** A `7x7` bicubic control net (`nu = nv = 7`) with knots
   `u = [0,0,0,0,0.3,0.3,0.7,1,1,1,1]` and
   `v = [0,0,0,0,0.25,0.25,0.75,1,1,1,1]` (repeated interior knots of
   multiplicity 2). The target is the smooth seeded surface
   `[10u + 0.6 sin(2pi v), 10v + 0.4 cos(2pi u),
   1.5 sin(2pi u) cos(2pi v) + 0.25uv]` sampled on a `41x41` grid. Boundary
   curves are fitted separately with both endpoints fixed; corners are fixed
   bit-identically; interior control points are solved separably via
   `G_u P G_v = Bu_int^T R Bv_int` with a banded Cholesky factor (bandwidth 3)
   factored once per direction and reused across columns and coordinates.
2. **Independent oracle.** A slow recursive Cox-de Boor basis, its recursive
   derivative, and tensor-product de Boor point recursion evaluate the fitted
   patch at 215 parameters: 200 seeded random pairs plus 15 endpoints, corners
   and repeated-knot/domain probes. This oracle is also compared against the
   recursive basis sum (`5.329e-15` max abs), and its derivatives against
   central finite differences with `h = 1e-6` away from knots
   (`max |du| = 7.292e-10`, `max |dv| = 1.088e-9`, consistent with
   truncation/rounding at that step).
3. **Candidate construction.** The same fitted control points and knots are
   passed to `curvo::prelude::NurbsSurface3D::<f64>::try_new` (homogeneous
   `Point4` weights 1.0) and
   `truck_geometry::prelude::BSplineSurface::<Point3>::try_new`
   (`KnotVec::from`). All candidate evaluations are wrapped in
   `catch_unwind` to count panics; the errors use max absolute coordinate
   difference from the oracle. Timing is best of three rounds at one seeded
   parameter (200,000 point calls, 50,000 derivative calls).
4. **Fixtures for production tests.** Independent dev-only SciPy generator
   `tools/oracle/gen_bspline_fixtures.py` produced the committed
   `crates/tpms-fit/tests/fixtures/bspline_scipy.json`; see below.

## Results

### Fit residuals (all candidates share the fitted patch)

| Quantity | Value |
| --- | --- |
| Sample grid | `41x41`; interior control net `5x5`; banded Cholesky bandwidth 3 |
| Sample max residual / rms residual | `1.057058e-1` / `4.312847e-2` |
| Normal-equation gradient max | `6.869769e-13` |
| Boundary max residual / corner error | `2.095066e-2` / `0.0` |
| Cholesky diagonal max/min ratios | bottom `1.771332`, top `1.771332`, left `1.856931`, right `1.856931`, interior u `1.771332`, interior v `1.856931` |

The sample residual is approximation error of the coarse `7x7` basis for the
sinusoidal target, not a solver failure: the normal-equation gradient is at
rounding scale and the Cholesky diagonal ratios are below 2. Boundary curves
and corners are fixed exactly by construction.

### Accuracy against the independent oracle (C4)

All 0 panics; max absolute errors over 215 parameters (random-interior subset
200 points in parentheses):

| Candidate | Position max | `dS/du` max | `dS/dv` max |
| --- | --- | --- | --- |
| Custom prototype | `3.553e-15` (`3.553e-15`) | `3.375e-14` (`3.020e-14`) | `3.553e-14` (`3.553e-14`) |
| `curvo` 0.4.0 | `7.105e-15` (`7.105e-15`) | `2.487e-14` (`2.487e-14`) | `2.132e-14` (`2.132e-14`) |
| `truck-geometry` 0.5.0 | `5.329e-15` (`5.329e-15`) | `1.776e-14` (`1.599e-14`) | `2.132e-14` (`2.132e-14`) |
| C4 threshold | `<= 1e-12` | `<= 1e-10` | `<= 1e-10` |

Probes at `(1,1)`, `(0.3,0.45)`, `(0.55,0.25)`, `(0.3,0.25)` and `(0,0)`
(including repeated-knot parameters and domain endpoints) were all at most
`1.421e-14` in position and first derivatives for both candidates; the custom
prototype is included in the 215-point maxima above.

### Timing (release, best of three, one seeded parameter)

| Implementation | Point ns/call | First derivatives ns/call |
| --- | --- | --- |
| Custom prototype | `67.9` combined (`62.8-71.1` solo runs) | `142.1` combined (`126.2-144.4` solo) |
| `curvo` `point_at` / `rational_derivatives` | `151.4` combined (`120.7-139.6` solo) | `958.8` combined (`816.9-941.8` solo) |
| `truck` `subs` / `subs`+`uder`+`vder` | `276.5` combined (`232.5-251.1` solo) | `1,027.7` combined (`868.8-906.0` solo) |

The combined run builds all candidates in one binary; solo runs compile only
one candidate feature. The custom prototype is about 2.2x faster than `curvo`
and 4.1x faster than `truck` for points, and about 6.8x / 7.2x faster for
first derivatives in the combined run. These are single-machine feasibility
numbers, not product benchmarks.

### Build, dependency and integration cost (C5)

| Variant | Added packages (unique, target `x86_64-pc-windows-msvc`) | Clean release build | Hot-path allocation | Error/validation path |
| --- | --- | --- | --- | --- |
| Custom only (`--no-default-features`) | `0` (1 incl. root) | `1.70 s` | none (stack arrays) | can return typed errors; no `unwrap`/`expect` needed |
| Custom + `curvo` | `69` (70 incl. root) | `50.50 s` | `point_at` stack buffers for degree `<= 15`; `rational_derivatives` allocates nested `skl`/`temp` and output `Vec`s | `try_new` returns `anyhow::Error`; `point_at` calls `dehomogenize(...).unwrap()` |
| Custom + `truck-geometry` | `27` (28 incl. root) | `20.10 s` | `subs`, `uder`, `vder` each allocate basis `Vec`s | `try_new` typed `truck_geometry::errors::Error` but incomplete validation; `new` panics; `bspline_basis_functions` panics on error |
| Both (default) | `83` (84 incl. root) | `58.38 s` | as above | as above |

Evidence: `out/build-times.txt`, `out/cargo-tree-*.txt`, `out/run-*.txt`.
`cargo metadata` over the both-feature spike (90 packages, 10 unique licence
expressions) shows every transitive licence expression has a branch on the
D-002 allowlist; `byteorder 1.5.1` is `Unlicense OR MIT`, accepted through
MIT. `curvo 0.4.0` is MIT, `truck-geometry 0.5.0` Apache-2.0, and all come
from crates.io. Cargo-deny was not run on the standalone experiment; this was
a manual SPDX-expression check against `deny.toml`.

### Maintenance observation (C2, GitHub API on 2026-12-21)

- `mattatz/curvo`: not archived; last push `2026-12-14T00:49:18Z`; 219 stars;
  0 open issues; recent PRs #124, #123, #120 closed; no GitHub release object
  (404); crates.io 0.4.0.
- `ricosjp/truck`: not archived; last push `2026-12-21T01:52:29Z`; 1,726
  stars; 57 open issues; recent PRs #156, #155, #154 open; no GitHub release
  object (404); crates.io 0.5.0.

### API/source evidence (crates in the local cargo registry, observed 2026-12-21)

`curvo-0.4.0`:

- `src/surface/nurbs_surface.rs:78-110` `try_new`: `anyhow::Result<Self>`,
  checks non-empty/rectangular grid, calls `KnotVector::try_validate` and
  `try_validate_control_points`; `src/knot/knot_vector.rs:107-119` validates
  finite monotone knots and exact length; `src/curve/nurbs_curve.rs:2436-2451`
  validates finite coordinates and positive weights.
- `src/surface/nurbs_surface.rs:256-259` `point_at` calls
  `dehomogenize(&p).unwrap()`; `:262-268` `point` uses `point_in_span`
  (`:280+`), whose basis values go through
  `src/knot/knot_vector.rs:422-435` `with_basis_functions` and the
  `in_stack_buffers!` macro (`:14-34`), so point evaluation is stack-only for
  `degree + 1 <= 16` (and heap otherwise).
- `src/surface/nurbs_surface.rs:654-662` `rational_derivatives` calls
  `derivatives_in_span` (`:709-780`), which allocates `skl` nested `Vec`s and
  a per-call `temp` `Vec`, plus the output `Vec<Vec<...>>`; derivative basis
  buffers are stack-backed only within the same degree bound.
- `src/knot/knot_vector.rs:266-278` `find_knot_span_index` snaps both domain
  ends with an epsilon; `basis_functions_into` (`:461+`) divides by
  right/left sums with no explicit zero-denominator branch.
- No surface least-squares fitter or banded solver was found in the crate.

`truck-geometry-0.5.0`:

- `src/nurbs/bspsurface.rs:17-19` `BSplineSurface::new` unwraps with
  `unwrap_or_else(|e| panic!("{e}"))`; `:31-57` `try_new` returns
  `truck_geometry::errors::Error` (`EmptyControlPoints`,
  `TooShortKnotVector`, `ZeroRange`, `IrregularControlPoints`) but does not
  check knot monotonicity or finiteness; degree is inferred from vector
  lengths. `src/errors.rs:8-172` defines the typed error enum.
- `src/nurbs/bspsurface.rs:589-602` `subs` calls
  `uknot_vec.bspline_basis_functions(degree0, u)` and
  `vknot_vec.bspline_basis_functions(degree1, v)`; `:628-645` `uder` and
  `:671-688` `vder` likewise allocate basis vectors per call.
- `src/nurbs/knot_vec.rs:145-150` `bspline_basis_functions` panics on error;
  `:195-231` `try_bspline_basis_functions` allocates `vec![0.0; n]`
  (`:213`) and includes an internal `unwrap` fallback.
- `KnotVec::from(Vec<f64>)` sorts the vector (documented in the error docs);
  `try_new` does not itself reject unsorted intersections.
- No surface least-squares fitter or banded solver was found in the crate.

### Fixtures for the production test (pipeline §22)

`tools/oracle/gen_bspline_fixtures.py` (SPDX, dev-only, never shipped) was
run with Python 3.13.7 / NumPy 2.3.3 / SciPy 1.18.1 and seed `20261214`. It
writes `crates/tpms-fit/tests/fixtures/bspline_scipy.json`: **25 cases**
(degrees 1-5, control counts `p+1`, `p+4`, `p+12`, non-repeated cases plus
multiplicity-2 repeated-knot cases where an interior-knot count >= 2 exists),
each with 200 random derivative parameters and values at endpoints, interior
knots and random parameters. File size **1,590,495 bytes**; SHA-256
`5336e1d939b8ce881e066ddd0e775cd6f983a3275d028888d20201caeeed38b5`;
regenerating produced the identical hash. SciPy 1.18.1's
`BSpline.derivative()` rejects repeated interior knots (FITPACK `splder`), so
the committed script uses `BSpline(u, nu=k)` directly, which supports repeated
knots and was checked against `.derivative()` on simple-knot cases (within
`5.7e-14` / `1.8e-12` in the earlier comparison). No fixture number was typed
by hand; Rust tests will load these committed values with `serde_json` and
make the values/derivatives assertions at `1e-12` / `1e-10` after P1-11
approval.

## Criteria summary and recommendation

| Criterion | Custom core | `curvo` 0.4.0 | `truck-geometry` 0.5.0 |
| --- | --- | --- | --- |
| C1 licence/policy | own code | pass (MIT); new dependency | pass (Apache-2.0); new dependency |
| C2 maintenance | own code | pass | pass |
| C3 knot/solver control | own A1-A11 | patch/knot evaluation pass; no fitter/solver | patch/knot evaluation pass; no fitter/solver |
| C4 accuracy | pass (`3.553e-15` pos / `3.375e-14` deriv) | pass (`7.105e-15` / `2.487e-14`) | pass (`5.329e-15` / `1.776e-14`) |
| C5 integration cost | 0 added deps, 1.70 s build, zero hot-path alloc | +69 deps, 50.50 s, derivative/API wrapper costs | +27 deps, 20.10 s, derivative alloc/panic wrapper costs |
| Verdict | **recommended** (pending maintainer) | rejected by decision rule | rejected by decision rule |

The decision rule is met by keeping the custom core: no candidate supplies
the fitter or banded solver, both still need an in-project fitting layer and
typed wrapper, and the custom prototype wins on dependency count, build time
and hot-path evaluation speed. The final accept/reject decision is the
maintainer's; D-020 stays `proposed` and the A1-A4 dossiers stay `draft` until
then.

## Known limits, recorded rather than hidden

- **Standalone spike, not product code.** `experiments/` is outside the cargo
  workspace and gate, compiled only on this machine; no property tests,
  fuzzing or CI coverage for the experiment. The production implementation
  must repeat the accuracy evidence with in-repo oracle/property tests and the
  committed SciPy fixtures.
- **Single patch and target.** One `7x7` bicubic patch with two repeated
  interior knots, one smooth seeded target, `41x41` samples, 215 evaluation
  parameters and one timing parameter. No degree 1-5 sweep, no Hermite
  boundary conditions, no refinement loop, no ill-conditioned/duplicate data
  or singular fits.
- **Candidate error paths inspected, not fuzzed.** `curvo` and `truck`
  `try_new`/panic/alloc claims come from source reading at the cited lines;
  only valid-input construction and evaluation were exercised. Out-of-domain,
  non-finite and malformed inputs were not fuzzed across candidates.
- **Timing and build variability.** Best-of-three in a single process;
  numbers vary with machine load and feature/code layout (`curvo` point
  ranged `120.7-151.4 ns` between solo and combined runs). Build times ran
  sequentially after `cargo clean` with the shared wrapper disabled and three
  jobs on this 8-thread laptop.
- **Fixture scope.** 25 one-dimensional curve cases used to cross-check
  values and first/second derivatives; tensor-product surface evaluation is
  covered by the spike's oracle, and production tests will combine both. The
  generator uses `nu=` rather than `BSpline.derivative()` because of the
  SciPy 1.18.1 repeated-knot limitation; simple-knot agreement was checked in
  the earlier run but that comparison is not a committed test.
- **No product change.** No manifest, lockfile, guide, toolchain or `tol.rs`
  edit; no `unsafe`; no production B-spline code before D-020 approval and
  dossier approval.
