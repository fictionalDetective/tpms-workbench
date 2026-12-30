# P2-02 - `.tpms` v1 project format and shared engine export pipeline

Guide: 19 v0.1 gate (project reopens identical parameters); 20 product-scope
contracts; 29.8 project and autosave; 37 U-27; 41.4 project file
Depends on: P1-25, P2-01, P2-00 (for the true-thickness mode only)
Decisions: [D-039](../decisions/D-039-export-exchange-layer.md) (accepted
2026-12-30), [D-009](../decisions/D-009-export-and-project.md), D-034
**Status: in progress (started 2026-12-30)**

## Goal

Implement the guide 41.4 `.tpms` RON v1 project schema in `tpms-engine` with
explicit versioning, ordered `migrate_vN_to_vN+1` hooks, read-only handling of
newer files, preservation of unknown optional fields, a committed golden v1
file and atomic file writes, and add the shared physical-cell export pipeline
that the application calls for STEP, STL, CSV and project archive output.

`tpms-engine` adds the already-locked workspace crates `serde` and `ron` only;
`tpms-cli` stays zero-external and `tpms-app` gains only the allow-listed
`tpms-engine` edge. No `unsafe`, no production `unwrap`/`expect`/panicking data
indexing, no lint silencing, no new external crate and no edits to
`docs/guide/*`, `rust-toolchain.toml` or `tol.rs`.

## Acceptance criteria

- The v1 structs match guide 41.4 (`version`, `mode`, `specimen`, `maps`,
  `regions`, `export`, `last_report`, `backend`) with the 20 names
  (`ModelMode`, `ThicknessMode`, `Distribution`, `ThicknessSpec`,
  `DensityTarget`, `DistributionMap`, `GradedParameter`, `Region`, `Specimen`).
- A file with `version: 1` round-trips: `load_project(save_project(p)) == p`,
  and a project saved, reloaded and saved again is byte-identical.
- Unknown optional fields survive load and save; a file with a newer version
  returns a read-only `NewerVersion` result with a clear message and is never
  rewritten; malformed RON fails with a typed error.
- The committed golden v1 fixture loads to the expected project and is the
  exact text `save_project` produces for it.
- Migration machinery calls one `migrate_vN_to_vN+1` step per version gap in
  order and refuses gaps it cannot bridge.
- The engine pipeline exports Gyroid and Schwarz P from a project to STEP
  (AP242 default, AP214 selectable), STL and CSV in one run, with typed errors
  for Schwarz D/Neovius, invalid parameters and `TrueUniform` (pending P2-00);
  measured stats and deterministic digests are returned in one report.
- Repeated runs are byte-identical for each output on one platform.

## Limits

- True uniform thickness remains gated by P2-00; only nominal field offset is
  exportable and is labelled as such.
- Gradients, heterogeneous regions and multi-cell specimens are representable
  in the v1 schema but the Phase 1 pipeline exports one uniform cell; the
  engine refuses non-representable pipeline requests typed rather than ignoring
  them.
- Schwarz D and Neovius remain geometry-blocked/unsupported in the pipeline.
