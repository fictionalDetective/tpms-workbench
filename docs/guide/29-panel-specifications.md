## 29. Panel specifications

### 29.1 Viewport

- **View tiers:** Live, Mesh, Fitted, B-rep (switch with keys `1` to `4` ). The app shows the best tier available automatically and displays the badge; the user may pin a tier.

- **Navigation:** three presets (CAD-style, Blender-style, trackpad-friendly), chosen on first run and changeable in settings. Wheel or pinch zooms toward the cursor. Doubleclick on the surface frames that point. `F` frames the whole model.

- **Orientation:** a view-cube gizmo at the top right with click-to-snap views and a perspective or orthographic toggle.

- **Section plane:** a draggable plane along an axis with a cap shading mode, so users can see wall thickness inside the cell.

- **Overlays:** error heatmap (fit error per patch or per pixel), thickness map, patch outlines and control nets, cell boundary box, axes, and a measure tool.


- **Heads-up display** drawn with the egui overlay: tier badge, fit error bound, frame time, and a small “refining…” spinner when a better tier is on the way. Everything can be hidden with one key.

- **Picking:** click a patch to select it; the Inspector shows its control-point count, error, and boundary information.

- **Performance behaviour:** while dragging any control, render at reduced resolution (resolution scale between 0.5 and 1.0 chosen to hold the frame budget) and sharpen once idle.

### 29.2 Field panel

- **Preset gallery:** thumbnails of Gyroid, Schwarz P, Schwarz D, Neovius, and user presets; one click applies a preset and keeps current cell size and thickness.

- **Formula editor:** monospace text with syntax colouring, bracket matching, and **inline error underlines driven by the parser’s source spans** , with the message in a tooltip and in the Log. Autocomplete for functions and parameter names. A “simplify” button shows the optimised expression.

- **Parameters:** each named parameter appears as a slider with a numeric field, a unit, and a lock icon. Fields accept expressions (typing `10/3` works) and can be scrubbed by dragging the label.

- **Model type:** a Uniform / Gradient / Heterogeneous selector at the top of the Design workspace. It is a project property (D-012, repository D-007), not a workspace, and changing it warns about parameters that cannot be carried over.

- **Level and thickness:** the main controls sit at the top, always visible. **Target thickness** is the physical wall thickness in millimetres with a tolerance; the panel shows measured minimum, mean and maximum and a badge for **True uniform** or **Nominal field offset** (the P2-00 fallback). A caution explains non-uniformity when the fallback is active and warns when the target exceeds the local curvature limit.

- **Target relative density:** a first-class target in every mode with a tolerance and **Calibrate** action, plus a target-versus-achieved readout. An infeasible target shows the feasible range and does not pretend to succeed. Calibration reports the chosen driver (thickness or level) and the achieved thickness range.

- **Mode switch:** _Sheet_ (wall of thickness t) versus _Network solid_ (one side filled).

### 29.3 Node graph ( `egui-snarl` )

For composing fields: sources (presets, formulas), operators (add, blend, min, max, smooth blend), spatial maps (gradients along an axis, radial, image-based later), and outputs (field, thickness map). Rules: every node shows a tiny live preview of its output slice; invalid connections are refused with an explanation; the graph compiles to the same field AST as the formula editor, so both stay in sync, and there is a "show as formula" button. This panel is the first thing to cut if the schedule slips (Section 37).

### 29.3a Gradient editor

Shown in Gradient mode. A table of graded parameters (target thickness, level, target
density), each bound to a distribution: linear, radial, smoothstep or formula (using the
existing parser). Per-cell or per-region binding is explicit. Each row shows start/end
values and units, a small plot and a live viewport map; cell size is shown as constant in
v0.1. The panel validates units, ranges and gradient direction before a run.

### 29.3b Heterogeneous regions

Shown in Heterogeneous mode. A region grid over the specimen with a family and parameter
set per region, optional per-region target density and thickness, and a live interface
preview. The panel reports body count and expected patches, validates each region's fit
and orientation, and states that the STEP export is a compound/assembly (D-008), not a
single fused solid. Blended transitions are out of v0.1 scope.


### 29.4 Specimen inspector

Domain shape (box, cylinder, later imported shape), size per axis, surface family, cell
counts and distribution per axis, model type, target thickness and tolerance, target
density, fit tolerance, and a live count of cells and expected patches. A warning appears
when the estimated job size crosses a threshold, with a button to open Compute settings.
It reports whether the model is single-body instanced or a multi-body compound.

### 29.5 Fit and Quality inspector

Tolerance (relative to cell size and in millimetres), spline degree, resolution budget, and a **Run fit** button. After a run: achieved maximum error with a colour legend that matches the viewport heatmap, control-point count, patch count, worst-patch link (click to select), and a validation checklist (closed shell, orientation consistent, passes self-check, thickness within tolerance, density target achieved, every compound body valid). Warnings are specific and actionable ("3 patches missed tolerance; raise the budget or reduce thickness", "target thickness exceeds curvature limit; lower it or enable the nominal fallback").

### 29.6 Jobs panel

One row per job: stage, device used, progress bar, elapsed time, estimated remaining, and cancel or retry. Finished chunks show as ticks, so a resumed job visibly skips completed work. Completion of a job longer than about 10 seconds raises a toast and a Windows notification when the app is not focused.

### 29.7 Export dialog

```
+------------------ Export ---------------------------+
| Format:   STEP (B-spline solid / compound)  v      |
| Schema:   AP242  v     Units: mm  v                 |
| Scope:    ( ) One cell   (x) Full domain            |
| Instancing: [x] Share one cell definition           |
| STL tolerance: 0.01 mm  (chordal)                   |
| CSV:      [x] metrics  [x] validation  [x] params  |
| Thickness: True uniform  v   (fallback: nominal)    |
| Validate after export: [x] Rust topology check      |
|                        [ ] Open FreeCAD check       |
| [x] Save project archive (.tpms)                    |
| File: C:\\Projects\\lattice.step          [Browse]     |
|                          [Cancel]   [Export]        |
+-----------------------------------------------------+
```

Formats are STEP, STL, CSV and the `.tpms` project archive. STEP writes a solid for a
uniform specimen or a compound/assembly for gradient and heterogeneous specimens. STL is
tessellated from the validated B-rep at the stated chordal tolerance, in millimetres, and
must be watertight per shell; the preview mesh is never silently exported. CSV records are
versioned and deterministic. The dialog refuses to export a tier that is not a validated
B-rep or a STL tessellated from it; if a preview mesh is shown anywhere as an option it
must carry a clear "not for export" label. The summary afterwards reports size, validity,
achieved error, thickness/density result and time.

### 29.8 Project and autosave

Save, Save As and Open use the versioned `.tpms` format (Section 41). Autosave writes a
recovery file at a user-set interval; after a crash, the app offers the newest recovery
file and labels its project and mode. A newer-version file opens read-only with a clear
message. Recent projects show mode, specimen summary and last-saved time; missing or
invalid files are reported without discarding the current project.
