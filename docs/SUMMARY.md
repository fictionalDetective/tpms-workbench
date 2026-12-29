# Summary

[Introduction](README.md)

# Project

- [Progress](PROGRESS.md)
- [Purpose, scope and traceability](purpose.md)
- [Decision records](decisions/index.md)
  - [D-001: Rust-first language policy](decisions/D-001-rust-first.md)
  - [D-002: Licence and dependency policy](decisions/D-002-license-policy.md)
  - [D-003: Direct-from-field tracing](decisions/D-003-direct-field-tracing.md)
  - [D-004: Patch layout strategy](decisions/D-004-patch-layout.md)
  - [D-005: Explicit multiplication in formula source](decisions/D-005-explicit-multiplication.md)
  - [D-006: Relative density is a target input](decisions/D-006-relative-density-target.md)
  - [D-007: Explicit modelling environments](decisions/D-007-modelling-environments.md)
  - [D-008: Multi-body STEP assembly](decisions/D-008-multi-body-assembly.md)
  - [D-009: STL, CSV and project archive](decisions/D-009-export-and-project.md)
  - [D-010: Gradient scope](decisions/D-010-gradient-scope.md)
  - [D-011: True uniform thickness](decisions/D-011-true-thickness.md)
  - [D-012: Presets stay in phase coordinates](decisions/D-012-presets-phase-coordinates.md)
  - [D-013: Expression printer round-trips grammar trees](decisions/D-013-expression-printer-round-trip.md)
  - [D-014: Parser and printer fuzzing use a dependency-free seeded harness](decisions/D-014-fuzz-harness.md)
  - [D-015: Newton projection uses a minimal field view and typed failure modes](decisions/D-015-newton-projection.md)
  - [D-016: Planar section tracing uses phase coordinates, adaptive steps and typed failures](decisions/D-016-planar-section-tracing.md)
  - [D-017: Periodic cut-plane layout uses traced vertex germs and rotation-system faces](decisions/D-017-layout-builder.md)
  - [D-018: N-gon faces split into quads through projected centres and shared interior curves](decisions/D-018-ngon-split.md)
  - [D-019: Layout validator checks closed simple-face topology and per-component Euler characteristic](decisions/D-019-layout-validator.md)
  - [D-020: B-spline core choice - custom implementation versus curvo or truck-geometry](decisions/D-020-bspline-core.md)
  - [D-021: Curve-fit contract, control-point refinement and conditioning policy](decisions/D-021-curve-fit-contract.md)
  - [D-022: Coons-Newton patch sampling uses arc-length boundary samples, interior projection and signed-area fold rejection](decisions/D-022-coons-newton-sampling.md)
  - [D-023: Fixed-boundary surface fit contract and separable solve](decisions/D-023-fixed-boundary-surface-fit.md)
  - [D-024: Fit-error estimator and control-point refinement with a budget](decisions/D-024-fit-error-estimator-and-refinement.md)
  - [D-025: Slow reference error checker and estimator agreement margin](decisions/D-025-slow-reference-error-checker.md)
  - [D-026: B-rep data structures, skin assembly and topology checks](decisions/D-026-brep-topology-and-skin-assembly.md)
  - [D-027: Planar cap faces, box-edge segments and closed sheet cells](decisions/D-027-planar-caps-and-closed-sheet-cells.md)
  - [D-028: STEP writer core, real-number formatting and self-check](decisions/D-028-step-writer-core.md)
  - [D-029: STEP B-rep geometry/topology entities, units context and product structure](decisions/D-029-step-brep-entities-and-product-structure.md)
  - [D-030: insta snapshots and the STEP export determinism gate](decisions/D-030-insta-snapshots-and-determinism-gate.md)
  - [D-031: FreeCAD 26.3 validation script and CI job](decisions/D-031-freecad-validation-ci-job.md)
  - [D-032: Numerical volume check for real sheet cells](decisions/D-032-numerical-volume-check.md)
  - [D-033: Interop matrix baseline and gyroid multi-body finding](decisions/D-033-interop-matrix-baseline.md)
  - [D-034: `tpms-cli` pipeline, physical cell mapping and statistics report](decisions/D-034-tpms-cli-and-physical-cell-export.md)
  - [D-035: Raymarched implicit preview via an egui-wgpu callback](decisions/D-035-raymarch-preview.md)
  - [D-036: Criterion benchmarks, stored baselines and the nightly regression policy](decisions/D-036-benchmarks-and-performance-baselines.md)
