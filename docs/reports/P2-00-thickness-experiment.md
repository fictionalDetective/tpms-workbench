# P2-00 - True-thickness shell experiment report

Guide: 18.3 (field-offset baseline), 19 (v0.1 scope), 20 (contracts), 24
(performance budgets), 29 (thickness controls); 18.8 P2-00
Depends on: P1-15, P1-23
Decisions: [D-011](../decisions/D-011-true-thickness.md) (updated by this
report), [D-004](../decisions/D-004-patch-layout.md),
[D-008](../decisions/D-008-multi-body-assembly.md),
[D-027](../decisions/D-027-planar-caps-and-closed-sheet-cells.md),
[D-032](../decisions/D-032-numerical-volume-check.md)
**Status: complete (2026-01-02).** All pre-recorded acceptance criteria pass
on the constant and linear cases; **no fallback is triggered**. Candidate 3
(the field-seeded hybrid with normal-projected offset sampling and
fixed-boundary B-spline refit) is accepted for the production offset-shell
work. The production pipeline still refuses `TrueUniform` until that follow-up
task (P2-04) lands.

## Verdict

The spike set out to decide whether v0.1 can ship **true physical wall
thickness** in all three modes, including a spatially varying `t(x)`, without
a Boolean union or a mesh-to-NURBS conversion. On the pre-recorded gyroid
cell, both the constant `t = 0.3 mm` case and the linear
`t(x) = 0.2 + 0.02 x mm` case pass every criterion:

| # | Criterion | Result | Summary |
| --- | --- | --- | --- |
| 1 | Thickness accuracy | **Met** | 9,408 skin samples per case; max absolute error `0.002765345 mm` (const) and `0.004399780 mm` (linear), both below the pre-recorded tolerance `max(0.02 mm, 2 %)`; 0 failures |
| 2 | Self-intersection | **Met** | Sampled gyroid mid-surface curvature limit `kappa_max = 0.544139 1/mm`, `R_min = 1.837765 mm`, feasible symmetric thickness `t < 3.675531 mm`; target range is `0.2..0.4 mm`; min shell gradient `0.238148` / `0.161129`; FreeCAD `check(True)` clean |
| 3 | Shell topology | **Met** | 3 closed shells (genus-4 main shell plus two corner pockets, same topology as P1-18), every edge used exactly twice; STL per-shell watertight, no non-manifold or degenerate triangles |
| 4 | STEP validity | **Met** | FreeCAD 26.3.0 reads all three STEPs as valid closed compounds, 3 valid closed solids each, `check(True)` clean, no healing |
| 5 | STL validity | **Met** | 26,628 triangles, 3 watertight shells, outward orientation, millimetres; max sampled deviation `0.017369 mm` (const) / `0.023515 mm` (linear) at seeded `0.03 mm` chordal tolerance |
| 6 | Density consistency | **Met** | STEP vs independent 300^3 midpoint volume within `0.101310 %` (const) / `0.034220 %` (linear); STL within `0.346762 %` / `0.482146 %`; gate 1 % |
| 7 | Determinism | **Met** | Repeated runs produce byte-identical STEP, STL and CSV (SHA-256 equal) and equal measured statistics |
| 8 | Cost | **Met with recorded overrun** | Construction + fit baseline is `28.2 s` (const) / `29.7 s` (linear) for one cell, total `29.9 s` / `31.4 s` in a single-threaded release build; this overruns the 24 "few seconds" initial goal and is recorded with a revised estimate in P2-04 |

The full machine-checked transcript is
`experiments/p2-00-thickness/verify/verify.txt` (**29/29 checks passed**).
The prototype is a throwaway standalone package outside the cargo workspace
and adds no dependency.

## Seeded inputs

Inputs were fixed in the task card
([`P2-00-uniform-thickness-spike.md`](../tasks/P2-00-uniform-thickness-spike.md))
before the run and recorded in `experiments/p2-00-thickness/seeds.json`;
`verify.py` rejects drift from these values.

