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

- **Level and thickness:** the two main controls sit at the top, always visible. A caution icon explains that field-offset thickness varies across the surface and links to the measured min, mean, and max.

- **Mode switch:** _Sheet_ (wall of thickness t) versus _Network solid_ (one side filled).

### 29.3 Node graph ( `egui-snarl` )

For composing fields: sources (presets, formulas), operators (add, blend, min, max, smooth blend), spatial maps (gradients along an axis, radial, image-based later), and outputs (field, thickness map). Rules: every node shows a tiny live preview of its output slice; invalid connections are refused with an explanation; the graph compiles to the same field AST as the formula editor, so both stay in sync, and there is a “show as formula” button. This panel is the first thing to cut if the schedule slips (Section 37).


### 29.4 Lattice and Domain inspector

Domain shape (box, cylinder, later imported shape), size per axis, number of cells, symmetry option, and a live count of cells and expected patches. A warning appears when the estimated job size crosses a threshold, with a button to open Compute settings.

### 29.5 Fit and Quality inspector

Tolerance (relative to cell size and in millimetres), spline degree, resolution budget, and a **Run fit** button. After a run: achieved maximum error with a colour legend that matches the viewport heatmap, control-point count, patch count, worst-patch link (click to select), and a validation checklist (closed shell, orientation consistent, passes self-check). Warnings are specific and actionable (“3 patches missed tolerance; raise the budget or reduce thickness”).

### 29.6 Jobs panel

One row per job: stage, device used, progress bar, elapsed time, estimated remaining, and cancel or retry. Finished chunks show as ticks, so a resumed job visibly skips completed work. Completion of a job longer than about 10 seconds raises a toast and a Windows notification when the app is not focused.

### 29.7 Export dialog

```
+------------------ Export ---------------------------+
| Format:   STEP (B-spline solid)  v                  |
| Schema:   AP242  v     Units: mm  v                 |
| Scope:    ( ) One cell   (x) Full domain            |
| Instancing: [x] Share one cell definition           |
| Tolerance: 0.001 L  (error bound shown after fit)   |
| Validate after export: [x] Rust topology check      |
|                        [ ] Open FreeCAD check       |
| File: C:\\Projects\\lattice.step          [Browse]     |
|                          [Cancel]   [Export]        |
+-----------------------------------------------------+
```

The dialog refuses to export a tier that is not B-rep unless the user selects mesh formats, and it summarises the result afterwards (size, validity, achieved error, time).
