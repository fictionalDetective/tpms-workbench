# D-027: Planar cap faces, box-edge segments and closed sheet cells

- **Status:** accepted (maintainer approval delegated for P1-18)
- **Date:** 2026-12-25
- **Deciders:** project maintainer (delegated to the agent for P1-18)
- **Guide:** §18.1 / §18.6 `tpms-brep` and `tpms-step` design; §18.7 validation;
  §18.8 P1-18; §20 `Brep`/`Shell`/`validate_shell`
- **Related:** D-026 (entities, skin assembly, orientation, validators), P1-17

## Context

P1-17 left each finite skin open at the six cell faces and reported its
boundary edge ledger. P1-18 must attach planar cap faces on the box faces so the
sheet solid `abs(f - c) <= t` inside the cell becomes one closed, consistently
oriented Euclidean B-rep passing `validate_brep`.

The P1-17 validators and `Face` entity support only a single closed boundary
loop and B-spline surface geometry. Probe runs at `t = 0.5` on the cell
`[0, 2*pi]^3` show two distinct cap geometries that the P1-18 representation
must cover:

- **Gyroid** (levels `-0.5` and `+0.5`): each skin has finite
  `V=142, E=240, F=96` and 96 boundary edges. On every box face the two skins
  contribute 16 boundary arcs each (32 arcs per face); boundary endpoints lie in
  the relative interior of box edges, the box corners are inside the solid, and
  the cap boundary also needs straight box-edge segments. After closing the
  graph with those segments, each box face decomposes into five disjoint
  positively oriented cap loops (no holes), i.e. five planar cap faces per box
  face. There are 36 solid box-edge segments in total and 30 cap faces. With
  the eight box-corner vertices the merged counts are expected to be
  `V=292, E=516, F=222`, `chi=-2`, total genus 2 on one shell. **Amended by
  implementation evidence:** the total counts and `chi=-2` hold, but the
  merged B-rep decomposes into three closed shells (main genus-4 shell plus
  the all-max Minus and all-min Plus corner pockets, each a genus-0 sphere);
  see the amendment below.
- **Schwarz P** (levels `-0.5` and `+0.5`): each skin has finite
  `V=68, E=120, F=48` and 48 boundary edges. On each box face each skin
  contributes one closed section loop strictly inside the box face (8 arcs per
  skin, 16 arcs per face); no box-edge segment is needed and no box corner is in
  the solid. The two loops form one annular cap region per box face: one outer
  loop and one hole loop, six cap faces in total. Merged counts are expected to
  be `V=136, E=240, F=102`, `chi=-2`, genus 2 on one shell.

A single closed loop and a single `BSpline` surface variant cannot represent a
cap face with a hole, nor a plane with an explicit outer normal. P1-18 therefore
extends the D-026 entity set and the Euclidean validator, while preserving its
orientation convention (`same_sense` explicit, every edge used once in each
direction by two incident faces in one shell).

## Decision

**Extend `tpms-brep` with planar multi-loop faces, assemble both skins at
`c - t` and `c + t` with their cap faces and box-edge segments, and validate the
closed Euclidean sheet cell.**

- **Planar multi-loop entity set.**
  - Add `Plane { origin: [f64; 3], normal: [f64; 3] }` and
    `FaceGeometry::Plane(Plane)`. `normal` is a unit vector. The face outward
    normal is `normal` when `same_sense` is `true` and `-normal` otherwise; the
    cap convention sets `normal` to the outward axis unit vector of its box
    face and `same_sense = true`.
  - Change `Face` to `Face { geometry, same_sense, outer: Vec<EdgeUse>, inner:
    Vec<Vec<EdgeUse>> }`. `outer` is the closed outer boundary loop and `inner`
    holds zero or more closed inner (hole) loops, both in traversal order.
    B-spline faces must have an empty `inner` list; a face with holes is valid
    only for `FaceGeometry::Plane`. A planar loop needs at least two edge uses
    (a two-edge lens bounded by one arc and one box segment is legal); B-spline
    loops keep the three-use minimum.
  - A plane's `origin` is any point on the plane (for caps, the box-face corner
    at the cell minima on the two free axes). Outer loops are positively
    oriented around the outward normal (solid on the left); inner loops are
    negatively oriented.