| Input | Value |
| --- | --- |
| Family / cell / level | gyroid preset, `L = 10 mm`, `c = 0` |
| Fit | degree 3, tolerance `0.01 mm` (`1e-3 * L`), 8 control points reported |
| Constant target | `t = 0.30 mm` |
| Linear target | `t(x) = 0.20 + 0.02 x mm`, `x in [0, 10] mm` (`0.20..0.40 mm`) |
| Thickness tolerance | `max(0.02 mm, 2 % of target)` |
| Thickness samples | 7 x 7 = 49 normal rays per skin face, 192 skin faces = 9,408 samples |
| STL chordal tolerance | `0.03 mm` (seeded; see the known limitation below) |
| Volume check | independent midpoint integral on a 300^3 grid, 1 % gate (D-032) |
| Curvature check | seed `20270101`, 40,000 projected mid-surface samples |
| Verification seed (compare.py) | 2000 projected mid-surface samples, seed `20270102` |

## Candidate constructions and comparison

| Candidate | What was built | Outcome |
| --- | --- | --- |
| 1 - normalised-distance shell | Exact shell field `g(p) = f(p)^2 - (t(x)/2)^2 * ||grad f(p)||^2 <= 0`, evaluated in Python (`compare.py`) and used as the prototype's tracing field; linear B-rep also run with direct control-net continuation (`--direct`) | Passes the thickness tolerance on both cases, but the field is a first-order distance: exact-field max error is `0.001176 mm` (const) / `0.002739 mm` (linear). Direct B-rep continuation gives linear max error `0.006688 mm` and skin residual `0.010027 mm`. Kept as reference / fallback path, not chosen |
| 2 - offset sampling + B-spline fit + trim | Not built as a standalone B-rep | Rejected before full build: the offset of a polynomial B-spline is not polynomial and trimming self-intersections needs a general trimmer/Boolean kernel, which would be a new dependency and is out of scope. Its normal-projected sampling step is retained in candidate 3 |
| 3 - hybrid (chosen) | Field-seeded normal-projected offset sampling; each skin patch is re-fitted inside its own layout sub-box with fixed boundary curves and fixed knots; edge curves are refitted to 33 projected samples and constrained to their cap/source coordinate planes; the field stays for preview and measurement | **Chosen.** Constant max error `0.002765 mm`, linear max error `0.004400 mm`, skin residuals `0.002028 mm` / `0.005598 mm`; linear improves on candidate 1 direct continuation (`0.006688 -> 0.004400 mm` max error, `0.010027 -> 0.005598 mm` residual); all STEPs valid in FreeCAD with no healing |

Why candidate 3 rather than candidate 1's field shell: the first-order
`|f|/||grad f||` field has a curvature-dependent bias (about `0.001-0.003 mm`
here), whereas the refitted offset patches pull the surface onto the true
normal-distance shell. Candidate 3 keeps the field for construction,
measurement and preview and uses B-spline patches only where a STEP B-rep is
needed.

### Thickness accuracy (candidate 3, 9,408 samples per case)

Tolerance is `max(0.02 mm, 2 % of target)`: `0.02 mm` for the constant case and
for the linear case from `x = 0` (where 2 % of 0.2 mm is 0.004 mm) up to
`x = 5 mm`; above `x = 5 mm` the 2 % band exceeds 0.02 mm (max `0.026 mm` at
`x = 10 mm`). The reported ratio is `|error| / tolerance` per sample; the
worst value is below 0.22 in both cases.

| Statistic (mm) | const, target 0.30 | linear, target `0.20 + 0.02 x` |
| --- | --- | --- |
| Minimum measured wall | `0.297234655` | `0.198930272` |
| Mean measured wall | `0.298911025` | `0.298922847` |
| Maximum measured wall | `0.300964519` | `0.398936146` |
| Max absolute error | `0.002765345` | `0.004399780` |
| RMS error | `0.001183823` | `0.001486561` |
| Max error / tolerance | `0.138267` | `0.219989` |
| Samples within tolerance | `9408 / 9408` | `9408 / 9408` |
| Failures | `0` | `0` |
| Minimum shell gradient on samples | `0.238147678` | `0.161128870` |

