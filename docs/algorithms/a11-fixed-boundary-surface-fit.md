# Algorithm dossier: A11 - fixed-boundary surface fit with separable banded solve

Status: `implemented` (2026-12-23, P1-14; approved 2026-12-23 before production code)
Used by: `tpms-fit::surface`; guide tasks P1-14
Decision: [D-023](../decisions/D-023-fixed-boundary-surface-fit.md)

## Purpose

Fit a tensor-product B-spline surface to a uniform sample grid while copying
four supplied boundary curves' control points bitwise into the surface
boundary rows and columns, solving only the interior controls with two small
banded least-squares systems in deterministic scalar `f64`.

## Source

Piegl and Tiller, *The NURBS Book*, 2nd ed., Chapter 9 (least-squares curve and
tensor-product surface approximation; normal equations and banded structure);
guide §18.5 "Surface fitting with fixed boundaries" and §20 `tpms-fit` API;
pipeline §20 A11 and §21 A11; the fixed-boundary separable fit precedent in
`experiments/p1-11-bspline-spike/src/main.rs` (`fit_patch`); D-018/D-022
boundary order and D-021 curve-fit/A9/A10 kernels.

## Interface

- Public entry:
  `fit_patch(g: &SampleGrid, edges: &PatchEdges, s: &SurfaceSpec, o: &FitOpts)
  -> Result<(BSplineSurface, FitReport), FitError>`.
- `PatchEdges { c0, c1, d0, d1: BSplineCurve }` in D-018/D-022 order and
  direction: `c0` is `u` at `v = 0`, `c1` is `u` at `v = 1`, `d0` is `v` at
  `u = 0`, `d1` is `v` at `u = 1`; `c0`/`d0` start at corner 0 `(u=0, v=0)` and
  all four curves run in increasing parameter direction.
- `FitReport` extends D-021 with `worst_parameter_v`; `worst_parameter` is `u`
  and `worst_parameter_v` is `v` for a surface (both `0.0` for a curve's
  second field). `control_points = rows * cols`, `iterations = 1`.
- Preconditions (validated in this order before arithmetic):
  `FitOpts` valid by D-021 (`UnsupportedDegree`, `InvalidTolerance`,
  `InvalidControlPointBounds`); sample grid `nu >= 2`, `nv >= 2`, checked
  `nu * nv == points.len()` (`InvalidSampleGrid`) and all grid points finite
  (`NonFinitePoint`); each edge degree equals `opts.degree`
  (`EdgeDegreeMismatch`); paired control counts equal for `c0`/`c1` and
  `d0`/`d1` (`EdgeControlCountMismatch`); paired knots bitwise equal
  (`EdgeKnotMismatch`); all four curves clamped to exact `[0, 1]`
  (`EdgeNotClamped`); all four corners (edge endpoints and grid corners)
  bitwise equal (`CornerMismatch`). `FitOpts::parameterization`,
  `min_control_points`, `max_control_points` are validated but not used by
  P1-14; `s` is accepted for the guide signature and not evaluated until
  P1-15/N5.
- Postconditions on success: `BSplineSurface` validates (`deg_u = deg_v =
  opts.degree`, `knots_u = c0.knots`, `knots_v = d0.knots`, control grid
  `n_u x n_v`); every boundary control point is bit-identical to the supplied
  curve control point; all four surface corners are bit-identical to the
  supplied/grid corners; interior controls solve the separable least-squares
  normal equations; `FitReport` contains the achieved Euclidean errors over all
  `nu * nv` grid points and the first row-major worst `(u, v)`; achieved
  `max_error <= opts.tolerance` or the call returns
  `FitError::ToleranceNotMet { report }` with no surface.
- Error cases: the typed `FitError` variants above, existing spline errors,
  A9/A10 banded matrix errors, and `NonFiniteError { sample }` for non-finite
  residual/error accumulation. No `unwrap`/`expect`/panicking data-dependent
  indexing, no `unsafe`, no new dependency.

## Pseudocode

1. Validate options (D-021 rules), then grid dimensions/finiteness, then edge
   degrees, paired control counts, paired bitwise knots, clamping, and bitwise
   corners against grid corners in the fixed order of D-023.
