# D-025: Slow reference error checker and estimator agreement margin

- **Status:** accepted (maintainer approval delegated for P1-16)
- **Date:** 2026-12-23
- **Deciders:** project maintainer (delegated to the agent for P1-16)
- **Guide:** 18.5 error estimate and refinement loop; 18.8 P1-16;
  21 verification; pipeline 20 N5

## Context

P1-15 (D-024) implemented the dense-grid fit-error estimator
`abs(f(S) - level) / ||grad f(S)||` and bounded refinement loop in
`tpms-fit::refine`. N5 explicitly left two items to P1-16: an independent slow
reference checker on a few patches and deterministic property tests for the
stated invariants. The only numerical evidence recorded so far is one sphere
patch compared against a 161x161 nearest-point cloud (max gap `0.0031020490`,
mean gap `0.0014098048`, checked against a `5e-3` test bound).

The guide asks for three invariants: shared boundary control points are
bit-identical between neighbours; a fitted patch interpolates its four corners
exactly; and the error estimate is never lower than a brute-force nearest-point
distance by more than a stated margin. It names `proptest`, but the repository
rule forbids adding a dependency without explicit approval; the existing
`tpms-fit` and `tpms-field` property tests already use a dependency-free seeded
`SplitMix64` generator.

## Decision

**Keep the reference checker test-only, use a dependency-free seeded property
harness, and state the P1-16 agreement margin as `5e-3` absolute on the scale-1
plane, sphere and product-bump fixtures for both maximum and mean error, with
the one-sided invariant `reference.max_error - estimate.max_error <= 5e-3`.**

- **Test-only oracle, no production API.** `crates/tpms-engine/tests/reference_error.rs`
  owns the slow checker, the seeded generator and the property tests. No public
  `tpms-fit` API changes, no new crate or dependency, no `unsafe`, no lint
  silencing and no guide/toolchain/`tol.rs` edits. `tpms-fit` keeps only
  `tpms-trace`.
- **Seeded, reproducible randomness.** A local `SplitMix64` generator seeded
  with fixed `u64` constants drives every property loop. Each case prints its
  seed and index on failure; repeating a seed reproduces bit-identical inputs
  and results. No wall-clock or thread-dependent randomness is used.
- **Brute-force nearest-point checker.** The checker represents a level-set
  family by an analytic parametric point function over a rectangular parameter
  domain (plane `z = level`, unit sphere near `+X` via
  `(sqrt(1-y^2-z^2), y, z)`, product bump
  `(x, y, 0.5 + A sin(pi x) sin(w y))`). For a fitted-surface point it scans a
  coarse grid over that domain by brute force, then repeatedly zooms a
  bounding box around the best grid point with fixed 16x16 scans for six
  levels. This uses only point positions and squared distances, never the field
  gradient or `estimate_patch_error`, and is deliberately slow and obvious.
  The reference report evaluates the fitted surface at the same dense grid as
  the estimator via A4, takes the nearest brute-force distance at every node,
  and aggregates max/mean in the same row-major order. The checker is validated
  first against exact plane/sphere distances and on-surface zero distances.
- **Stated margin (scale-1 fixtures).** For each checked patch:
  - `|estimate.max_error - reference.max_error| <= 5e-3`
  - `|estimate.mean_error - reference.mean_error| <= 5e-3`
  - `reference.max_error - estimate.max_error <= 5e-3` (never below brute
    force by more than the margin)
  - both reports have the same sample count; worst-location ties are checked
    by the exact analytic P1-15 tests, not by noisy brute-force distances.
  The non-zero margin is required because `abs(f(S)-c)/||grad f(S)||` is a
  first-order estimate, not exact nearest-point distance; the sphere fixture
  P1-15 measured an underestimate of about `0.0031` at residual `0.08`.
- **Property coverage.** Seeded cases cover plane, sphere and product-bump
  patches against the brute-force checker; adjacent patches built from a
  common boundary curve after equal refinement steps with bit-identical shared
  controls/knots; exact corner interpolation; boundary-control copying; and
  deterministic repeats. The deterministic P1-15 regression tests remain
  unchanged.

## Consequences

- P1-16 adds tests and decision/task evidence rather than production numerics.
  If a property exposes a real estimator/fit defect, the fix is a separate
  production change with its own Results update; tests are not weakened.
- The margin is stated for the unit-scale fixtures of this spike. Larger
  residuals or scaled geometry would need a scale-aware margin or a different
  estimator, deferred with the other Phase 1 limits.
- The reference checker is not a product validator and must not be called from
  production; P1-17+ and P2-00 use the bounded estimator, not this slow oracle.
- `proptest` remains absent: the seeded harness gives deterministic reproducible
  cases without changing the dependency policy. A future task may request the
  dependency separately.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Add `proptest` as a dev-dependency | Requires explicit approval and would change `Cargo.lock`; the existing seeded `SplitMix64` pattern already covers property-style cases deterministically. |
| Reuse the field gradient/Newton solver as the reference | Not independent of the estimator's first-order gradient mechanism and would hide gradient-related bias; the brute-force point-distance scan is independent. |
| Compare only against analytic distances on a plane/sphere | Does not validate the fitted B-spline patch geometry on a non-polynomial level set (the product bump) or general nearest-point behavior. |
| Use a single dense nearest-point cloud for every case | A finite plane cloud gives poor near-surface distances unless huge; bounding-box brute-force zoom is more accurate at modest cost and remains slow and simple. |
| Put the reference checker in `tpms-fit` production code | The guide and pipeline 21 keep oracles in test code; shipping a slow brute-force checker would pollute the public API and require new dependencies/types. |
| Weaken or skip the sphere gap beyond `5e-3` | It is the observed first-order behavior and is already recorded; the margin must cover it explicitly rather than hide it. |