- [Interop matrix](interop-matrix.md)
- [Performance baselines](performance.md)

# Task records

- [P0-03 - Toolchain and formatting config](tasks/P0-03.md)
- [P0-04 - License, advisory and source gate](tasks/P0-04.md)
- [P0-05 - ADR-001, ADR-002, ADR-003](tasks/P0-05.md)
- [P0-06 - Workspace scaffold (12 crates)](tasks/P0-06.md)
- [P0-07 - xtask gate](tasks/P0-07.md)
- [P0-08 - GitHub Actions CI](tasks/P0-08.md)
- [P0-09 - SPDX header checker](tasks/P0-09.md)
- [P0-10 - Dependency-direction test](tasks/P0-10.md)
- [P0-11 - Application shell](tasks/P0-11.md)
- [P0-12 - Dock layout](tasks/P0-12.md)
- [P0-13 - Theme: design tokens and fonts](tasks/P0-13.md)
- [P0-14 - Windows manifest, icon, version resource](tasks/P0-14.md)
- [P0-15 - Static CRT](tasks/P0-15.md)
- [P0-16 - wgpu adapter selection and `--cpu-only`](tasks/P0-16.md)
- [P0-17 - Diagnostics panel](tasks/P0-17.md)
- [P0-18 - Logging, panic hook and minidump writer](tasks/P0-18.md)
- [P0-19 - Settings persistence](tasks/P0-19.md)
- [P0-20 - WiX v7 installer](tasks/P0-20.md)
- [P0-21 - dist command and SHA-256 checksum files](tasks/P0-21.md)
- [P0-22 - Clean-machine lifecycle test and `--smoke-test`](tasks/P0-22.md)
- [P0-23 - Upgrade and downgrade test](tasks/P0-23.md)
- [P0-24 - mdBook skeleton, deployed to GitHub Pages](tasks/P0-24.md)
- [P1-00 - Layout experiment](tasks/P1-00.md)
- [P1-01 - Expression arena, hash-consing, evaluators](tasks/P1-01.md)
- [P1-02 - Symbolic gradient and simplifier](tasks/P1-02.md)
- [P1-03 - Formula parser with source spans and readable errors](tasks/P1-03.md)
- [P1-04 - Presets, reference-value tests and periodicity tests](tasks/P1-04.md)
- [P1-05 - Fuzz targets for the parser and the expression printer](tasks/P1-05.md)
- [P1-06 - Newton point projection with explicit failure modes](tasks/P1-06.md)
- [P1-07 - Planar section curve tracer](tasks/P1-07.md)
- [P1-08 - Layout builder: sub-box classification, vertices and edges](tasks/P1-08.md)
- [P1-09 - n-gon splitting and interior curves](tasks/P1-09.md)
- [P1-10 - Layout validator: edge-use, Euler characteristic, orientation](tasks/P1-10.md)
- [P1-11 - B-spline core](tasks/P1-11.md)
- [P1-12 - Curve fitting with banded solve](tasks/P1-12.md)
- [P1-13 - Coons-Newton sampler with fold detection](tasks/P1-13.md)
- [P1-14 - Surface fit with fixed boundary control points (separable solve)](tasks/P1-14.md)
- [P1-15 - Error estimator and refinement loop with a control-point budget](tasks/P1-15.md)
- [P1-16 - Slow reference error checker and property tests](tasks/P1-16.md)
- [P1-17 - B-rep data structures and skin assembly with topology checks](tasks/P1-17.md)
- [P1-18 - Planar cap faces, box-edge segments and closed sheet cells](tasks/P1-18.md)
- [P1-19 - STEP writer core: numbering, number formatting, header, self-check](tasks/P1-19.md)
- [P1-20 - STEP geometry/topology entities and product structure](tasks/P1-20.md)
- [P1-21 - insta snapshots and the STEP export determinism test](tasks/P1-21.md)
- [P1-22 - FreeCAD validation script and CI job](tasks/P1-22.md)
- [P1-23 - Numerical volume check](tasks/P1-23.md)
- [P1-24 - Commercial CAD import matrix](tasks/P1-24.md)
- [P1-25 - `tpms-cli`: formula in, STEP and statistics report out](tasks/P1-25.md)
- [P1-26 - Minimal wgpu window with raymarched implicit preview](tasks/P1-26.md)
- [P1-27 - `criterion` benchmarks for projection, tracing and fitting](tasks/P1-27.md)
- [P2-00 - Uniform-thickness feasibility spike (planned)](tasks/P2-00-uniform-thickness-spike.md)