Candidate 1 direct continuation on the linear case, for comparison: min
`0.198798891`, mean `0.299075868`, max `0.399731979`, max absolute error
`0.006688427 mm`, RMS `0.001581466 mm`, ratio `0.334421`, 0 failures.

The measurement is a normal ray from each fitted skin sample to the opposite
shell surface (ray-march with bisection, then sign-change bisection on the
mid-surface to locate the target `x`); the CSV records `x_mm`, `y_mm`, `z_mm`,
`target_mm`, `wall_mm`, `error_mm`, `tolerance_mm` and `within_tolerance` for
all 9,408 samples. `verify.py` recomputes every statistic from the CSV and
matches the prototype report (`5e-7` rounding tolerance).

![Thickness error map: signed wall error at the 9,408 skin samples for the constant and linear cases, with error versus mid-surface x](p2-00/thickness-error-map.png)

![Wall section at z = 5 mm: true-thickness shell and mid-surface for the full cell and a zoom near a high-curvature region; the physical wall is the normal thickness, not the apparent slice width](p2-00/wall-section.png)

Note on the section figure: the blue region is `{g <= 0}` (the shell solid in
the `g`-field sense) clipped to `z = 5 mm`; its apparent horizontal width is
not the wall thickness, which is why the spike measures normal rays on the
B-rep instead. This slice is illustrative of the shell placement, not a
thickness measurement.

### Self-intersection check and feasible curvature range

An offset shell self-intersects when the offset distance `t/2` reaches the
smallest radius of curvature `R_min` of the mid-surface, i.e. when the
symmetric thickness `t` reaches `2 * R_min` (for a symmetric sheet with
`t/2` on each side). The spike samples the exact gyroid principal curvatures
(Hessian projected into the tangent plane) at 40,000 seeded points projected
onto `f = 0`:

| Quantity | Sampled value |
| --- | --- |
| Seed / samples / converged | `20270101` / `40000` / `40000` |
| `kappa_max` | `0.544139095 1/mm` |
| `kappa_p99` | `0.542733101 1/mm` |
| `kappa_median` | `0.460018509 1/mm` |
| `R_min = 1 / kappa_max` | `1.837765397 mm` |
| Feasible symmetric thickness `t < 2 R_min` | `3.675530794 mm` |

The tested targets (`0.20..0.40 mm`; half-thickness at most `0.20 mm`) are far
inside the sampled feasible range (`0.20 mm << 1.84 mm`). No offset
self-intersection was observed: both STEPs pass FreeCAD `check(True)` with no
BOPAlgo self-intersection, the fitted skin stays inside the cell box, every
edge is used exactly twice, and the shell gradient `||grad g||` never vanishes
on the measurement samples (minimum `0.238148` const / `0.161129` linear).
The feasible range is a seeded sample, not a proof over the whole surface;
production (P2-04) must keep a sampled curvature guard and report the feasible
range to the user before construction.

![Curvature feasibility: sampled distribution of maximum principal curvature on the gyroid mid-surface and the feasible symmetric thickness range compared with the tested targets](p2-00/curvature-feasibility.png)

### Shell topology

Both cases have the same topology as the P1-18 constant-offset cell:

| Quantity | Value |
| --- | --- |
| Cut-plane layout (per offset surface) | 32 faces, 96 edges, 48 vertices; 192 quads across the two surfaces |
| Skin faces / cap faces / box-edge segments | `192` / `30` / `36` |
| B-rep shells | `3` (main shell + two corner pockets) |
| Vertices / edges / faces | `292` / `516` / `222` |
| Global Euler characteristic / genus | `-2` / `4` |
| Main shell | `v=276, e=492, f=210, chi=-6, genus=4` |
| Each corner pocket | `v=8, e=12, f=6, chi=2, genus=0` |

The corner pockets are the known D-027 gyroid sheet-cell topology, not a
sweep failure: the same three closed solids appear in the Phase 1 constant
offset cell and are the subject of D-037 carry-over A (a specimen/topology
decision, kept separate from P2-00). The compound contract (D-008) accepts
validated multiple bodies. Every B-rep edge is used by exactly two face uses
and `validate_brep` passes; `verify.py` independently checks the STL edge
graph (below).