- **Sheet assembly API.**
  - Add `assemble_sheet(spec: &SurfaceSpec<'_>, thickness: f64, minus_split:
    &SplitLayout, plus_split: &SplitLayout, opts: &FitOpts) ->
    Result<SheetAssembly, BrepError>`.
  - `spec.level` is the sheet centre level `c`, and `thickness` is `t`. Require
    finite `c`, finite `t > 0`, finite `c - t` and `c + t`, and identical
    `minus_split.layout.cell` / `plus_split.layout.cell`; reject failures with
    typed `InvalidThickness`, `InvalidLevel` or `CellMismatch`. The caller
    traces `minus_split` at `c - t` and `plus_split` at `c + t`; the function
    derives matching `SurfaceSpec`s and calls `assemble_skin` for
    `SkinSide::Minus` and `SkinSide::Plus`.
  - Return `SheetAssembly { brep, cell, level, thickness, degree,
    minus_control_points, plus_control_points, minus_max_error, plus_max_error,
    cap_faces, box_edge_segments }`. The two skins keep their own accepted
    control counts; `degree` is the common requested degree.
  - Validate both skins with `validate_skin_assembly` to obtain their finite
    boundary ledgers, concatenate vertices/edges/faces in Minus-then-Plus order
    with index offsets, add box-edge segment edges and planar cap faces, rebuild
    shells over all faces, and require `validate_brep(&brep)` to pass before
    returning. No cap code changes the skin geometry, edges, loops or
    orientation tags.

- **Boundary arcs on box faces.**
  - Each finite boundary edge copy in a skin's ledger must have every
    B-spline control point on exactly one box-face plane
    (`x/y/z = cell.min or cell.max`) within
    `plane_tol = 1e-9 * max(1, max(|origin_i|, |point_i|))`. None or more than
    one matching plane returns typed `CapBoundaryNotOnPlane { edge }` (merged
    edge index).
  - The cap uses that boundary arc in the opposite direction from the skin
    face: `EdgeUse.forward = !boundary.forward`, so the arc endpoints and
    orientation are taken directly from the existing merged skin edge record.
    Boundary vertices are reused bitwise; no existing skin vertex is moved,
    merged or snapped after fitting.

- **Box-edge events and segments.**
  - A merged boundary vertex is located on a box edge when exactly two of its
    coordinates are within the same plane tolerance of their cell bounds; three
    fixed coordinates make it a box corner, one makes it a face-interior
    vertex (kept as an arc node only). An endpoint on no cell face plane
    returns typed `CapBoundaryVertex { vertex }`.
  - For each of the 12 box edges, collect its distinct boundary vertices as
    events and add the two box-corner endpoints as events. Sort by the free
    coordinate. Two distinct events within
    `event_tol = 1e-9 * max(1, |cell.min_free|, |cell.max_free|)` return typed
    `CapEventCollision`; coincident events are never silently merged.
  - Each consecutive event interval is classified by evaluating the field at
    the interval midpoint through the `SurfaceSpec::field` reference already
    exposed by `tpms-trace` (no new Cargo dependency). The interval is solid
    iff `abs(f(mid) - c) <= t + 1e-9 * max(1, t)`; field evaluation failure
    returns typed `CapFieldEval`. This assumes every crossing of `f = c +/- t`
    is already a boundary event, which holds for the smooth transverse
    sections used here; tangencies or on-edge sections are not reconstructed.
  - Each solid interval becomes one straight degree-1 clamped B-spline edge
    with knots `[0, 0, 1, 1]` and control points bitwise equal to its endpoint
    vertex coordinates. A box corner that is an interval endpoint gets a new
    vertex (appended in ascending corner-bit order) unless an existing merged
    boundary vertex already occupies that corner; corners not used by any
    solid interval are not created. Construction failure returns typed
    `CapCurveBuild`.
  - Segment orientation is geometric and fixed per incident plane. With
    `n_out` the plane outward normal and `m` the unit direction from the box
    edge into the face interior, the traversal direction is `d = m x n_out`;
    thus a segment is traversed with the cap interior on its left. The edge is
    stored from the lower to the higher free-coordinate endpoint and is used
    with `forward = true` where `d` agrees with the free axis, otherwise
    `forward = false`. The two adjacent box-face planes traverse the same
    segment in opposite directions.