# Algorithm dossiers

- [Algorithm dossier template](algorithms/TEMPLATE.md)
- [A1 - Knot span search (FindSpan)](algorithms/a1-find-span.md)
- [A2 - Basis function values (BasisFuns)](algorithms/a2-basisfuns.md)
- [A3 - Basis function derivatives (DersBasisFuns)](algorithms/a3-dersbasisfuns.md)
- [A4 - Point evaluation on a curve or surface](algorithms/a4-evaluate.md)
- [A7 - Curve parameterisation (chord length and centripetal)](algorithms/a7-parameterize.md)
- [A8 - Least-squares knot placement (Schoenberg-Whitney)](algorithms/a8-knot-placement.md)
- [A9 - Least-squares curve fit with banded Cholesky](algorithms/a9-lsq-cholesky.md)
- [A10 - Conditioning guard for banded Cholesky](algorithms/a10-conditioning-guard.md)
- [A11 - Fixed-boundary surface fit with separable banded solve](algorithms/a11-fixed-boundary-surface-fit.md)
- [A12 - Boehm single-knot insertion for shared-edge refinement](algorithms/a12-boehm-knot-insertion.md)
- [A13 - Fixed-knot curve fit for shared edges](algorithms/a13-fixed-knot-curve-fit.md)
- [N3 - Coons patch plus Newton sampling and fold check](algorithms/n3-coons-newton-sampling.md)
- [N5 - Fit-error estimator and bounded refinement loop](algorithms/n5-fit-error-estimator-and-refinement.md)
- [N7 - STEP real-number formatter and reference self-check](algorithms/n7-step-real-number-and-self-check.md)
- [N8 - STEP B-rep entity graph emission and complex/typed self-check extension](algorithms/n8-step-brep-entity-graph.md)

# Reports

- [P1-00 - Layout experiment: section curves, n-gon split, Coons-Newton patches](reports/P1-00-layout-experiment.md)
- [P1-11 - B-spline core feasibility spike](reports/P1-11-bspline-core-spike.md)

# Development guide

- [Guide index](guide/INDEX.md)
- [Preface](guide/00-preface.md)

# Part 1: Orientation and plan

- [1. How to use this guide](guide/01-how-to-use-this-guide.md)
- [2. Your first 10 days, as a checklist](guide/02-your-first-10-days-as-a-checklist.md)
- [3. Effort and calendar](guide/03-effort-and-calendar.md)
- [4. Risk register](guide/04-risk-register.md)
- [5. Decision log](guide/05-decision-log.md)
- [6. Conventions used in the task tables](guide/06-conventions-used-in-the-task-tables.md)

# Part 2: Project setup and working agreements