## STEP validation in FreeCAD 26.3.0 (no healing)

`freecad_check.py` reads each STEP with the raw reader, never heals, fixes,
sews or splits, checks the top-level shape and each solid with `isValid()`,
`isClosed()` and `check(True)`, and reports volumes and counts.

| File | Shape | Solids | Faces / edges / vertices | `check(True)` | Healing | Shape volume (mm^3) | Sum of solid volumes (mm^3) | Area (mm^2) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `out/verify-a/const.step` | Compound, valid, closed | 3 valid closed solids | 222 / 516 / 292 | clean | none | `92.31882146145995` | `92.31882143970141` | `662.9019231356185` |
| `out/verify-a/linear.step` | Compound, valid, closed | 3 valid closed solids | 222 / 516 / 292 | clean | none | `92.2774923512174` | `92.27758754674083` | `662.8506806429165` |
| `out/verify-direct/linear.step` | Compound, valid, closed | 3 valid closed solids | 222 / 516 / 292 | clean | none | `92.30054476599224` | `92.30055452624973` | `662.8628447128362` |

Per-solid volumes show the main shell dominates and the two pockets carry the
thickness variation:

| File | Main solid (mm^3) | Pocket 1 (mm^3) | Pocket 2 (mm^3) |
| --- | --- | --- | --- |
| `const.step` | `92.31304505242615` | `0.002888193637629813` | `0.002888193637629866` |
| `linear.step` | `92.2700168931886` | `0.006670685776328125` | `0.0008999677759023966` |
| direct `linear.step` | `92.2929068072018` | `0.006737159032423505` | `0.0009105600154982684` |

Engineering note: an earlier version of the linear B-rep was rejected by
FreeCAD `check(True)` (BOPAlgo self-intersection / `InvalidCurveOnSurface` at
the cap boundary seams). The prototype now constrains edge curves to their
cap/source planes, refits non-box edge curves with fixed knots, and refits
skin patches with fixed boundary curves and fixed knots inside the layout
sub-box; all three final STEPs pass `check(True)` cleanly without healing.
Production P2-04 must keep these boundary constraints.

## STL validity and independent mesh check

`verify.py` parses the binary STL independently and checks finiteness, normals,
degenerate triangles, watertightness (every undirected edge used once in each
direction), consistent outward orientation, per-shell signed volume and total
volume; all checks pass.

| Property | const | linear |
| --- | --- | --- |
| Bytes / SHA-256 | `1,331,484` / `13caf8cd...935a401` | `1,331,484` / `5835cdd6...a8b66c1` |
| Triangles / vertices / edges | `26,628` / `13,312` / `39,942` | `26,628` / `13,312` / `39,942` |
| Shells | `3` | `3` |
| Segments per B-rep edge | `8` | `8` |
| Chordal tolerance / max sampled deviation | `0.03 mm` / `0.017369062 mm` | `0.03 mm` / `0.023514845 mm` |
| Watertight per shell | yes | yes |
| Consistently oriented / flipped normals | yes / `0` | yes / `0` |
| Degenerate triangles / bad normal lengths | `0` / `0` | `0` / `0` |
| Signed volume (mm^3) | `92.732896068` | `92.690685847` |
| Independent Python volume (mm^3) | `92.732895512` | `92.690686061` |
| Relative density (STL volume / 1000 mm^3) | `0.092732896` | `0.092690686` |

Shell breakdown of the independent Python check: const main `25,680` triangles
/ `92.727119162 mm^3` plus two pockets of `474` triangles each /
`0.002888175 mm^3`; linear main `92.683115804 mm^3` plus pockets
`0.006670306` and `0.000899952 mm^3`. The STL is in millimetres by convention
(STL has no unit metadata; the writer emits millimetre coordinates and the
steps verify the magnitude and volume).

