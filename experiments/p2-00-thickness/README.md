# P2-00 true-thickness spike prototype (throwaway)

Standalone prototype for the P2-00 uniform-thickness feasibility spike
(`docs/tasks/P2-00-uniform-thickness-spike.md`). It is **not** part of the cargo
workspace, is not shipped, and depends only on path dependencies to workspace
crates (`tpms-field`, `tpms-trace`, `tpms-fit`, `tpms-brep`, `tpms-step`); no
crate is added to `Cargo.lock` or to `tpms-cli`. The decision and evidence are
in `docs/reports/P2-00-thickness-experiment.md` and
`docs/decisions/D-011-true-thickness.md`.

## What it builds

Both cases use the physical gyroid cell (`L = 10 mm`, level `c = 0`) and the
normalised-distance shell

- `d(p) = (f(p) - c) / ||grad f(p)||`, `|d(p)| <= t(p)/2`;
- traced implicit field `g(p) = (f(p) - c)^2 - (t(p)/2)^2 * ||grad f(p)||^2 <= 0`.

| Candidate | Implementation | Status |
| --- | --- | --- |
| 1 - normalised-distance shell | Exact field `g <= 0`; constant case traced directly. Linear case continues the constant-thickness topology and moves the control nets directly (`--direct`) | Compared as an independent exact-field probe (`compare.py`) and as the direct B-rep continuation (`--direct`); kept as the accepted fallback reference, and the linear direct B-rep is measured in the verification transcript |
| 2 - normal-projected offset sampling + B-spline fit + trim | Not built as a standalone B-rep: the offset of a polynomial B-spline is not polynomial and a trimming/Boolean kernel is out of scope (no new dependency) | Rejected before full B-rep build; its sampling step is retained inside candidate 3 |
| 3 - hybrid (accepted for the spike) | Field-seeded normal-projected offset sampling refitted on the existing skin patches (fixed boundary curves, fixed knots, edge curves constrained to cap planes, 17 x 17 interior samples), with the field kept for preview/measurement | Default prototype mode; used for both reported cases |

The linear `t(x) = 0.2 + 0.02 x mm` target is not cell-periodic, so the periodic
layout builder cannot trace it directly. The prototype traces the constant
shell and continues that closed topology under `morph.rs`; the const case uses
the field shell directly and is only refitted.

## Seeded inputs

`seeds.json` records the inputs fixed in the task card before the run:
gyroid, `L = 10 mm`, fit tolerance `0.01 mm`; const `t = 0.30 mm`; linear
`t(x) = 0.20 + 0.02 x mm`; thickness tolerance `max(0.02 mm, 2 % of target)`;
STL chordal tolerance `0.03 mm`; 300^3 midpoint volume grid; 1 % volume gate;
curvature seed `20270101` over 40,000 projected mid-surface samples. `verify.py`
checks these values against its own constants and fails if they drift.

## Files

| Path | Purpose |
| --- | --- |
| `src/main.rs` | Driver, seeded cases, measurement, report printing |
| `src/solid.rs`, `src/planar.rs` | Closed sheet-cell assembly adapted from the P1-18 cap/box-edge layout |
| `src/morph.rs` | Linear continuation: vertex/edge/skin morphing and candidate 3 fixed-boundary refit |
| `verify.py` | Builds, runs twice for determinism, runs the direct candidate, validates 3 STEPs in headless FreeCAD, checks both STLs edge by edge, recomputes CSV stats, integrates a 300^3 midpoint volume and samples the curvature; writes `verify/verify.txt` |
| `compare.py` | Independent Python evaluation of candidate 1 exact field and prints the candidate comparison table (`out/verify-a/comparison.json`) |
| `report_figures.py` | Generates the report figures under `docs/reports/p2-00/` |
| `freecad_check.py` | Headless FreeCAD check helper: `isValid`/`isClosed`, per-solid checks, `check(True)`, no healing |
| `seeds.json` | Seeded inputs |
| `verify/verify.txt` | Committed verification transcript (29/29 checks) |

`out/` and `target/` are scratch and ignored.

## Run

From the repository root (PowerShell):

```powershell
$env:RUSTC_WRAPPER=''; $env:CARGO_BUILD_JOBS='3'
cargo build --release --manifest-path experiments\p2-00-thickness\Cargo.toml
.\experiments\p2-00-thickness\target\release\p2-00-thickness.exe --case all --out experiments\p2-00-thickness\out\verify-a
.\experiments\p2-00-thickness\target\release\p2-00-thickness.exe --case linear --out experiments\p2-00-thickness\out\verify-direct --direct
python experiments\p2-00-thickness\verify.py        # writes verify/verify.txt; needs Python + numpy and FreeCAD 26.3
python experiments\p2-00-thickness\compare.py       # prints comparison JSON and writes out/verify-a/comparison.json
python experiments\p2-00-thickness\report_figures.py
```

`verify.py --freecad <path>` overrides the default FreeCAD 26.3 `freecadcmd.exe`
location and `--skip-build` reuses the existing release binary. The prototype
also accepts `--stl-tol <mm>` and `--case const|linear|all`.

## Known limitations recorded by the spike

- **STL chordal tolerance.** The seeded transcript uses `0.03 mm` (26,628
  triangles, 8 segments per B-rep edge, max sampled deviation 0.0235 mm on the
  linear case). At `0.01 mm` (the production default) and `0.02 mm` the linear
  B-rep tessellates finer and contains a planar-cap sliver whose rounded `f32`
  vertices collapse, so `write_stl` rejects it with
  `STL triangle 95660 has no usable normal`. `0.025 mm` and `0.03 mm` produce
  the same valid, deterministic 26,628-triangle STL. This is recorded as a
  follow-up for the production tessellator/writer; no production code was
  changed for the spike.
- The spike covers one gyroid cell with constant and linear-in-x targets only;
  arbitrary `t(x, y, z)` maps, other families and multi-cell specimens are not
  proven admissible.
- The curvature feasibility limit is sampled (40,000 projected points, seed
  20270101), not a proof over the full surface.
- The prototype does not implement a Boolean union or a general self-intersection
  trimmer; the target sizes are checked against the sampled curvature limit
  before construction.
- Geometric validity and thickness accuracy are not a manufacturability claim.
