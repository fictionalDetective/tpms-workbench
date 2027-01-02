# Purpose, scope and traceability

This page is the product contract for v0.1. It maps the stated purpose of TPMS
Workbench to guide sections, planned tasks and acceptance evidence, so a green gate
cannot hide a missing user capability.

## Purpose

TPMS Workbench is a standalone computational geometry application for designing,
generating, visualising and exporting triply periodic minimal surface (TPMS) lattice
structures for research, engineering and teaching. It provides three primary modelling
environments:

- **Uniform TPMS** - one family, consistent unit-cell dimensions, target physical wall
  thickness and target relative density.
- **Gradient TPMS** - spatial variation of target wall thickness, level and relative
  density through configurable distribution functions.
- **Heterogeneous TPMS** - different lattice families combined in one specimen through
  region-specific assignment.

Users configure specimen dimensions, surface family, cell distribution, target wall
thickness, target relative density and fitting tolerance. A viewport previews the field
before CAD generation. After generation, users inspect measurements, validation results
and model properties, then export STEP, STL, CSV and a `.tpms` project archive.

The software architecture in the source description (Electron, Python, OpenCASCADE) is
**not** adopted. This repository builds the same purpose as a native Rust/wgpu/egui
application, as recorded in the Phase 0 and Phase 1 decisions.

## v0.1 release scope

P2-00 is complete. Phase 2 task IDs P2-00..P2-03 (spike, tessellation/STL/CSV,
`.tpms`/pipeline, app export UI) and P2-04 (true-thickness offset-shell
productionisation, written from the P2-00 result) are real cards in [`docs/tasks`](tasks/);
the remaining task IDs in the table are provisional planning placeholders until the
rest of the Phase 2 task table is written from this matrix.

| ID | Capability | v0.1 requirement | Guide | Planned tasks |
| --- | --- | --- | --- | --- |
| P-01 | Uniform mode | One family, constant cell size, target thickness and target density; cell-instanced B-rep | §19, §29 | P2-01, P2-02, P2-04 |
| P-02 | Gradient mode | Distribution functions over target thickness, level and target density per cell/region | §19, §29 | P2-03, P2-04 |
| P-03 | Heterogeneous mode | Region grid with per-region family and parameters; validated multi-body STEP compound | §19, §29 | P2-04 |
| P-04 | Specimen configuration | Shape, size, family, cell counts/distribution, thickness, density, fit tolerance | §29 | P2-01 |
| P-05 | Interactive preview | Live, mesh and fitted tiers before CAD generation | §19, §22 | existing Phase 1/2 work |
| P-06 | Inspect and validate | Density target/achieved, thickness min/mean/max, fit error, topology checklist, model properties | §25, §29 | P2-02, P2-04, P2-07 |
| P-07 | STEP export | Valid B-rep solid or compound; deterministic writer | §18, §20 | P1-19...P1-25, P2-04 |
| P-08 | STL export | Watertight binary STL tessellated from validated B-rep at a stated tolerance | §29 | P2-06 |
| P-09 | CSV export | Versioned metrics, validation, parameter and thickness records | §29, §41 | P2-06 |
| P-10 | Project archive | `.tpms` v1 save/load with migrations, autosave and recovery | §19, §41 | P2-06 |
| P-11 | True uniform thickness | Physical thickness within tolerance in all modes, including `t(x)` | §19, §29 | P2-00 (passed), P2-04 |
| P-12 | Target relative density | Calibrated thickness/level per cell/region, achieved value reported | §19, §24 | P2-02 |

### Must, should, later

**Must ship in v0.1:** P-01 through P-12, except items explicitly gated by P2-00.

**Should ship if P2-00 passes without consuming the buffer:** blended transitions
between heterogeneous regions, cell-size grading, optional node graph.

**Later:** material-property simulation and homogenisation (Phase 6), remote compute
(Phase 4), plugins (Phase 3), scripting (Phase 5), imported specimen shapes, and
single fused solids for heterogeneous specimens.

## Assembly and export rules

- **Uniform** specimens may share one fitted cell definition and instance it across the
  domain.
- **Gradient and heterogeneous** specimens are assembled as validated per-cell or
  per-region solids in a STEP compound/assembly. Interface caps are kept. No Boolean
  union is required in v0.1.
- STL may contain multiple watertight shells; each shell is validated before writing.
- A single fused STEP solid for gradient/heterogeneous specimens is out of scope until
  a continuous-field or Boolean strategy is chosen and tested.

## Thickness gate (P2-00)

True uniform thickness is the highest-risk v0.1 item. It was gated by a 5-10 day
experiment with criteria written before the run, and **P2-00 passed all criteria on
2026-01-02** ([report](reports/P2-00-thickness-experiment.md),
[D-011](decisions/D-011-true-thickness.md)):

- gyroid cell `L = 10 mm`, constant `t = 0.30 mm` and linear
  `t(x) = 0.20 + 0.02 x mm`, tolerance `max(0.02 mm, 2 % of target)`: max absolute
  wall error `0.002765 mm` (const) and `0.004400 mm` (linear), 0 failures;
- no self-intersection: sampled curvature limit `R_min = 1.837765 mm`, feasible
  symmetric thickness `t < 3.675531 mm`, tested range `0.2..0.4 mm`;
- closed manifold shells (main shell plus two gyroid corner pockets, D-027), STEP
  valid in FreeCAD 26.3.0 with `check(True)` clean and no healing, STL watertight,
  STEP/STL volume within 1 % of the independent 300^3 midpoint integral, repeated
  runs byte-identical;
- **chosen construction:** candidate 3 hybrid - field-seeded normal-projected offset
  sampling with fixed-boundary, fixed-knot B-spline refit; the normalised-distance
  field stays for preview, the curvature feasibility guard and thickness measurement;
- **cost:** the measured construction + fit baseline is about 30 s per cell
  single-threaded, an overrun of the §24 "few seconds" initial goal recorded with a
  revised estimate in the production task
  [P2-04](tasks/P2-04-true-thickness-shell.md) (12-16 developer-days; revised Phase 2
  estimate 145-165 developer-days while it is open);
- **the fallback is not selected.** Nominal field-offset thickness with explicit UI
  labelling and STL-only true thickness with nominal STEP remain recorded
  contingencies if a later family or arbitrary `t(x, y, z)` case fails the same
  criteria; a fallback is never silent. Until P2-04 lands, the production pipeline
  still refuses `TrueUniform` and labels it as pending that task.

The spike proves geometric validity and thickness accuracy on one gyroid cell with
constant and linear-in-`x` targets; it is not a manufacturability claim and does not
prove arbitrary `t(x, y, z)` or other families (those are P2-04 acceptance items).

## Acceptance gates

1. Each modelling mode has an end-to-end workflow: configure, preview, fit, inspect,
   export.
2. Target density and measured density agree within the stated tolerance; the achieved
   value is always shown.
3. True thickness is within tolerance across the surface and at region interfaces; if
   the P2-00 fallback is active, the UI says so.
4. STEP opens as a valid solid/compound in FreeCAD; STL is watertight; CSV is
   deterministic and versioned; a saved `.tpms` project reopens with identical
   parameters.
5. Usability testing covers all three modes and the export/project workflows.

## Out of scope for v0.1

- The Electron/Python/OpenCASCADE architecture in the source description.
- Mesh-to-NURBS conversion; geometry is generated from the field.
- A single fused solid for heterogeneous specimens.
- Material-property simulation; v0.1 records relative density and material metadata.
- Cell-size grading and blended heterogeneous transitions unless P2-00 and the Phase 2
  task table bring them into scope.