- **Cap loop tracing and face grouping.**
  - For each box-face plane, build one directed multigraph from its reversed
    boundary arcs and its oriented solid segments in ascending merged edge
    order. Every involved node must have exactly one incoming and one outgoing
    use; otherwise return typed `CapLoopInconsistent { axis, side, node }`.
    Follow the unique outgoing use from each unvisited edge to extract a
    deterministic set of cycles covering all plane edges.
  - Sample each loop using `eval_curve` at 16 uniform segments per edge
    (`AREA_SAMPLES = 16`), starting each edge at its exact traversal-start
    vertex; compute the vector area `0.5 * sum cross(p_i, p_{i+1})` and its dot
    product with `n_out`. A non-finite or tiny area with
    `abs(area) <= 1e-12 * max(1, max |coordinate|)^2` returns typed
    `CapLoopDegenerate { axis, side }`. Positive area is an outer loop;
    negative area is a hole.
  - Each hole is assigned to the smallest-area positive loop that contains a
    sampled hole vertex under deterministic even-odd point-in-polygon in the
    plane; no containing outer loop returns typed `CapHoleUncontained { axis,
    side }`. Each outer loop plus its assigned holes becomes one cap face, with
    holes in deterministic discovery order. A plane with five disjoint outer
    loops yields five faces; an outer plus one hole yields one annular face.
  - Cap faces use `FaceGeometry::Plane(Plane { origin, normal: n_out })` and
    `same_sense = true`. Plane-face order is `(axis, side)` lexicographic with
    `axis 0..3`, `side 0..2`; outer loops are discovery order.

- **Validator extension (`validate_brep`).**
  - `validate_brep` flattens outer and inner loops for edge/vertex use counts,
    shell connectivity and Euler characteristic. It validates every loop for
    closure, distinct edges and distinct vertices, including across all loops
    of one face; repeated edges or vertices across loops return the existing
    typed `DuplicateFaceEdge` / `RepeatedFaceVertex`.
  - For `FaceGeometry::Plane`: geometry must be finite, the normal must satisfy
    `abs(||normal|| - 1) <= 1e-9` (typed `InvalidPlaneNormal`), every face
    vertex and every control point of every used edge must be within
    `plane_tol` of the plane (`FaceVertexOffPlane`, `FaceEdgeOffPlane`), the
    outer loop must have positive signed area and every inner loop negative
    area (`DegeneratePlanarLoop`, `PlanarLoopOrientation`, loop index 0 is the
    outer loop and `1..` index inner loops), and every inner loop's first
    sampled vertex must lie inside the outer loop (`PlanarHoleNotContained`).
  - `FaceGeometry::BSpline` faces with non-empty `inner` loops are rejected
    with typed `InnerLoopsOnSplineFace { face }`. `validate_skin_assembly`
    keeps its existing single-loop B-spline behavior through the shared
    structural checks; it does not treat caps as skin faces.
  - Signed-area sampling uses the same 16-segment, vertex-anchored polygon and
    `area_tol` as assembly; evaluation failure returns typed
    `CapCurveEval { edge, source: SplineError }`.

