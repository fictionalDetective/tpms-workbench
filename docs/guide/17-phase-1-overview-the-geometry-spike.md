## 17. Phase 1 overview: the geometry spike

This is the technical heart and the highest risk. Build it as library code with tests and a tiny CLI before involving the GUI. Target: one gyroid unit cell, traced, fitted, exported to STEP, opening cleanly in FreeCAD.

### 17.1 Field AST ( `tpms-field` )

1. Define an expression enum: constants, variables `x y z` , parameters, unary and binary operations, `sin` , `cos` , `exp` , `pow` , `min` , `max` , `abs` .

2. Write a CPU evaluator for `f(p)` and an analytic gradient. Start with symbolic differentiation on the AST (simple and exact); consider dual numbers later.

3. Parse text into the AST with `chumsky` . Start with the gyroid:

```
sin(x)*cos(y) + sin(y)*cos(z) + sin(z)*cos(x)
```


4. Add presets: Schwarz P, Schwarz D, Gyroid, Neovius, with a cell size parameter and a level constant `c` .

5. **Tests:** property tests that the gradient matches finite differences; known values at special points; periodicity of each preset.

### 17.2 Tracing ( `tpms-trace` )

To get a point on the surface `f(p) = c` from a nearby starting point:

```
p_next = p - (f(p) - c) * grad_f(p) / dot(grad_f(p), grad_f(p))
```

1. Choose a patch domain. Start simple: a coarse cell of the field cut into quad-like regions, each seeded from a plane grid and projected to the surface.

2. Iterate Newton until `|f - c| / |grad f|` is below tolerance (this ratio approximates the true distance to the surface). Reject patches where `|grad f|` is near zero or the projection folds.

3. Output: a grid of surface points and normals per patch, in f64.

4. **Tests:** every output point satisfies `|f - c|` within tolerance; patches do not selfintersect.

### 17.3 Fitting ( `tpms-fit` )

1. Implement B-spline basis evaluation (Cox-de Boor) for a tensor-product surface of chosen degree (cubic is the usual start).

2. Parameterise samples by their grid coordinates `(u, v)` ; set up the least-squares system for control points. Use banded or sparse solves ( `faer` ), not dense ones.

3. **Boundary first:** fit the patch boundary curves independently, and constrain neighbouring patches to share identical boundary control points. This is what makes the final solid watertight without a sewing step.

4. **Error control:** evaluate the fitted surface at a denser grid and compute `|f(S(u,v)) - c| / |grad f|` . If it exceeds tolerance, insert knots where the error is largest and refit. Stop at a maximum control-point budget and report the achieved error.

5. **Tests:** fit error under tolerance on all presets; shared boundaries match to machine precision.


### 17.4 Assembly and export ( `tpms-brep` , `tpms-step` )

1. Build a minimal B-rep: vertices, edges (B-spline curves), faces (B-spline surfaces), shells.

2. For a sheet TPMS, fit the `f = +t` and `f = -t` level sets separately and cap them at the cell boundary. No shelling or offsetting in Phase 1. This field-offset sheet is the baseline for the spike and the recorded fallback; true uniform thickness is the Phase 2 target, gated by P2-00 (Section 19; D-016).

3. Write a minimal **STEP AP242** exporter: `B_SPLINE_SURFACE_WITH_KNOTS` , advanced faces, closed shell, manifold solid brep. Study the format of `truck-stepio` and files exported from FreeCAD as references.

4. **Validation loop:** script FreeCAD (Python, dev only) to import the STEP, check the shape is valid and closed, and report the volume. Add this as an `insta` snapshot plus an integration test.

5. Also test import into a commercial CAD tool early, since STEP validity differs between kernels.

### 17.5 CLI and early preview

Build a small `tpms-cli` (or an xtask command) that runs field, trace, fit, and export, and prints timing and error statistics. In parallel, write the first raymarch shader in WGSL that renders the implicit field directly so you can look at what you are building.

**Checkpoint (exit criteria for Phase 1):** a gyroid sheet cell exports to STEP, opens in FreeCAD and one commercial CAD tool as a valid solid, with measured fit error below your tolerance, all reproducible from one command.
