# Decision records

One page per decision in `docs/decisions/D-NNN-<slug>.md`, numbered in the order the
records were merged in this repository:

- `D-001` … `D-003` are the Phase 0 ADRs of guide §9.5 (`ADR-001` … `ADR-003`).
- From Phase 1 on, a record takes the next free repository number and states its guide
  reference in the header. The guide's two series both start at 001 and therefore collide
  with the Phase 0 records: the first case is the patch layout decision, which the guide
  calls **D-001** in §5 and §18.1 but **ADR-004** in §18.8/§18.9 — here it is **D-004**.

| Record | Guide reference | Subject |
| --- | --- | --- |
| [D-001](D-001-rust-first.md) | §9.5 ADR-001 | Rust-first language policy |
| [D-002](D-002-license-policy.md) | §9.5 ADR-002 | Licence and dependency policy |
| [D-003](D-003-direct-field-tracing.md) | §9.5 ADR-003 | Direct-from-field tracing, never mesh-to-NURBS |
| [D-004](D-004-patch-layout.md) | §5 D-001 / §18 ADR-004 | Patch layout strategy: section curves, n-gon split, Coons–Newton patches (accepted 2026-12-19; finalised after the Phase 1 spike 2026-12-30, Schwarz D split revisit open) |
| [D-005](D-005-explicit-multiplication.md) | §5 D-004 / §18.3 D-004 | Formula source requires explicit `*` for multiplication |
| [D-006](D-006-relative-density-target.md) | §5 D-011 / §19 | Relative density is a target input in every mode |
| [D-007](D-007-modelling-environments.md) | §5 D-012 / §19 | Explicit Uniform, Gradient and Heterogeneous modelling environments |
| [D-008](D-008-multi-body-assembly.md) | §5 D-013 / §19 | Gradient and heterogeneous specimens export as a multi-body STEP compound |
| [D-009](D-009-export-and-project.md) | §5 D-014 / §19, §41 | STL from validated B-rep, versioned CSV, and a v1 project archive |
| [D-010](D-010-gradient-scope.md) | §5 D-015 / §19 | Gradient scope is thickness, level and target density per cell/region |
| [D-011](D-011-true-thickness.md) | §5 D-016 / §18.3 / §19 / §20 / §24 / §29 | True uniform thickness, gated by the P2-00 spike; P2-00 passed 2026-01-02 with candidate 3 hybrid, no fallback selected, production implementation assigned to P2-04 |
| [D-012](D-012-presets-phase-coordinates.md) | §17.1 / §18.2 / §18.3 | Preset builders stay in phase coordinates; cell size and level stay outside the AST |
| [D-013](D-013-expression-printer-round-trip.md) | §18.3 / §18.8 P1-04, P1-05 | Expression printer emits only grammar-round-trippable trees with typed errors |
| [D-014](D-014-fuzz-harness.md) | §18.8 P1-05 / §45 / §8 | Parser and printer fuzzing use a dependency-free seeded harness instead of `cargo-fuzz` |
| [D-015](D-015-newton-projection.md) | §18.2 / §18.4 / §18.8 P1-06 / §20 | Newton projection uses a minimal `Field` view, phase-aware options and typed failure modes |
| [D-016](D-016-planar-section-tracing.md) | §18.2 / §18.4 / §18.8 P1-07 / §20 | Planar section tracing uses phase coordinates, adaptive predictor-corrector steps and typed failures |
| [D-017](D-017-layout-builder.md) | §18.2 / §18.4 / §18.8 P1-08 / §20 | Periodic cut-plane layout uses traced vertex germs and rotation-system faces |
| [D-018](D-018-ngon-split.md) | §18.1 / §18.4 / §18.8 P1-09 / §20 | N-gon faces split into quads through projected centres and shared interior curves |
| [D-019](D-019-layout-validator.md) | §18.4 / §18.7 / §18.8 P1-10 / §20 | Layout validation checks closed simple-face topology and per-component Euler characteristic |
| [D-020](D-020-bspline-core.md) | §5 D-003 / §8 / §17.3 / §18.5 / §18.8 P1-11 / pipeline §19 | B-spline core choice: custom implementation versus `curvo` or `truck-geometry` (accepted 2026-12-22; custom core in `tpms-fit`) |
| [D-021](D-021-curve-fit-contract.md) | §17.3 / §18.2 / §18.5 / §18.8 P1-12 / §20 `tpms-fit` / pipeline §20 A7-A10 | Curve-fit contract, control-point refinement and conditioning policy (accepted 2026-12-22) |
| [D-022](D-022-coons-newton-sampling.md) | §18.1 / §18.4 / §18.8 P1-13 / §20 `tpms-trace` / pipeline §20 N3 | Coons-Newton patch sampling uses arc-length boundary samples, interior projection and signed-area fold rejection (accepted 2026-12-22) |
| [D-023](D-023-fixed-boundary-surface-fit.md) | §17.3 / §18.5 / §18.8 P1-14 / §20 `tpms-fit` / pipeline §20 A11 | Fixed-boundary surface fit contract, edge validation, separable banded solve, `FitReport` extension and typed failures (accepted 2026-12-23) |
| [D-024](D-024-fit-error-estimator-and-refinement.md) | §17.3 / §18.5 / §18.8 P1-15 / §20 `tpms-fit` / pipeline §20 N5, A12 | Fit-error estimator on a four-times-denser grid, Boehm edge refinement, control-point budget and `ToleranceNotMet` report contract (accepted 2026-12-23) |
| [D-025](D-025-slow-reference-error-checker.md) | §18.5 / §18.8 P1-16 / §21 verification / pipeline §20 N5 | Slow test-only reference error checker, seeded property harness and `5e-3` estimator agreement margin (accepted 2026-12-23) |
| [D-026](D-026-brep-topology-and-skin-assembly.md) | 17.4 / 18.6 / 18.8 P1-17 / 20 `Brep`/`Shell`/`validate_shell` / pipeline 20 A13 | B-rep entity set, canonical skin assembly, fixed-knot global same-resolution fit, explicit `same_sense`, Euclidean `validate_brep` and periodic `validate_skin_assembly` with finite boundary ledger (accepted 2026-12-23) |
| [D-027](D-027-planar-caps-and-closed-sheet-cells.md) | §18.1 / §18.6 / §18.7 / §18.8 P1-18 / §20 `Brep`/`Shell`/`validate_shell` | Planar cap faces with outer/inner loops, box-edge events and segments, sheet assembly API, planar validator checks and closed sheet-shell acceptance (accepted 2026-12-25) |
| [D-028](D-028-step-writer-core.md) | §18.6 / §18.7 / §18.8 P1-19 / §20 `Brep`/`Shell` self-check / pipeline §20 N7 | Dependency-free STEP writer core: schema parameter, deterministic header, single-counter entity emission, always-decimal real formatter, text escaping, typed errors and built-in syntax/reference self-check (accepted 2026-12-26) |
| [D-029](D-029-step-brep-entities-and-product-structure.md) | §18.6 / §18.7 / §18.8 P1-20 / §20 `write_step` / pipeline §20 STEP rules | STEP AP242/AP214 B-rep geometry/topology entity graph, explicit orientation, millimetre/radian/uncertainty geometric context, product structure, complex-instance/typed-value self-check extension and synthetic curved-solid FreeCAD acceptance (accepted 2026-12-26) |
| [D-030](D-030-insta-snapshots-and-determinism-gate.md) | §18.6 / §18.8 P1-21 / pipeline §18 snapshot and determinism conventions | Dev-only `insta` snapshots of full AP242/AP214 synthetic curved-solid exports, independent-fixture byte-determinism test and `INSTA_UPDATE=no` in the xtask test stage (accepted 2026-12-27) |
| [D-031](D-031-freecad-validation-ci-job.md) | §18.7 / §18.8 P1-22 / §20 STEP rules / pipeline §18 CAD validation conventions | Pinned FreeCAD 26.3 headless job on Ubuntu 24.04 validating current AP242/AP214 synthetic curved-solid exports, with a fail-closed validator that rejects invalid solids (accepted 2026-12-27) |
| [D-032](D-032-numerical-volume-check.md) | §18.7 item 3 / §18.8 P1-23 / §18.9 exit criterion 3 | Real gyroid and Schwarz P sheet fixtures from the current pipeline; independent 300^3 midpoint volume from the preset formula compared with summed FreeCAD solid volumes at 1 percent tolerance (accepted 2026-12-27) |
| [D-033](D-033-interop-matrix-baseline.md) | §18.7 manual checks / §18.8 P1-24 / §18.9 exit criteria 2 and 6 | Commercial-CAD interop matrix baseline: same AP242/AP214/gyroid/Schwarz P files in SOLIDWORKS 2021 SP5.1 and FreeCAD 26.3.0 with Import Diagnostics, volumes and Boolean block cuts; gyroid opens as three solids and exit criterion 2 stays open for it (accepted 2026-12-28) |
| [D-034](D-034-tpms-cli-and-physical-cell-export.md) | §17.5 / §18.2 / §18.8 P1-25 / §18.9 exit criteria 1, 4 and 5 | Zero-external-dependency `tpms-cli` for formula/preset in and deterministic physical-cell STEP plus `tpms-cli-report/1` statistics out; phase-to-millimetre substitution and tolerance scaling, approximate fitted-skin thickness, honest solid-body count, optional physical-cell FreeCAD volume check and CI coverage (accepted 2026-12-28) |
| [D-035](D-035-raymarch-preview.md) | §22 / §18.8 P1-26 | Raymarched implicit preview in `tpms-render` as one egui-wgpu callback on locked `eframe`/`pollster`: 64-byte uniform-only parameter updates, cell-local phase coordinates, conservative gradient-bound steps, analytic normals, step-count debug view and four preset formulas (accepted 2026-12-29) |
| [D-036](D-036-benchmarks-and-performance-baselines.md) | §24 / §18.8 P1-27 / §8 | Dev-only pinned `criterion` 0.8.2 benchmarks for projection, tracing and fitting; stored JSON baselines (`tpms-bench-baseline/1`) and `docs/performance.md`; nightly `ubuntu-24.04` workflow with a 10 percent mean-wall-time regression check that opens or updates an issue (accepted 2026-12-29) |
| [D-037](D-037-phase-1-outcome-and-phase-2-scope.md) | §17 / §18.8 P1-28 / §18.9 / §19 / §24 | Phase 1 outcome: exit criteria 1, 3, 4 and 6 met; criterion 2 (single-solid gyroid) and criterion 5 (Schwarz D) open as Phase 2 carry-overs; guide §19 v0.1 scope confirmed with fixed-runner, P2-00-first and effort-trigger adjustments (accepted 2026-12-30) |
| [D-038](D-038-step-schema-ap242-default.md) | §5 D-006 / §18.6 / §18.8 P1-20, P1-24, P1-28 | STEP schema choice from the interop matrix: AP242 remains the default and AP214 stays selectable (`StepOptions.schema`, CLI `--schema ap214`), since both behaved identically in SOLIDWORKS 2021 SP5.1 and FreeCAD 26.3.0 (accepted 2026-12-30) |
| [D-039](D-039-export-exchange-layer.md) | §19 / §20 / §29.7 / §29.8 / §37 U-12, U-26, U-27 / §41.4 | Export exchange layer: tessellation in `tpms-brep` (watertight shells at a chordal tolerance), binary STL and versioned CSV in `tpms-step`, `.tpms` RON v1 project and shared physical-cell export pipeline in `tpms-engine` (workspace `serde`/`ron`), CLI `--stl`/`--csv` with zero external deps, app export dialog and project session; `TrueUniform` refused until P2-00 (accepted 2026-12-30) |

Note on the directory: guide §5 puts decision records in `docs/decisions/D-NNN.md`, while
§9.5 says "create `docs/adr/`". One location is kept - `docs/decisions/` - with §5's
naming and the guide's ADR labels recorded in each header and in the table above.

## Template

```markdown
# D-NNN: Title

- **Status:** proposed | accepted | superseded by D-MMM
- **Date:** YYYY-MM-DD
- **Deciders:** names

## Context

What forces the decision. Two or three paragraphs, no more.

## Decision

One sentence, then what it implies in practice.

## Consequences

What becomes easy, what becomes impossible, what we now have to maintain.

## Alternatives rejected

Each alternative and the specific reason it lost.
```

## Rules

- A record is written **before** the code that depends on it, not after.
- Superseding a record means writing a new one that says what changed. Do not edit
  history.
- If a pull request changes a public API, a file format, a numeric tolerance or the
  dependency policy, it needs a record. See `GOVERNANCE.md`.