- **Errors, dependencies and constraints.** New `BrepError` variants carry
  typed context and `Display` text; `CapCurveEval` and `CapCurveBuild` expose
  their `SplineError` source. No new Cargo dependency (field evaluation uses
  the existing `SurfaceSpec::field` type from `tpms-trace`; no direct
  `tpms-field` production dependency), no `unsafe`, no
  `unwrap`/`expect`/panicking data-dependent indexing, no lint silencing, SPDX
  headers on every source/test file, all public items documented, and no edits
  to `docs/guide/*`, `rust-toolchain.toml` or `tol.rs` values.

## Test and acceptance outline

- **Assembly counts and closure** (tested levels `-0.5`/`+0.5`, `t = 0.5`,
  `FitOpts { tolerance: 1e-2, ..Default::default() }`, gyroid and Schwarz P in
  `[0, 2*pi]^3`):
  - Gyroid: 30 cap faces, 36 box-edge segments, 292 vertices, 516 edges, 222
    faces, three closed shells (see the amendment: main shell `chi = -6`,
    genus 4; two corner pockets `chi = 2`, genus 0), total `chi = -2`, total
    genus 4; every edge used exactly twice in opposite directions. The
    originally predicted single shell with genus 2 was the total-count
    extrapolation before connected components were computed.
  - Schwarz P: 6 annular cap faces, 0 box-edge segments, 136 vertices, 240
    edges, 102 faces, one closed shell, `chi = -2`, genus 2; outer/inner loop
    orientation and planarity pass.
  - Repeated assembly is bitwise deterministic; cap geometry is deterministic
    and the two skins' shared edges/vertices remain bit-identical to the P1-17
    assemblies modulo index offsets.
  - The merged `Brep` is closed under `validate_brep`; individual skins still
    validate periodically with boundary ledgers (96 edges each for gyroid, 48
    each for Schwarz P at those levels).
- **Typed assembly failures**: bad thickness (non-finite/zero/negative), bad
  level, cell mismatch; boundary edge not on a plane; box-event collision;
  boundary vertex not on a face; malformed hand-built/perturbed fixtures for
  cap loop degree/degenerate area/hole containment and field-error path where
  constructible.
- **Typed validator failures on hand-built planar fixtures**: invalid plane
  normal, non-finite plane, off-plane vertex, off-plane edge control, loop with
  too few uses, wrong outer/inner orientation, degenerate planar loop, hole
  not contained, inner loop on a B-spline face, plus existing P1-17 failures
  adapted to the new `Face` fields. Existing tetrahedron/two-shell fixtures
  remain green with updated `outer`/`inner` fields.
- **Gate/docs/delivery**: `cargo xtask check --full` (6 stages, fmt, clippy
  all-targets, tests, SPDX, deny, doc), `cargo xtask docs`, signed commits
  pushed to `main`, CI/docs workflows green, live pages byte-identical to
  `docs/book`, evidence recorded in `docs/tasks/P1-18.md` and
  `docs/PROGRESS.md`.

## Amendment: gyroid shell decomposition (2026-12-25)

The P1-18 implementation confirmed all gyroid total counts and the closed,
oriented, manifold incidence at `t = 0.5`, but corrected the predicted shell
count from one to three. Rebuilding shells over shared edges (as specified
above) yields:

| Shell | Faces | Vertices | Edges | `chi` | Genus | Composition |
| --- | --- | --- | --- | --- | --- | --- |
| Main | 210 | 276 | 492 | -6 | 4 | 93 Minus quads, 93 Plus quads, 24 caps |
| All-max Minus pocket | 6 | 8 | 12 | 2 | 0 | Minus faces 30, 31, 32 and caps 199, 210, 219 |
| All-min Plus pocket | 6 | 8 | 12 | 2 | 0 | Plus faces 114, 115, 116 and caps 196, 206, 216 |
| **Total** | **222** | **292** | **516** | **-2** | **4** | three shells, one component each |

The pockets are genuine solid components, not a shell-bookkeeping artefact:
near the all-max corner `f ≈ -(u + v + w)` in inward corner distances
`(u, v, w)`, so `abs(f) <= 0.5` contains a small positive-volume pocket
`u + v + w <= 0.5` bounded by the Minus skin and the three `max` box faces,
separated from the main body by a layer with `f < -0.5`. The all-min corner
has the symmetric pocket bounded by the Plus skin and the three `min` box
faces. The other six mixed-sign corners connect to the main body.