2. Set `n_u = c0.ctrl().len()`, `n_v = d0.ctrl().len()`,
   `p = opts.degree`, `mu = n_u - 2`, `mv = n_v - 2`; copy
   `knots_u = c0.knots().to_vec()`, `knots_v = d0.knots().to_vec()`.
3. Allocate `ctrl = zeros(n_u * n_v)`. Copy `c0` into column `v = 0`, `c1`
   into column `v = n_v - 1`, `d0` into row `u = 0`, `d1` into row
   `u = n_u - 1` bitwise; the validated equal corners coincide.
4. If `mu > 0` and `mv > 0`:
   - Build `G_u` as a lower-banded `mu x mu` matrix by summing active
     interior basis products over the `nu` uniform `u` samples; half-bandwidth
     `p.min(mu - 1)`. Build `G_v` analogously over the `nv` uniform `v`
     samples. Basis windows come from A1/A2 (`find_span_core`,
     `basis_funs_fast`); accumulation uses the A9 banded layout and checks all
     indices.
   - Factor both Gram matrices once with A9/A10 `banded_cholesky_factor`
     (including the `1e-12` pivot-ratio guard).
   - Stream every grid sample `(i, j)` in row-major order. Compute the active
     `u` and `v` basis windows, form the fixed-boundary contribution as the sum
     over active controls whose `(a, b)` is on a boundary (`a == 0 || a == n_u
     - 1 || b == 0 || b == n_v - 1`, each once), and form `R_ij = Q_ij -
     fixed`. Check all three residual coordinates finite. Accumulate
     `H[a-1][b-1][coord] += Bu[i,a] * Bv[j,b] * R_ij[coord]` for active
     interior `a, b`; no full `R` grid or dense basis matrix is stored.
   - For each coordinate `c = 0..3`: for each interior column `b = 0..mv`,
     solve `G_u z = H[:, b, c]` with the one `G_u` factor and store `Z`; then
     for each interior row `a = 0..mu`, solve `G_v x = Z[a, :, c]^T` with the
     one `G_v` factor and write `ctrl[a+1][b+1][c] = x[b]`. Reuse work buffers;
     checked solution entries must be finite.
5. If `mu == 0` or `mv == 0`, skip step 4: all controls are boundary rows or
   columns and the surface is fully fixed by the supplied edges.
6. Wrap `ctrl` with `ControlGrid::new(n_u, n_v, ctrl)` and validate
   `BSplineSurface::new(p, p, knots_u, knots_v, grid)`, mapping failures to
   `FitError::Spline`.
7. Evaluate the surface with A4 `eval_surface` at every uniform sample
   parameter `(u_i, v_j)`, in row-major order; compute Euclidean error with the
   scaling-safe `chord_distance`; require every error and the running sum
   finite (`NonFiniteError { sample }`); track maximum (first strict `>`),
   first worst `(u_i, v_j)`, sum, and `control_points = n_u * n_v`,
   `iterations = 1`, mean over `nu * nv` points.
8. If `report.max_error <= opts.tolerance`, return `(surface, report)`;
   otherwise return `FitError::ToleranceNotMet { report }`.

No recursion. Every loop is bounded by validated grid/edge dimensions and every
indexed access is checked or proven in range via checked arithmetic.

## Complexity

Let `N = nu`, `M = nv`, control counts `n = n_u`, `m = n_v`, interior counts
`mu = n - 2`, `mv = m - 2`, and `p` the degree (`p` and `q` in pipeline A11
notation; P1-14 uses `p = q = opts.degree`).

- Time: Gram assembly `O(N p^2 + M p^2)`; factorization `O((mu + mv) p^2)`
  (pipeline `O(nu p^2 + nv q^2)`); residual/RHS streaming and final report
  `O(N M (p + 1)^2)` because each sample touches the active `(p+1) x (p+1)`
  basis block; solves `O(3 mv mu p + 3 mu mv p) = O(mu mv p)` with each factor
  reused for every column/row and all three coordinates (pipeline factor once
  then `O(n p)` per right-hand side). It avoids forming or solving one
  global sparse system over all interior controls; the tensor structure turns
  one huge system into two small banded systems.
