# Algorithm dossier: A4 - point evaluation on a curve or surface

Status: `implemented` (P1-11, 2026-12-22)
Used by: `tpms-fit::bspline`; guide tasks P1-11, P1-12, P1-14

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
- Exact degree-`p` polynomial reproduction: control points sampled from the polar
  blossom at knot arguments reproduce degree-`p` curve and tensor-product surface
  polynomials within `1e-12` (`curve_polynomial_reproduction_is_exact`,
  `surface_polynomial_reproduction_is_exact`).
- Greville abscissae: control points sampled at Greville abscissae reproduce affine
  (linear) polynomials within `1e-12` for curves and surfaces
  (`greville_control_points_reproduce_affine_polynomials`). The pipeline's
  "Greville abscissae of a degree-`p` polynomial" wording is exact only for affine
  polynomials; higher-degree exactness is covered by the blossom test above.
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

Implemented in `crates/tpms-fit/src/bspline.rs`: `eval_curve_const`,
`eval_curve`, `eval_curve_derivs`, `eval_surface_const`, `eval_surface`,
`eval_surface_first_derivs_const` and `eval_surface_first_derivs`, with const-generic
degree dispatch, active control-window slices and fixed accumulation order. The
validated curve/surface types (`BSplineCurve`, `BSplineSurface`, `ControlGrid`) keep
private fields with checked constructors and getters, as recorded in the P1-11 task
card. Tests in `crates/tpms-fit/tests/bspline.rs` (23 passed, 0 failed) cover
recursive/de Boor oracles, exact blossom polynomial reproduction, Greville affine
reproduction, affine invariance, clamped endpoint interpolation, curve/surface
derivatives, A13 nets, edge cases, typed errors and SciPy values/derivatives.

Benchmark run 2026-12-22: `cargo run --release -p tpms-fit --example bspline_bench`
(`RUSTC_WRAPPER` unset, `CARGO_BUILD_JOBS=3`), best of three runs. Curve rows use
200,000 seeded point calls per case; surface rows use 200,000 point calls and 50,000
first-derivative calls per case. Times are ns per call. Speedups are against de Boor
point recursion and recursive basis evaluation; derivative `FD` is a central
difference with `h = 1e-6`.

Curve points:

| degree | `n_ctrl` | A4 ns | de Boor ns | recursive ns | vs de Boor | vs recursive |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 2 | 9.601 | 11.572 | 30.091 | 1.21x | 3.13x |
| 1 | 5 | 17.379 | 20.199 | 39.552 | 1.16x | 2.28x |
| 1 | 13 | 23.929 | 26.409 | 45.855 | 1.10x | 1.92x |
| 3 | 4 | 24.356 | 32.494 | 114.971 | 1.33x | 4.72x |
| 3 | 7 | 29.553 | 35.732 | 206.813 | 1.21x | 7.00x |
| 3 | 15 | 35.824 | 37.353 | 238.560 | 1.04x | 6.66x |
| 5 | 6 | 40.910 | 54.676 | 522.989 | 1.34x | 12.78x |
| 5 | 9 | 49.871 | 62.974 | 1063.216 | 1.26x | 21.32x |
| 5 | 17 | 55.642 | 69.695 | 1425.038 | 1.25x | 25.61x |

Surface points and first derivatives:

| degrees | grid | point ns | de Boor ns | recursive point ns | deriv ns | recursive deriv ns | FD deriv ns | vs de Boor | vs recursive point | vs recursive deriv | vs FD deriv |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| (1,1) | 2x2 | 19.691 | 44.005 | 59.224 | 31.642 | 149.086 | 104.898 | 2.23x | 3.01x | 4.71x | 3.32x |
| (1,1) | 7x7 | 34.468 | 133.168 | 86.784 | 50.824 | 210.278 | 133.058 | 3.86x | 2.52x | 4.14x | 2.62x |
| (1,1) | 16x16 | 51.663 | 306.176 | 101.190 | 63.382 | 226.864 | 205.296 | 5.93x | 1.96x | 3.58x | 3.24x |
| (3,3) | 4x4 | 54.288 | 153.047 | 258.171 | 182.388 | 624.138 | 280.576 | 2.82x | 4.76x | 3.42x | 1.54x |
| (3,3) | 7x7 | 68.056 | 275.432 | 443.998 | 198.546 | 1051.660 | 300.186 | 4.05x | 6.52x | 5.30x | 1.51x |
| (3,3) | 16x16 | 81.302 | 597.515 | 513.399 | 212.284 | 1134.512 | 343.234 | 7.35x | 6.31x | 5.34x | 1.62x |
| (5,5) | 6x6 | 96.408 | 412.616 | 1075.045 | 284.102 | 2348.818 | 500.630 | 4.28x | 11.15x | 8.27x | 1.76x |
| (5,5) | 7x7 | 98.152 | 465.404 | 1507.335 | 298.590 | 3229.886 | 474.598 | 4.74x | 15.36x | 10.82x | 1.59x |
| (5,5) | 16x16 | 119.289 | 1024.874 | 2799.892 | 353.198 | 5820.166 | 602.270 | 8.59x | 23.47x | 16.48x | 1.71x |

A4 point evaluation wins `1.04x-1.34x` against de Boor on curves and
`2.23x-8.59x` on surfaces; against the recursive basis it wins `1.92x-25.61x` on
curves and `1.96x-23.47x` on surfaces. Surface first derivatives win `3.42x-16.48x`
against the recursive oracle and `1.51x-3.32x` against finite differences. No
alternative beats A4 by the `1.5x` threshold with identical accuracy; finite
differences are retained only as a test oracle (`1e-6` relative) and are not used for
tangents. Measured accuracy: all polynomial reproduction, affine invariance and
endpoint interpolation checks passed at `1e-12`; SciPy positions passed at `1e-12`
and derivatives at `1e-10`; no test failure or non-finite value was observed.

Machine block (manual collection: `cargo xtask env` does not exist in this repository;
deviation recorded in the task card): Windows 10 Pro `10.0.19045` 64-bit; Intel Core
i7-10510U (4 cores / 8 logical, 1.80 GHz); TIMI RedmiBook 14, 7.8 GiB RAM; `rustc`
1.100.1 (`20ddd0171`, 2026-11-25, `x86_64-pc-windows-msvc`, LLVM 23.1.5); `cargo`
1.100.1 (`3acc79c0c`, 2026-11-05).

## Approval

Approved by the maintainer on 2026-12-22 as drafted (dossier written
2026-12-22). Production implementation and benchmark are P1-11.