A single shell would require merging edge-disconnected solids, which
`validate_brep` and the shell convention forbid. The guide's "one closed
manifold shell" acceptance therefore holds literally for Schwarz P (one
shell, `chi = -2`, genus 2) and for each closed component of gyroid; gyroid's
finite cell is three closed manifold shells with total `chi = -2` and total
genus 4. No cap, segment or shell-construction rule changed; the gyroid test
asserts the exact shell table above.

## Consequences

- The finite sheet cell is a closed, oriented, manifold B-rep for the
  tested gyroid and Schwarz P levels (gyroid: one main genus-4 shell plus two
  small corner-pocket spheres; Schwarz P: one genus-2 shell); cap faces are
  explicit planar entities with holes where needed, ready for the P1-19 STEP
  writer (`PLANE`, `FACE_OUTER_BOUND`, `FACE_BOUND`, `EDGE_LOOP`).
- Skin assembly remains unchanged and independently validated; finite skin
  closure is still not claimed without caps.
- The P1-17 `Face` struct changes from one `edges` loop to explicit
  `outer`/`inner` loops; all fixtures/tests using the old field are updated in
  P1-18, and the P1-17 card remains the historical record of P1-17.
- Schwarz D still stops at the inherited P1-09 split failure before sheet
  assembly; no cap support is claimed for it.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| One face with several outer loops on a box-plane | Multiple outer loops on one plane are disconnected cap regions, not one face; STEP `FACE_OUTER_BOUND` allows one outer bound, and components on gyroid need five faces per box face. |
| One `Face` with just a `Vec<Vec<EdgeUse>>` and no outer marker | The outward/inner distinction would be recomputed everywhere; explicit `outer`/`inner` matches STEP bounds and makes orientation checks unambiguous. |
| Use B-spline surface patches for planar caps | Caps are exact planes; a `Plane` avoids fitting a degenerate flat patch and gives exact outward normals for STEP. |
| Reorient cap segments by graph propagation alone | Segment orientation at a box edge is fixed by the face interior and outward normal (`m x n_out`); deriving it geometrically is simpler, deterministic and makes the two cap faces opposite by construction. |
| Snap/fit new cap vertices near boundary endpoints | Existing skin edges have bitwise-exact endpoint controls; moving or merging vertices would break shared-edge identity. Reuse exact merged vertex IDs and reject collisions instead. |
| Evaluate the field through a new direct `tpms-field` production dependency or new external crate | Not allowed by the dependency policy and unnecessary: `SurfaceSpec::field` is already public through `tpms-trace`. |
| Allow inner loops on B-spline faces or skip planar validation | `BSplineSurface` here is untrimmed and would silently ignore holes; skipping planarity/orientation would let malformed caps reach STEP. |
| Store only one skin's boundary ledger or re-run curve fitting for cap edges | Caps must share the exact finite boundary edge curves of both skins; refitting would lose bitwise identity. |

## Revisit if

- A later field/cell produces cap faces that need nested holes, self-touching
  loops, tangencies along box edges, or section curves whose endpoints coincide
  with box corners; the current point-in-polygon, collision rejection and
  event-splitting assumptions would need a new decision.
- Multi-loop faces are needed for trimmed B-spline surfaces (for example after
  non-box clipping); the `InnerLoopsOnSplineFace` restriction must then be
  replaced by an explicit trimmed-surface representation.
- The geometric segment orientation or plane tolerance proves inadequate for
  scaled, rotated or non-axis-aligned cells; those are outside the P1-18 box
  cell scope and need a revisit.
- Validation of planar face interiors (self-intersection, hole-hole overlap or
  exact area equality) becomes necessary for STEP import checks; P1-18 checks
  sampled orientation/containment only.