- Memory: `O(mu * (p+1) + mv * (p+1))` banded factors/Gram matrices,
  `O(mu * mv)` RHS/intermediate/control grid, and stack `MAX_BASIS` basis
  windows per sample; no `N x M x n x m` tensor and no full residual/basis
  matrices. The sample grid itself is caller-owned.
- Hot path allocation: per-call allocations are bounded by the two Gram
  matrices, factors, RHS/intermediate/control vectors and reused solve work
  buffers; no allocation inside the per-sample or per-coordinate inner loops.

## Numerical notes

- Clamped unit-domain curves are required so endpoint basis functions are
  exact Kronecker deltas; copying boundary control points into a surface
  row/column then reproduces each supplied curve bitwise at its boundary. A
  non-clamped or shifted-domain curve would require a different boundary
  conversion and is rejected.
- The two Gram matrices are symmetric positive semi-definite normal matrices of
  small bandwidth `min(p, interior - 1)`; they are factored with the same A9
  banded Cholesky and A10 `min_diag / max_diag >= 1e-12` guard as curve fitting.
  If the uniform sample grid does not touch some active interior basis function
  (for example too few samples, an empty interior span, or unsupported
  high-multiplicity knots), the guard returns `NotPositiveDefinite` or
  `IllConditioned` instead of a noisy solution.
- The fixed-boundary contribution is subtracted from every sample using the
  active `(p+1) x (p+1)` basis block, not by evaluating the four edges
  separately, so overlapping corner controls are counted exactly once and
  residual assembly is consistent with the full tensor-product basis.
- All arithmetic is deterministic scalar non-fused `f64` in fixed loop order;
  no FMA, reassociation, parallel reduction, or unordered iteration is used.
  Index/size arithmetic is checked and overflows return `IndexOverflow` or a
  typed grid error. Non-finite points, residuals, errors and sums return typed
  errors instead of propagating NaN/infinity.
- Tolerances and comparisons: boundary/corner equality is bitwise
  (`to_bits`), knot pair equality is bitwise, clamping uses exact `0.0`/`1.0`
  values, tolerance acceptance is `<= opts.tolerance` in input-coordinate
  Euclidean units. No `tol.rs` value, `rust-toolchain.toml`, or guide file is
  changed.
- The fit report is measured on the supplied sample grid, including boundary
  samples. It does not claim a dense/continuous distance or level-set
  geometric error; P1-15/N5 will add the four-times-denser grid estimator
  `abs(f(S)-c)/abs(grad f(S))` with the field `SurfaceSpec` and a refinement
  budget.

## Chosen variant and rejected alternatives

- **Chosen:** copy fixed boundary controls bitwise from clamped unit-domain
  edge curves, subtract their active-block contribution from every sample,
  assemble `G_u = Bu_int^T Bu_int`, `G_v = Bv_int^T Bv_int` and
  `H = Bu_int^T R Bv_int`, factor each banded Gram matrix once with A9/A10,
  and reuse each factor across columns/rows and all three coordinates. This
  matches guide §18.5 and pipeline A11 and reuses the tested P1-12 kernels.
- **Rejected: one global sparse least-squares system over all interior
  controls.** The tensor-product normal matrix is a Kronecker product; a
  global sparse solve discards separability and costs more, explicitly the
  rejected alternative in pipeline A11.
- **Rejected: store dense basis/design matrices `Bu`, `Bv` and the full residual
  grid.** The active basis window has at most `p+1 <= 6` entries per sample;
  dense matrices waste memory and make large sample grids costly. Streaming the
  active block computes residuals and RHS directly.
- **Rejected: recompute or refit boundary curves from the sample grid inside
  `fit_patch`.** That would break the bit-identical boundary contract and
  shared-edge watertightness; the caller supplies the exact fitted curves.
- **Rejected: a new `SurfaceFitReport` or pair-typed worst parameter.** Guide
  §20 fixes `FitReport`; adding `worst_parameter_v` preserves curve callers and
  still reports both surface coordinates.
- **Rejected: treating `FitOpts::tolerance` as advisory and returning `Ok` with
  an over-tolerance report.** The D-021 contract returns `ToleranceNotMet {
  report }`; P1-14 does the same for its one fit so a bad patch is not silently
  accepted.

