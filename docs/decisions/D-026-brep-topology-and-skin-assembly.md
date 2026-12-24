# D-026: B-rep data structures, skin assembly and topology checks

- **Status:** accepted (maintainer approval delegated for P1-17)
- **Date:** 2026-12-23
- **Deciders:** project maintainer (delegated to the agent for P1-17)
- **Guide:** §17.4 assembly and export; §18.6 `tpms-brep` and `tpms-step`
  design; §18.8 P1-17; §20 `Brep`/`Shell`/`validate_shell`

## Context

P1-10 validated the periodic cut-plane layout graph, P1-15 added the dense
geometric error estimator and bounded refinement, and P1-16 fixed the
reference-oracle margin. P1-17 turns split quads and fitted edges/surfaces into
a B-rep with typed topology checks. No cap faces or box-edge segments exist
until P1-18, so the finite-cell skin boundary is open at the six cell faces
while the periodic skin on the cell torus is closed.

The task wording "skins form closed, consistently oriented shells" therefore
needs an explicit scope: P1-17 proves periodic closure of each skin component
and keeps a finite-cell boundary ledger for P1-18; the ordinary Euclidean
closed-shell check is implemented in the same validator for hand-built shells
and for the capped cell P1-18 will produce. Claiming finite Euclidean closure
before caps would be wrong. The same-resolution shared-edge rule in guide
§18.5 also needs a fixed-knot curve fit because the existing `fit_curve`
chooses knots per edge and P1-15's refinement is per patch.

## Decision

**Add the `tpms-brep` B-rep entity set and validator, assemble each level's
skin in the finite cell from canonical shared edges and vertices, validate the
two skins as closed oriented periodic shells with boundary copies preserved for
caps, and record the full Euclidean closedness check for capped/standalone
B-reps.**

- **Entities.** `Brep { vertices, edges, faces, shells }` with `Vertex {
  point }`, `Edge { start, end, curve }`, `EdgeUse { edge, forward }`, `Face {
  geometry, same_sense, edges }`, `FaceGeometry::BSpline(BSplineSurface)`, and
  `Shell { faces }`. IDs are zero-based `usize` indices. `same_sense` is stored
  explicitly so the STEP writer never flips orientation silently. P1-17 faces
  have one closed outer loop; multiple loops/planes are added with P1-18 caps.
- **Canonical assembly.** Interior curves are keyed by `(split face, side)`;
  boundary half-edges are keyed by `(layout edge, stored half, lattice shift)`
  so a shared midplane half is one curve while opposite outer cell-face copies
  stay distinct for the caps. Vertices are keyed by face centre, layout vertex
  image, or layout-edge midpoint image. Canonical coordinates are fixed by the
  key, quad boundary polylines are snapped to them, and all adjacent quads use
  the same fitted B-spline edge (reversed bitwise where the face loop runs the
  other way). `SplitLayout` structure and option ranges are validated before
  any fitting.
- **Global same-resolution fitting.** Add
  `tpms_fit::fit_curve_fixed_knots` (A13) around the existing A7/A9/A10 solve.
  Every canonical edge in a cell uses the same degree, control count, and
  symmetric dyadic clamped unit knot vector; starting at
  `FitOpts::min_control_points`, each global iteration adds two controls to
  every edge and refits every patch with the existing A11 solver, then
  evaluates the N5 dense geometric estimator on the four-times-denser grid.
  Accept only when every face meets `FitOpts::tolerance`; stop at the
  per-direction `max_control_points` or shortest edge sample count with a typed
  `ToleranceNotMet`. This intentionally does not call P1-15's per-patch
  refinement loop because shared edges must stay synchronized.
- **Orientation convention.** Layout faces run clockwise viewed from `+grad f`,
  so the split sample grid/patch natural normal is `-grad f`. For the lower
  skin `f = c - t` (`SkinSide::Minus`), solid lies toward `+grad f`, outward is
  `-grad f`, `same_sense = true`, and the split loop order is kept. For the
  upper skin `f = c + t` (`SkinSide::Plus`), outward is `+grad f`, `same_sense =
  false`, and every face loop is reversed. In both cases each boundary edge is
  traversed once in each direction across its two incident faces.
