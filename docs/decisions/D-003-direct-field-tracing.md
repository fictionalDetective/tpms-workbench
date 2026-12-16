# D-003: Direct-from-field patch tracing, never mesh-to-NURBS

- **Status:** accepted
- **Date:** 2026-12-16
- **Deciders:** project maintainer
- **Guide:** §17.1–17.5 (Phase 1 geometry spike), §9.5 (ADR-003)

## Context

A TPMS is defined exactly: an implicit function `f(x, y, z)` and a level constant `c`.
The surface is `f = c`. Everything the user wants — a watertight solid in STEP — is a
question of how that implicit definition becomes B-rep geometry.

The widely available shortcut is to mesh the surface (marching cubes, dual contouring)
and then convert the mesh to NURBS. It is easy, it is library-supported, and it produces
geometry that is qualitatively worse: error controlled by tessellation density rather
than by the field, visible faceting where the fitter does not converge, non-watertight
shells that need repair, and files far larger than the surface deserves.

The field also gives something a mesh cannot: a computable distance from any candidate
point to the true surface, `|f(p) - c| / |grad f(p)|`.

## Decision

Geometry is produced **directly from the field**. The product path is:

1. **Field** (`tpms-field`): AST, analytic gradient by symbolic differentiation, `f64`.
2. **Trace** (`tpms-trace`): seed a plane grid over a patch domain, then Newton-project

   ```
   p_next = p - (f(p) - c) * grad f(p) / dot(grad f(p), grad f(p))
   ```

   until `|f - c| / |grad f|` is below tolerance. Reject patches where `|grad f|` is near
   zero or the projection folds.
3. **Fit** (`tpms-fit`): cubic tensor-product B-splines, samples parameterised by grid
   coordinates, least squares solved banded/sparse (`faer`), never dense. **Boundary
   curves are fitted first and neighbouring patches share identical boundary control
   points**, so the shell is watertight by construction.
4. **Assemble** (`tpms-brep`): vertices, edges, faces, shells; sheet TPMS fitted as
   `f = +t` and `f = -t`, capped at the cell boundary. No shelling, no offsetting.
5. **Export** (`tpms-step`): STEP AP242, `B_SPLINE_SURFACE_WITH_KNOTS`, advanced faces,
   closed shell, manifold solid.

No mesh is produced in the product path at all. There is no mesh-to-NURBS stage to
enable, configure, or fall back to.

Error control is a field measurement, not an inspection: evaluate the fitted surface on
a denser grid, and where `|f(S(u,v)) - c| / |grad f|` exceeds tolerance, insert knots in
the worst region and refit, stopping at a control-point budget and reporting the achieved
error.

## Consequences

- Fit error is stated in the units the user cares about (distance to the true surface)
  and is bounded by tolerance rather than by a tessellation setting.
- Watertightness comes from construction, which removes the sewing step and its failure
  modes.
- We own the fitter, the topology and the STEP writer. Each is a place to be wrong, and
  each needs an oracle: finite-difference gradients, field-residual checks on output
  points, boundary control-point equality to machine precision, FreeCAD import as a
  validity check, and a commercial kernel as the second opinion.
- Degenerate regions (near-zero gradient, folds) are rejected rather than patched, so a
  patch grid may need refinement on some families. **The fallback is a finer patch grid,
  not a mesh.** Changing that requires a new decision record with measured evidence.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Marching cubes → mesh → NURBS | Error set by tessellation density; non-watertight results needing repair; file size; the field's exactness is discarded and then approximated |
| Marching cubes → STL only | Not CAD geometry: no analytic surfaces, no valid solid, unusable for downstream modelling |
| Per-face refit of a mesh | Inherits every mesh problem and adds a fitting stage with no error measure |
| NURBS-first authoring with an implicit approximation | Inverts the source of truth: the exact field is the specification, and the UI is built around editing it |
