# D-020: B-spline core choice - custom implementation versus curvo or truck-geometry

- **Status:** accepted (maintainer decision 2026-12-22: custom core in `tpms-fit`)
- **Date:** 2026-12-21 (criteria recorded before the spike; accepted 2026-12-22)
- **Deciders:** project maintainer; evidence produced by the agent
- **Guide:** §5 decision log D-003 ("Custom B-spline core versus `curvo` or
  `truck-geometry`"); §8 dependency policy; §17.3 and §18.5 fitting design;
  §18.8 P1-11; pipeline §19 feasibility-spike criteria and dossier gate;
  D-002 licence policy

## Context

The guide's decision D-003 asks whether `tpms-fit` should own a custom
B-spline core or depend on an existing geometry crate, before P1-11 begins:

> Fit one patch both ways; compare control over knots and banded solves,
> license, maintenance activity.

The repository already uses D-003 for the Phase 0 direct-from-field tracing
ADR (`docs/decisions/D-003-direct-field-tracing.md`), so the guide's B-spline
core decision is recorded here as D-020.

P1-11 needs knot-span search (A1), basis values (A2), basis derivatives (A3)
and curve/surface point evaluation (A4), in f64, deterministic tier, with no
`unsafe`, typed failures and no allocation per evaluation. Later fitting
(P1-12, P1-14) needs clamped tensor-product surfaces with fixed boundary
control points, repeated interior knots, and separable banded least-squares
solves (A9-A11).

## Criteria (written before the spike)

The spike is time-boxed to one working block. A candidate core is acceptable
for `tpms-fit` only if all of the following hold:

1. **Licence and policy (C1).** The crate and every transitive dependency
   on the default feature set are on the D-002 allowlist, come from
   crates.io, and require no new product dependency approval.
2. **Maintenance (C2).** The repository is not archived; it has a release or
   commit within the last 12 months and current issue/PR activity as observed
   on 2026-12-21.
3. **Knot and solver control (C3).** It can represent a clamped bicubic
   tensor-product surface with an arbitrary nondecreasing knot vector
   (including a repeated interior knot) and finite 3D control points; evaluate
   positions and derivatives deterministically at arbitrary parameters; and
   either provide the separable/banded least-squares fit needed for fixed
   boundary control points or expose enough knot/control-point access for
   `tpms-fit` to own that solver without reimplementing the core.
4. **One-patch fit accuracy (C4).** The same random sample patch is fitted
   through each candidate and evaluated at the same seeded parameters. For
   positions the maximum difference from an independent slow de Boor oracle
   must be at most `1e-12`; for first derivatives at most `1e-10`; the
   evaluation must not panic on valid input. The spike records the fit
   residuals, API/source lines needed, and evaluation timing.
5. **Integration cost (C5).** Report the dependency count added to the
   product, clean release build time, whether hot-path evaluation allocates,
   and whether the wrapper can return typed errors without `unwrap`/`expect`.

**Decision rule.** Adopt an external crate only if it passes C1-C5 and offers
a clear advantage in fitting/numerics control that outweighs its dependency
and wrapper cost. If neither crate supplies the surface fitter or banded
solver, and both need an in-project least-squares layer and typed wrapper,
keep the custom core in `tpms-fit`. The maintainer decides after reviewing
the spike report and updates this record to accepted or rejected.

## Decision (accepted 2026-12-22)

Keep the B-spline core in `tpms-fit` as a custom implementation, with no
runtime dependency on `curvo` or `truck-geometry`. The maintainer accepted
this record and approved dossiers A1-A4 on 2026-12-22, so production
implementation in `tpms-fit` (P1-11) may proceed. The spike evidence below
supports this choice under the decision rule: neither candidate supplies the
fixed-boundary surface fitter or banded solver, both would still need an
in-project least-squares layer and a typed wrapper, and the custom prototype
is faster in the hot path, adds zero product dependencies and builds in
1.70 s clean.

## Evidence (spike run 2026-12-21/22)

Full report: `docs/reports/P1-11-bspline-core-spike.md`. Standalone
experiment (not a workspace member, never shipped):
`experiments/p1-11-bspline-spike/` with README, `src/main.rs`, pinned
`Cargo.lock` and `out/` run, cargo-tree and build-time logs. The same seeded
patch (`7x7` bicubic control net, repeated interior knots `0.3/0.3` and
`0.25/0.25`, `41x41` sample grid) was fitted once with the spike's
separable fixed-boundary least-squares layer and evaluated with all three
candidates.

| Criterion | Evidence | Result |
| --- | --- | --- |
| C1 licence/policy | `curvo 0.4.0` is MIT (`github.com/mattatz/curvo`); `truck-geometry 0.5.0` is Apache-2.0 (`github.com/ricosjp/truck`); spike `cargo metadata` (x86_64-pc-windows-msvc) shows every transitive expression has an allowlisted branch under D-002 (`byteorder 1.5.1` is `Unlicense OR MIT`, allowed via MIT); all from crates.io | **Pass** for both; external use would still be a new product dependency under D-002 |
| C2 maintenance | Observed 2026-12-21: `curvo` not archived, last push 2026-12-14, 219 stars, 0 open issues, recent PRs #124/#123/#120 closed; `truck` not archived, last push 2026-12-21, 1,726 stars, 57 open issues, recent PRs #156/#155/#154 open; crates.io versions 0.4.0 / 0.5.0, no GitHub release object (404) | **Pass** for both |
| C3 knot/solver control | Both accepted the clamped bicubic patch with repeated interior knots and finite 3D control points and evaluated positions and first derivatives at 215 seeded points (`curvo` via homogeneous positive-weight `Point4`, `truck` via `KnotVec`/`Point3`). Neither crate contains a surface least-squares fitter or banded solver; the spike had to own the separable fixed-boundary fit for all three | Representation/evaluation **pass**; **no fitter or solver supplied** |
| C4 one-patch accuracy | All 0 panics. Max errors over 215 points (200 random + endpoints/knot probes): custom pos `3.553e-15`, du `3.375e-14`, dv `3.553e-14`; curvo pos `7.105e-15`, du `2.487e-14`, dv `2.132e-14`; truck pos `5.329e-15`, du `1.776e-14`, dv `2.132e-14` (`<= 1e-12` / `<= 1e-10` thresholds). Fit: sample max residual `1.057058e-1` (rms `4.313e-2`), normal-equation gradient max `6.870e-13`, boundary max residual `2.095e-2`, corner error `0`; Cholesky pivot ratios `1.771332` / `1.856931` | **Pass** for all three |
| C5 integration cost | Added product packages: custom `0`, `curvo` `69` (with `nalgebra`), `truck` `27`, both `83`. Clean release build (`cargo clean`, wrapper unset, jobs 3): custom `1.70 s`, `curvo` `50.50 s`, `truck` `20.10 s`, both `58.38 s`. Hot path: custom stack-only; `curvo` point uses stack buffers for degree `<= 15` but `rational_derivatives` allocates nested `skl`/`temp` and output `Vec`s; `truck` `subs`/`uder`/`vder` each allocate basis `Vec`s. Error paths: `curvo::try_new` returns `anyhow::Error` and `point_at` calls `dehomogenize(...).unwrap()`; `truck::BSplineSurface::new` panics, `try_new` returns typed `truck_geometry::errors::Error` with incomplete validation, and `bspline_basis_functions` panics on error | External crates need a typed validation wrapper; custom has the lower cost |

Timing on the same machine (release, best of three, 200,000 point calls and
50,000 derivative calls at one seeded parameter) supports the custom core
recommendation: custom point `62.8-71.1 ns` and first derivatives
`126.2-144.4 ns`; `curvo` `point_at` `120.7-139.6 ns` solo (`151.4 ns` in the
combined run) and `rational_derivatives` `816.9-941.8 ns` solo (`958.8 ns`
combined); `truck` `subs` `232.5-251.1 ns` solo (`276.5 ns` combined) and
`subs`+`uder`+`vder` `868.8-906.0 ns` solo (`1,027.7 ns` combined). The
timings are single-machine evidence for the decision, not product
benchmarks.

## Consequences

- Accepted: `tpms-fit` owns A1-A4 and later A9-A11, with const-generic
  degrees and stack basis arrays as described in pipeline §20. The cost is
  owning the numerics and proving them with recursive Cox-de Boor oracles,
  SciPy fixtures and property tests.
- No runtime B-spline dependency is added to the product workspace. The
  spike experiment remains standalone and dev-only under
  `experiments/p1-11-bspline-spike/`.
- `serde_json` is added to `tpms-fit` as a dev-dependency only, to load the
  committed SciPy fixture in tests; it is not a library dependency.
- Implemented in P1-11: `crates/tpms-fit/src/bspline.rs` provides A1-A4 with
  const-generic degrees, typed errors and zero hot-path allocation; tests in
  `crates/tpms-fit/tests/bspline.rs` pass against recursive/de Boor oracles,
  blossom polynomial reproduction and the committed SciPy fixture; dossiers
  A1-A4 in `docs/algorithms/` are marked `implemented` with benchmark Results.
  Consumed artifacts: `tools/oracle/gen_bspline_fixtures.py` and
  `crates/tpms-fit/tests/fixtures/bspline_scipy.json` (25 cases, SciPy 1.18.1,
  seed 20261214).

## Alternatives rejected

- **`curvo` 0.4.0 as the product core.** Passes C1, C2 and C4, and validates
  more input than `truck` (finite/monotone knots, finite positive-weight
  control points), but has no surface fitter or banded solver; pulls in 69
  packages and a `50.50 s` clean build; derivative evaluation allocates
  nested `Vec`s plus its output `Vec`; construction returns `anyhow::Error`
  and `point_at` contains an internal `unwrap`. It still needs the same
  in-project fitter and typed wrapper while adding dependency, build and
  allocation cost.
- **`truck-geometry` 0.5.0 as the product core.** Passes C1, C2 and C4, but
  has no surface fitter or banded solver; pulls in 27 packages and a
  `20.10 s` clean build; `subs`, `uder` and `vder` allocate basis `Vec`s per
  call through a panicking wrapper; `BSplineSurface::new` panics; `try_new`
  returns a typed error but does not validate knot monotonicity or
  finiteness, and degree is inferred from vector lengths. It needs an
  in-project typed validation wrapper and fitter as well.
- **External crate behind a custom fitter.** Rejected because it retains
  the dependency, build-time, allocation and wrapper costs while the custom
  prototype already shows better hot-path speed and typed-error control with
  zero added packages.
- **de Boor point recursion as the production core.** Rejected in the A4
  dossier: similar asymptotic cost for points, no reusable basis for
  derivatives or grid batching, and kept as an independent test oracle.