## Precision tier and tolerance

Deterministic scalar `f64` tier with fixed loop order and no fused operations.
Boundary control points are exact copies from the accepted curves; corners are
exact copies validated bitwise; known-surface recovery is tested at `1e-10`
for interior controls (pipeline §21 A11). Report error comparisons in tests use
independent recursive Cox-de Boor evaluation and dense reference solves.
Absolute sample-grid tolerance is `FitOpts::tolerance` (default `1e-3`); no
tolerance constant is changed.

## Test oracles and invariants

- **Independent recursive basis/dense reference oracle.** Test code implements
  recursive Cox-de Boor basis values (independent of A1/A2), builds dense
  `Bu`/`Bv` matrices, full boundary contribution/residual and Gram systems,
  and solves the two small dense normal systems by an independent Gaussian
  elimination/Cholesky reference; compares production interior controls to
  `1e-10` and report errors/worst location to the independent evaluation.
- **Known-surface recovery.** Sample a known tensor-product B-spline surface
  (clamped cubic with interior knots) on a uniform grid; build `PatchEdges`
  from its boundary control rows/columns; `fit_patch` returns boundary
  controls bit-identical to every supplied curve (including `-0.0` bit checks),
  corners interpolated exactly, interior controls within `1e-10` of the known
  net, `control_points = n_u * n_v`, `iterations = 1`, report matching an
  independent recomputation and deterministic repeat.
- **Curved analytic patch (spike geometry).** Use a non-planar patch similar to
  the P1-11 spike, fit each boundary polyline with P1-12 `fit_curve`, then fit
  the patch; compare all interior controls and report to the independent
  dense reference, cover degrees 1 to 5 and minimal control counts including
  the no-interior (degree 1, 2x2) case, and test an axis-aligned planar patch.
- **Watertight neighbours.** Two adjacent patches sharing one boundary curve
  (the left patch's `d1` cloned as the right patch's `d0`) produce
  bit-identical shared surface control points and exact shared corner values.
- **Tolerance/report contract.** A coarse fit that cannot meet a tiny tolerance
  returns `ToleranceNotMet { report }` with finite achieved max/mean, control
  count, `iterations = 1`, and 2D worst parameter in `[0, 1]`; a sufficiently
  loose tolerance returns the surface and the same achieved report. Curve
  tests assert `worst_parameter_v == 0.0`.
- **Typed failures and validation order.** Cover invalid options, invalid grid
  dimensions/length/overflow, non-finite grid points, edge degree mismatch,
  paired control-count mismatch, paired knot mismatch (bitwise), non-clamped
  curves, all four corner mismatches including `-0.0` versus `0.0`, singular
  unsupported-basis grids triggering the A10 guard, and `Display`/`Error`
  source behavior for all variants; determinism and no new dependency are
  checked by the gate/architecture tests.
- **Test location note.** Public `fit_patch` tests live in `tpms-engine` tests
  because constructing `SurfaceSpec` needs a `tpms_field::Field`; `tpms-fit`
  keeps only its allowed `tpms-trace` dependency and the architecture test
  scans dev dependencies too.

## Benchmark plan

No release benchmark is required for P1-14: acceptance is deterministic
correctness and exact-boundary/reference-oracle behavior, matching P1-06 to
P1-13. The known/curved test patches and any gyroid-like multi-patch fit report
their debug test timing and achieved errors; a later P1-15 end-to-end
sampling/fitting benchmark will measure factor reuse versus a dense/global
baseline if a faster variant is proposed. Machine block is the manual block
recorded in `docs/tasks/P1-14.md` because `cargo xtask env` does not exist.

## Results

P1-14 implemented in `crates/tpms-fit/src/surface.rs` with re-exports from
`crates/tpms-fit/src/lib.rs`, `FitReport::worst_parameter_v` and the seven new
typed `FitError` variants in `crates/tpms-fit/src/fit.rs`, and supporting
`pub(crate)` basis/band/validation helpers shared with the curve fit. No new
product dependency, no `unsafe`, no `unwrap`/`expect`/panicking data-dependent
indexing and no lint silencing.

