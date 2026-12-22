# Algorithm dossier: A4 - point evaluation on a curve or surface

Status: `draft` (awaiting maintainer approval)
Used by: planned `tpms-fit::bspline` (curve/surface evaluation, derivatives, fit error
checks); guide tasks P1-11, P1-12, P1-14

## Purpose

Evaluate a B-spline curve point and a tensor-product B-spline surface point (and first
derivatives) from basis values, deterministically and without heap allocation in the
hot path.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Algorithms A3.1 (curve point) and A3.5
(surface point); derivative evaluation uses A3 basis derivatives (pipeline §20 A4,
§21 A4). Control-point layouts follow the guide §20 `BSplineCurve { degree, knots,
ctrl: Vec<[f64; 3]> }` and `BSplineSurface { deg_u, deg_v, knots_u, knots_v, ctrl:
Grid<[f64; 3]> }` contracts.

## Interface

Proposed internal contract on validated curves/surfaces:

- `eval_curve(curve, u) -> Result<[f64; 3], SplineError>`: point at `u`.
- `eval_surface(surface, u, v) -> Result<[f64; 3], SplineError>`: point at `(u, v)`.
- `eval_surface_first_derivs(surface, u, v) -> Result<SurfaceFirstDerivs, SplineError>`:
  returns `{ point, du, dv }` ([f64; 3] each). Curve derivatives use the same A3 table
  when needed by P1-12.
- Inputs: validated curve/surface with finite control points, degrees 1 to 5 in each
  parameter direction, nondecreasing knots with non-empty end spans, and finite
  parameters inside `[U_p, U_(n+1)]` / `[V_q, V_(m+1)]`.
- Postconditions: finite 3D coordinates; deterministic scalar reduction order; no
  allocation; endpoint/axis conventions as in A1-A3.
- Errors (typed): non-finite or out-of-domain parameter, invalid knot/control data at
  construction, unsupported degree. The public fitting/evaluation boundary maps these to
  the crate's typed error; internals never call `unwrap`/`expect` or panic on
  data-dependent indexing.

## Pseudocode

Curve point (A3.1):

1. Find `span` with A1.
2. Compute `N[0..=p]` with A2.
3. Set accumulator `P = [0.0; 3]`.
4. For `r = 0..=p`: `i = span - p + r`; for coordinate `c = 0..3`:
   `P[c] += N[r] * ctrl[i][c]`.
5. Return `P`.

Surface point (A3.5):

1. Find `span_u`, `span_v` with A1.
2. Compute `bu[0..=p]` and `bv[0..=q]` with A2.
3. Set accumulator `P = [0.0; 3]`.
4. For `r = 0..=p`: `iu = span_u - p + r`; for `s = 0..=q`: `iv = span_v - q + s`;
   `w = bu[r] * bv[s]`; for `c = 0..3`: `P[c] += w * ctrl[iu][iv][c]`.
5. Return `P`.

Surface first derivatives:

1. Find both spans with A1; compute `ders_u` and `ders_v` with A3 for order 1.
2. In the same `r = 0..=p`, `s = 0..=q`, then `c = 0..3` loop, accumulate
   `P[c] += du0[r] * dv0[s] * ctrl[c]`,
   `dPdu[c] += du1[r] * dv0[s] * ctrl[c]`,
   `dPdv[c] += du0[r] * dv1[s] * ctrl[c]`.
3. Return `{ point, du, dv }`.

No recursion; accumulation order is fixed as written for the deterministic tier.

## Complexity

- Curve point: basis `O(p^2)` plus contraction `O((p + 1) * 3)`; zero allocations.
- Surface point: basis `O(p^2 + q^2)` plus tensor contraction `O((p + 1)(q + 1) * 3)`;
  zero allocations; only stack arrays of fixed maximum size.
- Surface first derivatives: same order as point evaluation with three accumulators.
- Memory beyond the returned 3-vectors is `O(p + q + (p + 1)(q + 1))` fixed stack.

## Numerical notes

- Positions are convex combinations of the active control points because A2 values are
  non-negative and sum to one; this avoids amplification by the basis, though the
  control-point coordinates themselves can still cancel geometrically.
- Derivatives use signed A3 weights and scale with the inverse knot spans; on uneven
  knot vectors derivative magnitudes can be large (test spacing ratio `1e6`).
- Repeated knots and the upper domain end use the A1 span and right-open convention;
  repeated-knot basis values are finite because A2/A3 guard exact-zero denominators.
- Edge cases: minimal control count, degree 1 (piecewise linear), degree 5, repeated
  interior knots, both domain ends, one-axis evaluation in a tensor-product patch,
  uneven spacing, and controls with large/small but finite magnitudes.
- No fused multiply-add or reassociation; the same inputs and validated data give
  bit-identical results across runs on the deterministic tier.

## Chosen variant and rejected alternatives

- **Chosen:** basis values from A2/A3 followed by a direct dot product over the active
  `(p + 1)` or `(p + 1)(q + 1)` control block. Reuses the basis across x, y, z and
  derivatives, is stack-only and matches the GPU shader shape (A14).
- **Rejected: de Boor point recursion per call.** Same order of cost for points, gives
  no reusable basis for derivatives, and is kept only as the independent test oracle.
- **Rejected: dense precomputed basis grid per patch.** Memory-heavy and allocated per
  curve/surface; reserved for the separate grid-evaluation path A5.
- **Rejected: finite differences for tangents.** Loses accuracy and costs extra
  evaluations; A3 is used instead.

## Precision tier and tolerance

Deterministic tier: scalar non-fused `f64`, fixed reduction order per pseudocode.
Required tolerances from pipeline §21: A4 polynomial reproduction, affine invariance and
clamped end-point interpolation at `1e-12`; SciPy fixture positions at `1e-12` and
derivatives at `1e-10`. No runtime tolerance or `tol.rs` value is used or changed.

## Test oracles and invariants

- Independent slow recursive Cox-de Boor tensor basis and recursive derivative oracle;
  independent de Boor point recursion at random parameters, knots and both ends;
  seeded property tests.
- Polynomial reproduction: control points sampled at the Greville abscissae of a
  degree-`p` polynomial reproduce it exactly within `1e-12` (curve and surface).
- Affine invariance: translating or scaling control points moves or scales the evaluated
  point and derivatives identically within `1e-12`.
- End-point interpolation for clamped knots within `1e-12`; degrees 1 to 5; minimal
  control count; repeated interior knots; uneven spacing; curve and surface cases.
- SciPy fixture values (`1e-12`) and first/second derivatives (`1e-10`); typed parameter
  errors; deterministic repeat; no panics.

## Benchmark plan

Curve cases at degrees 1, 3, 5 with control counts `p+1`, `p+4`, `p+12`; surface cases
at degree pairs `(1,1)`, `(3,3)`, `(5,5)` with control grids from minimal up to `16x16`;
200,000 seeded point calls and 50,000 derivative calls per case, best of three runs;
baseline de Boor point recursion and recursive basis; machine block from `cargo xtask
env`. Keep A4 unless an alternative (for example A6 or a SIMD fast tier) wins by at
least 1.5x in a profiled hot path with identical accuracy within the stated tolerances.

## Results

Not yet implemented; production benchmark pending. The D-020 spike prototype measured
the same A1-A4 shape on a `7x7` bicubic patch: custom point `62.8-71.1 ns` and first
derivatives `126.2-144.4 ns` per call (best of three on the development laptop). Those
are feasibility numbers in `docs/reports/P1-11-bspline-core-spike.md`, not an A4
benchmark.

## Approval

Pending maintainer approval (dossier written 2026-12-22, status `draft`).