**Known limitation recorded, not hidden.** The seeded transcript uses a
`0.03 mm` chordal tolerance. At `0.01 mm` (the production default) and
`0.02 mm` the linear B-rep tessellates finer and produces a planar-cap sliver
whose rounded `f32` vertices collapse below representable resolution, so
`write_stl` rejects it with `STL triangle 95660 has no usable normal`. At
`0.025 mm` and `0.03 mm` the tessellator selects the same 8 segments per edge
and produces the valid 26,628-triangle STL above. This is an `f32`
sliver/robustness follow-up in the shared tessellator/writer path, assigned to
P2-04; no production tessellation code was changed for the spike and the
production default remains `0.01 mm`.

## Density consistency

Relative density is volume / `1000 mm^3` (the `10 mm` cell). The independent
check is the same 300^3 midpoint integral style as D-032, computed in Python
from the shell field `g <= 0` without using Rust output; the gate is the D-032
1 % relative tolerance.

| Case | Source | Volume (mm^3) | Relative density | Difference vs independent midpoint | Gate |
| --- | --- | --- | --- | --- | --- |
| const | independent midpoint (300^3, 2,495,136 inside samples) | `92.412444444` | `0.092412444` | - | - |
| const | FreeCAD STEP volume | `92.318821461` | `0.092318821` | `0.101310 %` | pass |
| const | STL volume | `92.732895512` | `0.092732896` | `0.346762 %` | pass |
| linear | independent midpoint (300^3, 2,490,640 inside samples) | `92.245925926` | `0.092245926` | - | - |
| linear | FreeCAD STEP volume | `92.277492351` | `0.092277492` | `0.034220 %` | pass |
| linear | STL volume | `92.690686061` | `0.092690686` | `0.482146 %` | pass |

The STL volumes are higher than the B-rep volumes by about `0.45 %` because
the tessellation at the seeded `0.03 mm` chordal tolerance deviates from the
curved skin; they remain inside the 1 % gate. The STEP/FEA volume agreement
is much tighter (`0.03-0.10 %`).

## Determinism

Two complete runs (`out/verify-a`, `out/verify-b`) with the same inputs
produce byte-identical outputs and identical measured values:

| Output | const SHA-256 | linear SHA-256 | Repeat run |
| --- | --- | --- | --- |
| STEP | `bc8c1e6bb8d97fd71fa4c0e3218ac1ac59ace6d55561e2e08e59a27c4c7472c0` | `2dc2fff3bf32d067811652530c56603b5813d943bdda5f403b6524c393fb5476` | byte-identical |
| STL | `13caf8cd930af62f05dd99990a3e41b26d4adeaedf1e9ffe185da92be935a401` | `5835cdd691129182476fa675a9ac9d98b21d55a0c84cdc9d505635022b8a66c1` | byte-identical |
| Thickness CSV | `2bd5e3e1c0530e6289d6a1c816902e8f041f1b756b571ee56c25984c8cf5f3a6` | `ea8be3babb235163a908933242e5b8974c5e54c442294bb33aaa4327e5042415` | byte-identical |

Sizes: const STEP `1,562,855` bytes, linear STEP `1,559,971` bytes, both STLs
`1,331,484` bytes. The direct candidate linear run produced STEP
`8595420ff15d1cdaffa4c69300ff965a063aa7a501dd226175e418e58931be5e`
(`1,558,547` bytes) and STL
`30544bd8bc7dcbca6258bd5bc8754ed97af8d6ccd3b125379cf30f98cfc037a3`. All
measured thickness statistics are equal between runs A and B.

## Cost and 24 budget

Measured on the reference host (Windows 10 Pro 19045, Intel Core i7-10510U
4 cores / 8 threads, rustc 1.100.1, release build, single-threaded prototype,
run A):

| Stage (ms) | const | linear | linear `--direct` |
| --- | --- | --- | --- |
| Field construction | `1` | `1` | `1` |
| Layout + split (two offset surfaces) | `992` | `931` | `954` |
| Sampling + B-spline assemble + continuation/refit | `28,241` | `29,697` | `28,885` |
| STEP write | `91` | `93` | `103` |
| STL write | `29` | `30` | `33` |
| Thickness measurement + CSV | `590` | `594` | `604` |
| **Total per cell** | **`29,949`** | **`31,350`** | **`30,591`** |