- **Implementation** - `PatchEdges { c0, c1, d0, d1 }`,
  `fit_patch(g, edges, s, o)`, validation order options -> grid -> non-finite
  points -> edge degrees -> paired control counts -> paired bitwise knots ->
  clamped exact `[0, 1]` -> bitwise corners, bitwise boundary copy, `G_u`/`G_v`
  banded Gram assembly and one A9/A10 factor each, streaming fixed-boundary
  subtraction and RHS accumulation, coordinate/column/row reuse of the two
  factors, skip when `mu == 0` or `mv == 0`, row-major report evaluation over
  all `nu * nv` samples and `ToleranceNotMet { report }` when `max_error >
  tolerance`. `crates/tpms-engine/Cargo.toml` adds only dev-dependencies on
  `tpms-field`, `tpms-fit` and `tpms-trace` (internal workspace paths;
  `Cargo.lock` records the three local edges).
- **Tests** - new `crates/tpms-engine/tests/fit_patch.rs` with 14 integration
  tests: independent recursive Cox-de Boor basis tables and dense Gaussian
  elimination reference; known-surface recovery for degrees 1..=5 (`n_u =
  degree + 3`, `n_v = degree + 4`, 17x19 grid) with boundary copy bitwise,
  interior controls within `1e-10` of the known net and dense oracle, report
  within `1e-10`/`1e-12`, and bitwise-deterministic repeat; non-exact
  asymmetric interior bump target at 14x16 for degrees 1..=5 matching the dense
  oracle controls/report/worst `(u, v)`; degree-1 2x2 no-interior case (four
  controls, `-0.0` boundary bit preserved, `worst_parameter_v = 0.0`);
  single-displaced-sample report test (exact max/mean, worst `(0.5, 1/3)`,
  loose tolerance returns the surface, tight tolerance returns
  `ToleranceNotMet` with the identical report); watertight adjacent cubic
  patches sharing one cloned edge curve with bit-identical shared controls; and
  gyroid test-cell 48 quads at 9x9 with degree-3 uniform clamped boundary
  controls taken from the grid boundary samples, tolerance 0.25: all 48 quads
  fit, report `control_points = 81`, `iterations = 1`, maximum error
  `1.318641e-1` at `(u, v) = (0.875, 1.0)`. Typed-failure tests cover validation
  order, invalid options/grid/length/overflow, non-finite points, all four edge
  degree/control-count/knot/clamping errors, `-0.0` vs `0.0` knots and corners,
  all four corners, singular degree-3 fixed-basis 2x2 grid returning
  `NotPositiveDefinite { index: 0 }`, `Display`/`Error::source` for every new
  variant, and `FitOpts`/grid checks preceding edge checks.
- **Test runs** - `cargo test -p tpms-fit`: 46 passed (9 unit + 23 B-spline +
  14 fit), 0 failed, 0 ignored; `cargo test -p tpms-engine --test fit_patch`:
  14 passed, 0 failed, 0 ignored; workspace gate: 283 tests passed, 0 skipped.
- **Gate and docs** - `cargo xtask check --full` (2026-12-23): 6 stages PASS
  (fmt, clippy, test 283 passed / 0 skipped, spdx 62 files, deny, doc).
  `cargo xtask docs`: PASS, 130 HTML pages; independent relative href scan
  checked 2,175 links with 0 broken (site-root paths excluded). CI, docs
  workflow and live-site evidence are recorded in `docs/tasks/P1-14.md`.

## Machine block (manual, 2026-12-23)

`cargo xtask env` does not exist in this repository, so the machine block was
collected manually from `rustc -Vv`, `cargo --version` and CIM queries:

- `rustc 1.100.1 (20ddd0171 2026-11-25)`, commit hash
  `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, commit date `2026-11-25`, host
  `x86_64-pc-windows-msvc`, LLVM `23.1.5`
- `cargo 1.100.1 (3acc79c0c 2026-11-05)`
- Intel Core i7-10510U CPU @ 1.80 GHz, 4 cores / 8 logical processors
- 8,412,450,816 bytes RAM (7.83 GiB)
- Microsoft Windows 10 Pro, version 10.0.19045, build 19045, 64-bit

## Approval

Approved by the maintainer on 2026-12-23 as drafted (delegated to the agent for
P1-14); production implementation and verification followed in P1-14.
