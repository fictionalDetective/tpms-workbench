## 19. Phase 2 overview: the workbench MVP (v0.1)

1. **Engine** ( `tpms-engine` ): represent the project as a graph of jobs (field, trace, fit, assemble, export). Key every result with a `blake3` hash of its inputs; cache in memory ( `moka` ) and on disk ( `redb` ). Add cancellation and progress events.

2. **ComputeBackend trait** ( `tpms-backend` ): define capabilities (f32/f64, memory, max workgroup), submit and cancel jobs, and stream results. Implement the **CPU backend** first ( `rayon` ), then the **local GPU backend** ( `wgpu` compute for sampling and Newton in f32, with the CPU doing the f64 polish).

3. **Kernel conformance tests:** CPU and GPU outputs must agree within a stated tolerance on every preset. Run these on a GPU machine nightly.


4. **Preview tiers** ( `tpms-render` ): raymarched implicit view (instant), GPU mesh view (surface nets) for orbiting and sectioning, fitted-patch view with an error heatmap.

5. **UI:** formula editor with live error messages, a node graph ( `egui-snarl` ) for composing fields (blend, grade, thickness), parameter panels, a job monitor, plots ( `egui_plot` ), and a diagnostics panel. Spend real design time here: consistent spacing, a custom theme and font, keyboard shortcuts, undo/redo for every parameter edit, and responsive dragging (render the cheap tier while dragging, refine on release).

6. **Lattice instancing:** translate and reflect the fitted fundamental patches across the domain, share boundary data, and export an assembled STEP.

7. **Projects:** `.tpms` files (RON via `serde` ) with a schema version and migration functions from day one.

8. **Ship:** signed MSI, ZIP, winget entry, and the auto-updater.

**Checkpoint:** a user can design a lattice, preview it, and export it to STEP without touching the command line.

_These are design contracts to build against, not final code. Treat every signature as a proposal to be tightened when the first implementation exposes problems, and record changes as ADRs once the API has outside users._
