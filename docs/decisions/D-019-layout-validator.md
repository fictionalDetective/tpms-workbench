# D-019: Layout validator checks closed simple-face topology and per-component Euler characteristic

- **Status:** accepted
- **Date:** 2026-12-21
- **Deciders:** project maintainer (delegated to the agent for P1-10)
- **Guide:** §18.4 Layout builder validation; §18.7 validation harness item 1;
  §18.8 P1-10; §20 `tpms-trace` API contracts, engineering policies and
  algorithm N6; D-004 patch layout criteria; D-017 layout builder; D-018
  n-gon split

## Context

P1-08 (`build_layout`, D-017) builds `Layout { cell, vertices, edges, faces }`:
each edge is a traced cut-plane arc; each face is a cycle of outgoing `Dart`s
`{ edge, forward }` with `forward = true` traversing the stored edge from
`start` to `end`, and `false` from `end` to `start`. Face cycles run clockwise
viewed from `+grad f`, so on a consistently oriented closed surface each edge
is traversed once in each direction. P1-09 (D-018) splits these faces into
quads.

Guide §18.7 requires a pure-Rust topology check on every exported cell:
edge-use count, closedness, orientation consistency and no degenerate faces.
Guide §18.4 asks the layout validation pass to check Euler's formula for each
closed shell and that every edge is used by exactly two faces (or one face
plus a cell-boundary cap). At the P1-10 layout stage there are no cap faces or
box-edge segments yet; those arrive with P1-18 (`tpms-brep`/`tpms-step`
assembly), while the guide's algorithm table N6 names "Layout validity checks
(edge-use count, Euler characteristic)" as P1-10's responsibility.

The P1-08 graphs give concrete oracles: gyroid `[0, 2*pi]^3` at level `0`
has eight vertices, twenty-four edges and eight hexagonal faces
(`8 - 24 + 8 = -8`, genus 5, one component); Schwarz P has twelve vertices,
twenty-four edges and eight hexagonal faces (`-4`, genus 3, one component);
Schwarz D has eight vertices, twenty-four edges and sixteen triangular faces
in **two** connected components, each `4 - 12 + 8 = 0` (genus 1).

## Decision

**Implement `tpms-trace::validate_layout(&Layout) -> Result<LayoutReport,
LayoutValidationError>` as a pure, deterministic combinatorial checker that
never evaluates the field and needs no `SurfaceSpec`.**

- **Report types.** `LayoutComponentReport { vertices, edges, faces,
  euler_characteristic, genus }` holds per-component counts.
  `LayoutReport { vertices, edges, faces, darts, components }` holds totals
  and component reports in deterministic first-vertex order;
  `euler_characteristic()` and `genus()` sum the component values.
- **Validation order.** In order, the validator rejects an invalid cell;
  an empty graph (no vertices, edges or faces); non-finite vertex
  coordinates; an edge endpoint outside `vertices`; an isolated vertex; a
  face `sub_box` bit outside `0..=1`; a face with fewer than three darts, a
  repeated dart or a repeated dart start vertex, or an edge outside `edges`;
  a face whose consecutive darts do not join end-to-start; an edge whose
  total face uses are not exactly two; an edge whose two uses are not once
  forward and once backward; and a connected component whose Euler
  characteristic is odd or greater than `2`.
- **Closed simple faces and edge use.** Every face must be a simple cyclic
  polygon of at least three distinct darts with distinct start vertices and
  end-to-start closure. Across all faces every edge must have exactly two
  dart uses; total count other than two is `EdgeUse { edge, uses }`, and two
  uses in the same direction is `EdgeOrientation { edge, forward, backward }`.
  Opposite-direction use is the combinatorial orientation-consistency check;
  the geometric clockwise convention around `+grad f` remains P1-08's
  responsibility.