- [7. First day: machine setup](guide/07-first-day-machine-setup.md)
- [8. Rust version and dependency policy](guide/08-rust-version-and-dependency-policy.md)
- [9. Repository and legal foundation](guide/09-repository-and-legal-foundation.md)
- [10. Workspace scaffolding](guide/10-workspace-scaffolding.md)
- [11. Continuous integration](guide/11-continuous-integration.md)
- [12. Working agreements](guide/12-working-agreements.md)
- [13. Working process and onboarding](guide/13-working-process-and-onboarding.md)

# Part 3: Phase 0 - foundation and installer

- [14. Phase 0 overview: the empty shell and installer](guide/14-phase-0-overview-the-empty-shell-and-installer.md)
- [15. Phase 0 in detail: foundation](guide/15-phase-0-in-detail-foundation-about-22-developer-days.md)
- [16. Releases, signing and distribution](guide/16-releases-signing-and-distribution-set-up-early-refine-later.md)

# Part 4: Phase 1 - geometry spike

- [17. Phase 1 overview: the geometry spike](guide/17-phase-1-overview-the-geometry-spike.md)
- [18. Phase 1 in detail: the geometry spike](guide/18-phase-1-in-detail-the-geometry-spike-about-61-developer-days.md)

# Part 5: Phase 2 - workbench MVP (v0.1)

- [19. Phase 2 overview: the workbench MVP](guide/19-phase-2-overview-the-workbench-mvp-v0-1.md)
- [20. Crate API contracts and engineering policies](guide/20-crate-api-contracts-and-engineering-policies.md)
- [21. Engine: job model, caching, cancellation](guide/21-engine-job-model-caching-cancellation.md)
- [22. GPU design](guide/22-gpu-design.md)
- [23. Compute mode selection: CPU only, local GPU, or cloud](guide/23-compute-mode-selection-cpu-only-local-gpu-or-cloud.md)
- [24. Performance budgets](guide/24-performance-budgets.md)

# Part 6: Phase 2 - UI and UX design

- [25. Design goals and principles](guide/25-design-goals-and-principles.md)
- [26. Users and core workflows](guide/26-users-and-core-workflows.md)
- [27. Main window layout](guide/27-main-window-layout.md)
- [28. Workspaces](guide/28-workspaces.md)
- [29. Panel specifications](guide/29-panel-specifications.md)
- [30. Interaction design](guide/30-interaction-design.md)
- [31. Visual design system](guide/31-visual-design-system.md)
- [32. Accessibility, localisation, and display](guide/32-accessibility-localisation-and-display.md)
- [33. States, feedback, and first-run experience](guide/33-states-feedback-and-first-run-experience.md)
- [34. Plugin UI](guide/34-plugin-ui.md)
- [35. UI architecture in egui](guide/35-ui-architecture-in-egui.md)
- [36. Hi-fi mock-ups before building](guide/36-hi-fi-mock-ups-before-building.md)
- [37. UI task breakdown](guide/37-ui-task-breakdown.md)
- [38. Usability validation](guide/38-usability-validation.md)
- [39. Open UI decisions](guide/39-open-ui-decisions.md)

# Part 7: Phases 3 to 6 - plugins, remote compute, scripting, simulation

- [40. Phase 3: the plugin platform (v0.2)](guide/40-phase-3-the-plugin-platform-v0-2.md)
- [41. Wire protocol, plugin manifest, WIT, and project file](guide/41-wire-protocol-plugin-manifest-wit-and-project-file.md)
- [42. Phase 4: remote compute (v0.3)](guide/42-phase-4-remote-compute-v0-3.md)
- [43. Phase 5: WASM and scripting (v0.4)](guide/43-phase-5-wasm-and-scripting-v0-4.md)
- [44. Phase 6: simulation depth (v0.5 and beyond)](guide/44-phase-6-simulation-depth-v0-5-and-beyond.md)

# Part 8: Testing, release and reference

- [45. Testing strategy](guide/45-testing-strategy-applies-to-every-phase.md)
- [46. Quality gates and release checklist](guide/46-quality-gates-and-release-checklist.md)
- [47. Glossary](guide/47-glossary.md)
