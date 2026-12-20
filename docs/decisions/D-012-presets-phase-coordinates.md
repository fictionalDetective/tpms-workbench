# D-012: Preset builders stay in phase coordinates

- **Status:** accepted
- **Date:** 2026-12-20
- **Deciders:** project maintainer (delegated to the agent for P1-04)
- **Guide:** §17.1 step 4 (presets with cell size and level constant `c`);
  §18.2 units (`X = 2*pi*x/L`, cell size `L` in millimetres); §18.3 preset
  formulas and tests; §18.8 P1-04; §20 `Field` / `Params` contract sketch

## Context

Guide §17.1 asks for Schwarz P, Schwarz D, Gyroid and Neovius presets "with a cell
size parameter and a level constant `c`", while §18.2 says the field is evaluated in
phase coordinates `X = 2*pi*x/L` and §18.3 defines the four nodal approximations in
those phase coordinates with level set `f(X, Y, Z) = c`. P1-04 is a one-day task
whose acceptance is that all four presets are verified against a trusted reference;
P1-02 already proved the gradient machinery against private local preset builders.

There is no `Field` / `Params` aggregate in `tpms-field` yet. The §20 sketch mentions
`Field::preset(p, params)`, `to_wgsl` and a blake3 `content_hash`; none of those
dependencies or wrappers exist in Phase 1, and the product scope decisions for
thickness, density, modes and exports are Phase 2 contracts.

## Decision

**Expose the four presets as phase-coordinate `Arena` builders, and keep cell size
`L` and level constant `c` outside the expression AST.**

- `Preset::{Gyroid, SchwarzP, SchwarzD, Neovius}` with `Preset::ALL`, `name()`,
  `formula()` (canonical parser source with explicit `*`) and
  `build(&mut Arena) -> ExprId`.
- `build` interns the §18.3 nodal approximation in phase variables `x`, `y`, `z`.
  One preset therefore has one canonical hash-consed root regardless of cell size
  or level.
- The caller maps world points to phase coordinates (`X = 2*pi*x/L`), evaluates the
  field, and compares against the level `c` (as `SurfaceSpec { field, level, tol }`
  in §20 will). Those parameters stay out of the preset expression until a later
  `Field` / `Params` task owns them.

## Consequences

- The same root serves every cell size and both signs of a level shell (`c + t`,
  `c - t`), and preset roots can be compared, cached and hash-consed directly.
- Trusted-reference, gradient and `2*pi` periodicity tests run in the phase
  coordinates the formulas are defined in, with no unit conversion in the test
  fixtures.
- Preset formulas in the arena are identical to parsing `Preset::formula()`, so the
  parser, printer and preset builders share one canonical tree and one node count.
- Until a `Field` / `Params` wrapper lands, callers must apply the `2*pi/L` scale
  and the level offset themselves; the UI cannot yet pick a cell size or level from
  a preset API alone.
- Adding `Field::preset`, `content_hash` or `to_wgsl` later is an additive wrapper
  decision and does not change these preset roots.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Bake cell size `L` and level `c` into the expression | Every slider value would create a different hash-consed root, duplicate trivial constants across the arena, and make phase-coordinate reference and `2*pi` periodicity tests depend on arbitrary `L` and `c` |
| Add the full §20 `Field` / `Params` aggregate in P1-04 | Pulls `content_hash` (new hash dependency), WGSL emission and parameter ownership into a one-day preset task, ahead of their Phase 2 contracts and without approved dependencies |
| Keep preset builders private to tests | Leaves P1-04 acceptance unverifiable through the public API and leaves P1-06 projection with no public presets to trace |
| Store separate world-coordinate presets alongside phase-coordinate ones | Two roots per family invite drift between the formula, the printer and the gradient tests; scaling at the caller is one multiplication |