- **Two explicit topology checks.**
  - `validate_brep(&Brep) -> Result<BrepReport, BrepError>` is the Euclidean
    closed-shell check: finite vertices, valid endpoints and bitwise B-spline
    endpoint agreement, closed simple face loops, shell face coverage,
    connected shells, every edge used exactly twice in opposite directions, and
    per-shell even Euler characteristic `<= 2` with genus `(2 - chi) / 2`. It is
    the P1-18/STEP precondition and is tested on hand-built closed shells.
  - `validate_skin_assembly(&SkinAssembly) -> Result<SkinReport, BrepError>`
    validates finite structural integrity, requires each periodic edge group
    (lattice images identified) to be used twice in opposite directions,
    computes per-component periodic Euler characteristic/genus, and reports the
    finite `boundary_edges` and periodic vertex/edge classes. This is the P1-17
    "closed, consistently oriented skin shell" check modulo the cell torus.
    The finite `Brep` keeps outer boundary copies distinct so P1-18 can attach
    caps and then validate a closed Euclidean shell with `validate_brep`.
- **Dependencies and constraints.** `tpms-brep` depends only on `tpms-trace`
  and `tpms-fit` in the approved chain; no new external dependency, no `unsafe`,
  no `unwrap`/`expect`/panicking data indexing, no lint silencing, SPDX
  headers, documented public items, typed `BrepError` with `Display`/`Error` and
  no panics. No guide/`rust-toolchain.toml`/`tol.rs` edits. A13 is added because
  the fixed-knot fit is a new public B-spline helper even though it reuses A9.

## Consequences

- P1-17 supplies the B-rep entity model, skin geometry, canonical shared-edge
  identity, orientation tags, and reusable topology validators to P1-18/P1-19.
- The finite-cell skin B-rep is intentionally open at box faces; only the
  periodic skin closure is claimed in P1-17. P1-18 must attach caps to the
  recorded boundary edges and pass `validate_brep` before STEP export.
- Every edge curve in a skin has the same degree/control count/knot vector;
  adaptive per-edge resolution remains a later optimization (D-005) and would
  need reconciliation on shared edges.
- The validator is combinatorial/geometric at endpoints only; it does not
  independently check that B-spline interiors lie on the level set, that
  surfaces have no folds, or that caps have valid planar geometry. Those remain
  field/fit/P1-18 checks.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Claim finite Euclidean closed shells for skins now | The six box-face boundaries have no cap faces until P1-18; the honest check is periodic closure plus a boundary ledger. |
| Merge periodic boundary copies into one Euclidean edge | Opposite box faces are disjoint in the finite cell and caps need distinct boundary curves; geometry would not fit/shared-edge endpoints. |
| Use independent `fit_curve`/`fit_patch_refined` per patch | Knot vectors and control counts diverge between neighbours and opposite quad edges; shared edges would not be bit-identical. |
| Refine only failing patches | Breaks the guide §18.5 same-resolution rule and shared-edge identity; global +2 refinement is deterministic and keeps paired knots equal. |
| Store implicit orientation or flip faces in the STEP writer | Guide §18.6 requires explicit consistent orientation and the writer must never flip silently. |
| Return `bool` or panic on broken topology | Callers and tests need typed, recoverable diagnostics with shell/face/edge indices and counts. |
| Add caps in P1-17 | Cap-face construction from both skin section curves and box-edge segments is P1-18's task. |

## Revisit if

- P1-18 cap assembly cannot attach cleanly to `boundary_edges`/`EdgeUse`
  without changing the face representation (for example multiple loops or
  explicit outer/inner bounds).
- Global uniform edge refinement fails to reach the required fit tolerance
  within budget on the gyroid/P/D test cells.
- Fixed-knot LSQ conditioning or dyadic knot resolution proves inadequate for
  higher control counts or scaled cells.
