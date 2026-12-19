## 19. Phase 2 overview: the workbench MVP (v0.1)

1. **Engine** ( `tpms-engine` ): represent the project as a graph of jobs (field, trace, fit, assemble, export). Key every result with a `blake3` hash of its inputs; cache in memory ( `moka` ) and on disk ( `redb` ). Add cancellation and progress events.

2. **ComputeBackend trait** ( `tpms-backend` ): define capabilities (f32/f64, memory, max workgroup), submit and cancel jobs, and stream results. Implement the **CPU backend** first ( `rayon` ), then the **local GPU backend** ( `wgpu` compute for sampling and Newton in f32, with the CPU doing the f64 polish).

3. **Kernel conformance tests:** CPU and GPU outputs must agree within a stated tolerance on every preset. Run these on a GPU machine nightly.


4. **Preview tiers** ( `tpms-render` ): raymarched implicit view (instant), GPU mesh view (surface nets) for orbiting and sectioning, fitted-patch view with an error heatmap.

5. **UI:** formula editor with live error messages, a node graph ( `egui-snarl` ) for composing fields (blend, grade, thickness), parameter panels, a job monitor, plots ( `egui_plot` ), and a diagnostics panel. Spend real design time here: consistent spacing, a custom theme and font, keyboard shortcuts, undo/redo for every parameter edit, and responsive dragging (render the cheap tier while dragging, refine on release).

6. **Lattice instancing:** translate and reflect the fitted fundamental patches across the domain, share boundary data, and export an assembled STEP.

7. **Projects:** `.tpms` files (RON via `serde` ) with a schema version and migration functions from day one.

8. **Ship:** signed MSI, ZIP, winget entry, and the auto-updater.

### 19.1 v0.1 product scope

The purpose statement adds three modelling environments and a target-density,
uniform-thickness workflow to the MVP. The following is the v0.1 scope contract; the
Phase 2 task table is written from it after P2-00.

| Environment | v0.1 behaviour |
|---|---|
| **Uniform** | One family, constant cell size, target physical thickness and target relative density; fitted cells may share one definition and be instanced across the domain. |
| **Gradient** | One family, with distribution functions over target thickness, level and target density per cell/region. Linear, radial, smoothstep and formula-defined maps are supported. Cell-size grading is deferred. |
| **Heterogeneous** | A region grid with a family and parameters per region, hard interfaces, and a validated multi-body STEP compound/assembly. Blended transitions are deferred. |

The **Specimen** panel configures the domain shape and size, the surface family, the
cell distribution (counts per axis plus per-cell/region parameter maps), the target
physical wall thickness and tolerance, the target relative density, and the fit
tolerance.

**Thickness.** The v0.1 target is true physical wall thickness in all three modes,
including a spatially varying target `t(x)`. The guide's field-offset sheet
`abs(f - c) <= t` remains the Phase 1 baseline and the fallback. True thickness is gated
by **P2-00**, a 5-10 day experiment that compares a normalised-distance shell with
normal-projected offset sampling and B-spline fitting. It must meet a pre-recorded
thickness tolerance, avoid self-intersections, produce a closed shell, import as valid
STEP in FreeCAD and write watertight STL. If it fails, the fallback is nominal field-offset
thickness with explicit UI labelling, or STL-only true thickness with STEP nominal. No
fallback is applied silently.

**Relative density.** Target relative density is a first-class input in every mode. The
engine calibrates thickness or level per cell/region, then reports target, achieved value
and tolerance. A target that cannot be met is a typed failure with a suggested range.

**Assembly and export.** Uniform specimens use cell instancing. Gradient and
heterogeneous specimens export validated per-cell or per-region solids as a STEP
compound/assembly with interface caps; v0.1 does not require a Boolean union or a single
fused solid. STL is tessellated from the validated B-rep at a stated tolerance and is
watertight per shell. CSV exports versioned metrics, validation and parameter records.
`.tpms` project files are v1 in Phase 2, with migrations, autosave and recovery.

**Preview and inspection.** The Live, Mesh, Fitted and B-rep tiers remain. The Inspector
shows target and achieved density, thickness minimum/mean/maximum, fit error, topology
validation and model properties; it never shows only a nominal value.

### 19.2 Must, should and later

**Must ship in v0.1:** the three environments, the Specimen panel, target density,
true thickness (subject to P2-00), STEP/STL/CSV/project export, preview and validation.

**Should ship if the buffer allows:** blended heterogeneous transitions, cell-size
grading, and the optional node graph.

**Later:** material-property simulation and homogenisation (Phase 6), remote compute
(Phase 4), plugins (Phase 3), scripting (Phase 5), imported specimen shapes, and a
single fused solid for heterogeneous specimens.

**Checkpoint:** a user can design a uniform, gradient or heterogeneous specimen, set
target thickness and relative density, preview it, validate the fit and export STEP,
STL, CSV and a project archive without touching the command line.

_These are design contracts to build against, not final code. Treat every signature as a proposal to be tightened when the first implementation exposes problems, and record changes as ADRs once the API has outside users._