- **Components and Euler characteristic.** Vertices and edges are grouped
  into connected components in first-vertex order; each face belongs to the
  component of its first dart's edge. For each component `chi = V - E + F`
  must be even and at most `2`, with genus `(2 - chi) / 2`; otherwise
  `EulerCharacteristic { component, vertices, edges, faces, chi }` is
  returned. This accepts spheres (`chi = 2`), tori (`chi = 0`) and higher
  orientable genus (gyroid `chi = -8`, genus 5) while rejecting pinched or
  non-manifold layouts.
- **Typed failures.** `LayoutValidationError` has `InvalidCell`,
  `EmptyLayout`, `InvalidVertex { vertex }`, `MissingVertex { edge, vertex }`,
  `IsolatedVertex { vertex }`, `InvalidSubBox { face }`, `DegenerateFace {
  face }`, `MissingEdge { face, edge }`, `FaceNotClosed { face, dart }`,
  `EdgeUse { edge, uses }`, `EdgeOrientation { edge, forward, backward }` and
  `EulerCharacteristic { component, vertices, edges, faces, chi }`.
  `Display` and `Error` are implemented with no external source. No path uses
  `unwrap`, `expect`, panicking data indexing, `unsafe`, an unbounded loop or
  a new dependency.

## Consequences

- The validator passes the gyroid, Schwarz P and Schwarz D layouts with their
  component reports: gyroid one component genus 5 (`-8`), Schwarz P one
  component genus 3 (`-4`), Schwarz D two components each genus 1 (`0`). This
  satisfies P1-10's "validator passes on gyroid, P, D" acceptance; it does not
  change D-018's deferred Schwarz D splitting support.
- Hand-built closed surfaces pin the oracle: a tetrahedron reports one sphere
  component (`V 4`, `E 6`, `F 4`, `chi = 2`), and two disjoint tetrahedra
  report two components with total `chi = 4`. Deliberately broken layouts
  exercise every typed failure: bad cell, empty graph, non-finite vertex,
  isolated vertex, missing endpoint, invalid sub-box bit, too-few darts,
  missing edge, repeated dart, unclosed face, edge used once, edge used three
  times, both uses in one direction (a same-orientation two-triangle pillow),
  and two tetrahedra sharing one vertex (`V 7`, `E 12`, `F 8`, `chi = 3`).
- The pass is reusable by later shell validation (P1-17/P1-18) once cap faces
  and box-edge segments are included in the edge-use and Euler counts.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Take a `SurfaceSpec` and re-evaluate the field to check geometric orientation or level-set residuals | Duplicates P1-08/P1-09 checks, costs field evaluations, and cannot validate the hand-built mesh oracle without a field; topology and geometry stay separate |
| Check only that every edge has two uses, not that they run in opposite directions | Misses orientation inconsistencies such as two faces sharing each edge in the same direction |
| Sum `V - E + F` only globally instead of per connected component | Wrongly rejects or accepts disconnected arrangements and hides per-shell genus; the guide asks for Euler's formula for each closed shell |
| Accept any Euler characteristic as long as edge use is valid | A pinched layout of two tetrahedra sharing one vertex passes edge-use and closure but has odd `chi = 3` and is not a closed manifold |
| Return `bool`, panic, or assert on malformed layouts | Callers and tests need typed, recoverable diagnostics with indices and counts; geometry libraries must not panic on user/layout data |
| Validate `SplitLayout`/quads or shell caps in the same pass | Out of P1-10's scope (D-018 owns splits; P1-17/P1-18 own caps and shells), and would couple the layout topology check to later data structures |

## Known limits

- Combinatorial only: it does not verify that edge curves lie on the level
  set or on their cut planes, tangent frames, arc lengths, face containment
  or the geometric clockwise orientation around `+grad f`; those remain
  P1-08/P1-09 checks.
- Finite vertex coordinates are required, but distinct indices at coincident
  coordinates and malformed edge polylines/tangents are not rejected by this
  pass; it also does not independently verify genus against the field (the
  P1-00 voxel check covered the gyroid only).
- The layout graph has no cap faces yet, so the guide's "one face plus a
  cell-boundary cap" edge-use exception is not part of P1-10; shell assembly
  must include caps and box-edge uses before reusing the check.
- No release benchmark, fuzzing or quads/split validation is added here.