The 24 row "Offset-shell construction and fit per cell" says "measure;
initial goal a few seconds; P2-00 records the baseline". The recorded baseline
is **about 30 s per cell** (dominated by sampling and fitting 192 skin patches
on two surfaces), which **overruns the "few seconds" initial goal by roughly
an order of magnitude**. The spike still passes criterion 8 because the
overrun is recorded with a revised estimate: P2-04 carries an explicit
performance work item (parallel patch fitting, reuse/caching of the two offset
layouts, or a cheaper constant-case path) with a target of returning the
production per-cell cost toward the initial few-second goal. The `24` row in
`docs/performance.md` is updated with this measured baseline and the
provisional-to-measured status. The earlier provisional fit baseline (about
1.8 s for one fitted unit cell at `0.5 mm` nominal offset, or 2.7 s in the
physical CLI) remains the reference for the non-offset shell; the offset
shell is roughly 15x that cost at the same cell.

## Decision and fallbacks

[D-011](../decisions/D-011-true-thickness.md) is updated with the P2-00
addendum:

- **The P2-00 gate passes; the fallback is not selected.** v0.1 continues to
  target true physical wall thickness in all modes, including `t(x)`.
- **Chosen construction: candidate 3 hybrid** (field-seeded normal-projected
  offset sampling with fixed-boundary, fixed-knot B-spline refit and
  plane-constrained edge curves), retaining the normalised-distance field for
  preview, feasibility pre-checks and thickness measurement. No Boolean union
  and no new dependency are needed.
- **Feasibility guard:** production must sample the mid-surface curvature,
  report the feasible symmetric thickness range (`t < 2 R_min`), refuse
  targets beyond it with a typed error and never claim compliance outside it.
- **Fallback status:** fallback 1 (nominal field offset with explicit
  labelling) and fallback 2 (STL-only true thickness with nominal STEP) are
  not activated. They remain documented contingencies if a later family or
  arbitrary `t(x, y, z)` case fails the same criteria.
- **Production gating:** `tpms-engine`/`tpms-app` still refuse `TrueUniform`
  with `TrueUniformPending` until the production task below lands; the
  `TrueUniformPending` message and UI copy now say "pending P2-04" (the
  spike is complete, the production implementation is not), so the label
  stays honest. No geometry or pipeline behaviour is changed by the P2-00
  spike itself; only the pending-task copy was updated.

## Revised Phase 2 estimate and task table entry

The guide's provisional Phase 2 range was `140-160 developer-days` (pending
P2-00, including the 5-10 day spike). P2-00 has now passed; the fallback is
not triggered, so the guide's "if it fails, replace the figure" branch does
not apply. The offset-shell workstream now has a bottom-up entry:

| ID | Task | Role | Estimate (dev-days) | Depends on | Status |
| --- | --- | --- | --- | --- | --- |
| P2-00 | True-thickness feasibility spike | GEO | 5-10 (time-box) | P1-15, P1-23 | **Complete** (2026-01-02); all criteria pass; candidate 3 chosen |
| P2-01 | B-rep tessellation, STL and CSV writers + CLI flags | GEO | - | P1-17..P1-25 | Complete (2026-12-31) |
| P2-02 | `.tpms` v1 project format and shared export pipeline | APP | - | P1-25, P2-01 | Complete (2026-12-31) |
| P2-03 | App export dialog and project session | UI | - | P2-02, P1-26 | Complete (2026-12-31) |
| P2-04 | True-thickness offset-shell productionisation (candidate 3 hybrid) | GEO | **12-16** | P2-00, P2-02 | Planned; card `docs/tasks/P2-04-true-thickness-shell.md` |

