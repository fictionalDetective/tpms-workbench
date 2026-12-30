# P2-01 - B-rep tessellation, binary STL and versioned CSV writers

Guide: 19 v0.1 gate; 20 crate API contracts (`write_stl`, `write_csv`);
29.7 export dialog; 37 U-26; 41.4 STL tolerance
Depends on: P1-17, P1-18, P1-19/P1-20, P1-25
Decisions: [D-039](../decisions/D-039-export-exchange-layer.md) (accepted
2026-12-30), [D-009](../decisions/D-009-export-and-project.md)
**Status: in progress (started 2026-12-30)**

## Goal

Deliver the D-009 STL and CSV writers and the tessellator behind them:
`tpms-brep` turns a validated B-rep into watertight, outward-oriented shell
meshes at a user-visible chordal tolerance; `tpms-step` writes binary STL in
millimetres from that tessellation and deterministic versioned CSV records; and
`tpms-cli` exposes both from its existing physical-cell pipeline without
gaining an external dependency.

This task does not change the STEP writer, the B-rep data model, the existing
CLI STEP output or report fields for STEP-only runs. No `unsafe`, no production
`unwrap`/`expect`/panicking data indexing, no lint silencing, no new external
dependency, and no edits to `docs/guide/*`, `rust-toolchain.toml` or `tol.rs`.

## Acceptance criteria

- `tessellate_brep` validates the B-rep, selects one global power-of-two edge
  subdivision count (2..256) from sampled chordal deviation, reuses each edge
  sample across its faces, triangulates planar caps with inner loops, and
  returns one `ShellMesh` per shell that is checked watertight (every directed
  half-edge once, its reverse once) and outward (positive signed volume).
- Invalid tolerance, failed B-rep validation, unmet tolerance at 256 segments,
  non-mappable loops, untriangulable caps, degenerate triangles and
  non-watertight shells fail with typed `TessError` values.
- Real gyroid and Schwarz P sheet cells tessellate to watertight shells whose
  signed volume agrees with the FreeCAD volume within the 1 percent volume
  gate and whose repeated runs are bit-identical.
- `write_stl` emits 84 + 50  n bytes with a deterministic 80-byte header, a
  little-endian `u32` triangle count, per-facet `f32` normal and vertices, zero
  attribute words and millimetre coordinates; its error cases are typed.
- `write_csv` emits `version,section,scope,metric,value,unit,note` with
  `version = 1`, section filtering in canonical order, fixed `%.9f` numbers,
  RFC 4180 text quoting and a golden file; non-finite numbers and empty fields
  fail typed.
- `tpms-cli --stl <path>` and `--csv <path>` write from the same validated
  B-rep as `--step`, atomically with it, and the report records each requested
  output's size, SHA-256 and tessellation statistics without changing
  STEP-only report output.

## Limits

- Tessellation is sampled chordal deviation, not a proof of a strict
  Hausdorff bound between the B-rep and the mesh.
- STL carries no unit metadata; millimetres are the documented convention.
- Per-cell and per-region CSV rows are part of the record model but the Phase 1
  pipeline exports one uniform cell per run.
- Schwarz D stays blocked at the inherited split limitation.