P2-04 estimate breakdown: generalise the candidate 3 construction and
curvature/feasibility guard to production fields and cells (7-9), integrate
true-thickness mode with gradient/multi-cell compounds, thickness inspection
and CSV reporting (3-4), and performance work to return the ~30 s/cell
baseline toward the few-second goal plus the `f32` STL sliver fix (2-3).
Accordingly the revised Phase 2 total is **145-165 developer-days** (up 5 from
the provisional 140-160 band) while P2-04 is open; this is a planning estimate,
not a developer-day ledger (the Phase 1 effort accounting note in D-037 still
applies). Remaining Phase 2 scope (Uniform/Gradient/Heterogeneous modes,
density calibration, preview/inspection, remaining UI, installer, carry-overs
A and B) stays inside the provisional envelope until their own task cards are
written.

## Known limits and follow-ups

- **Prototype scope.** One gyroid cell, one constant target and one
  linear-in-x target. Other families (Schwarz P, Schwarz D, Neovius),
  arbitrary `t(x, y, z)`, multi-cell specimens and interface caps are not
  proven admissible by this spike.
- **Linear `t(x)` is not periodic.** The periodic layout builder cannot trace
  it directly; the spike traces the constant-thickness shell and continues its
  topology. Production needs a general strategy for non-periodic targets
  (continuation from a nearby constant cell, as here, or non-periodic
  tracing), with topology compatibility checked; this is in P2-04.
- **Curvature guard is sampled.** `kappa_max = 0.544139 1/mm` over 40,000
  seeded points is evidence, not a proof; production must state the sampling
  and margin.
- **STL chordal tolerance.** `0.01`/`0.02 mm` hit the `f32` planar-cap sliver
  rejection on the linear B-rep; the seeded transcript uses `0.03 mm`.
  Production default remains `0.01 mm`; fix is assigned to P2-04.
- **Cost.** About 30 s/cell single-threaded overruns the 24 few-second goal;
  recorded with the revised estimate above.
- **Topology.** The three-solid compound (main shell + two corner pockets) is
  the D-027 gyroid sheet-cell topology; P2-00 does not close D-037 carry-over
  A (gyroid single-solid specimen). Multi-body compounds remain valid under
  D-008 and `solid_bodies: 3` stays visible in reports and UI.
- **Manufacturability.** Geometric validity and thickness accuracy are not a
  manufacturability claim.
- **No new dependency** was added for offsetting or Boolean operations; the
  prototype reuses locked workspace crates only.

## Reproduction

From the repository root (PowerShell, with Python + numpy and FreeCAD 26.3
installed):

```powershell
$env:RUSTC_WRAPPER=''; $env:CARGO_BUILD_JOBS='3'
cargo build --release --manifest-path experiments\p2-00-thickness\Cargo.toml
.\experiments\p2-00-thickness\target\release\p2-00-thickness.exe --case all --out experiments\p2-00-thickness\out\verify-a
.\experiments\p2-00-thickness\target\release\p2-00-thickness.exe --case linear --out experiments\p2-00-thickness\out\verify-direct --direct
python experiments\p2-00-thickness\verify.py
python experiments\p2-00-thickness\compare.py
python experiments\p2-00-thickness\report_figures.py
```

`verify.py` rebuilds the prototype, runs A/B determinism, runs the direct
candidate, checks the three STEPs in FreeCAD, verifies both STLs edge by edge,
recomputes the CSV statistics, runs the 300^3 midpoint integral and the
curvature check, runs `compare.py`, and writes the transcript to
`experiments/p2-00-thickness/verify/verify.txt` (29/29 checks passed).

## Evidence index

- Prototype and commands: `experiments/p2-00-thickness/README.md`,
  `seeds.json`, `verify.py`, `compare.py`, `report_figures.py`,
  `freecad_check.py`; transcript `verify/verify.txt`.
- Figures: `docs/reports/p2-00/thickness-error-map.png`,
  `wall-section.png`, `curvature-feasibility.png`.
- Task card: `docs/tasks/P2-00-uniform-thickness-spike.md`; follow-up card:
  `docs/tasks/P2-04-true-thickness-shell.md`.
- Decisions: D-011 (addendum), D-004, D-008, D-027, D-032, D-037.
- Performance: `docs/performance.md` (24 offset-shell row updated).
