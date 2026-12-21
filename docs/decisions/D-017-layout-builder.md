# D-017: Periodic cut-plane layout uses traced vertex germs and rotation-system faces

- **Status:** accepted
- **Date:** 2026-12-21
- **Deciders:** project maintainer (delegated to the agent for P1-08)
- **Guide:** §18.2 units and tolerances; §18.4 Primitive 2; §18.8 P1-08;
  §20 `tpms-trace` API sketch; §10 dependency direction; D-004 patch layout;
  D-012 presets stay in phase coordinates; D-015 Newton projection; D-016
  planar section tracing

## Context

D-004 and the P1-00 layout experiment split the torus cell with six
axis-aligned cut planes at `min` and midpoint per axis. The section curves on
those planes intersect along twelve pairwise plane lines; their intersections
are the graph vertices, the section arcs between vertex images are the edges,
and the tangent-plane rotation system around `+grad f` gives the face cycles.
For the gyroid phase cell `[0, 2*pi]^3` at level `0`, the prototype produced
eight vertices, twenty-four edges and eight hexagonal faces, one per sub-box,
with all face cycles oriented `-1` relative to `+grad f`. It also fixed the
convention that `sigma` orders outgoing darts counter-clockwise around
`+grad f`, so cycles of `sigma o alpha` run clockwise viewed from `+grad f`.

Guide §20 sketches
`build_layout(&SurfaceSpec, Cell, &LayoutOpts) -> Result<Layout, LayoutError>`,
but leaves the cut-plane set, vertex search, germ tracing, orientation
bookkeeping and sub-box classification open. P1-07 already supplies
axis-aligned `Plane`, `Polyline`, planar sampling, the predictor-corrector step
and typed `TraceError` in field coordinates. P1-08 must turn those primitives
into a deterministic periodic graph and keep the phase-coordinate and
typed-failure conventions of D-012/D-015/D-016 without adding a dependency.

## Decision

**Implement `tpms-trace::build_layout` as a periodic axis-aligned cut-plane
graph: scan and refine roots on the twelve plane-intersection lines, trace each
unvisited vertex germ into one open edge, assemble `sigma o alpha` face cycles
around `+grad f`, and unwrap and classify them into the eight sub-boxes.**

- **Cell and cut planes.** `Cell { min: [f64; 3], max: [f64; 3] }` is a
  periodic cell in field coordinates with period `max - min` per axis; bounds
  must be finite, strictly increasing and have a representable midpoint strictly
  inside. Each axis contributes planes at `min` and `min + period/2`, giving six
  cut planes and twelve pairwise intersection lines. Preset fields stay in
  phase coordinates (D-012), so callers map physical cells with
  `X = 2*pi*x/L` and scale tolerances.
- **Vertex discovery.** Each periodic intersection line is sampled at
  `line_scan` uniform intervals (`DEFAULT_LAYOUT_LINE_SCAN = 64`, valid
  `1..=1024`). Sample roots and strictly sign-changing intervals are taken;
  sign-changing intervals are bisected at most 80 times or until width `<=
  spec.tol`, then refined by bounded 1D Newton steps using the exact line
  derivative (stopping on zero/non-finite derivative, a step larger than the
  period, or estimated distance below `spec.tol`). Roots wrap into the half-open
  cell interval. Candidates are deduplicated at periodic distance
  `max(4*spec.tol, 1e-12)`, snapped coordinate-wise to the nearest cut-plane
  offset within that tolerance, sorted lexicographically, and deduplicated
  again.
- **Edges by vertex germs.** On each cut plane, vertices lying on its exact
  offset are traced for each unvisited germ sign (`+1` and `-1` along the
  canonical plane tangent `(-g_v, g_u)`). The step uses the shared P1-07
  predictor-corrector (`take_step`), limited near the nearest vertex image to
  `0.35 * distance + 1e-3 * min_step`. Arrival occurs when the chord from the
  current point to the corrected point passes within `vertex_tolerance`
  (`DEFAULT_LAYOUT_VERTEX_TOLERANCE = 1e-6`) of a periodic vertex image with
  chord parameter above `1e-9`; the nearest such image wins and its exact image
  is appended. The end germ is chosen by tangent alignment, requiring
  `|alignment| >= 0.1`. Both germs are marked visited; revisiting one is
  `ArcConflict`. Each edge is stored as an open `Polyline` (never closed) with
  cumulative chord lengths, unit start/end tangents and its cut-plane `Plane`.
  The shared options keep P1-07 defaults: `initial_step = 0.05`,
  `min_step = 1e-5`, `max_step = 0.1`, `max_steps = 100_000`,
  `max_corrections = 30`, `min_gradient = 1e-6`, `max_turn = 0.05` radians.
- **Rotation system and face orientation.** At each vertex the 3D gradient is
  evaluated with `min_gradient` checks, and a right-handed tangent basis is
  built around the unit normal `+grad f / ||grad f||`. Outgoing darts (forward
  dart at the start with `start_tangent`, reverse dart at the end with
  `end_tangent`) are sorted by `atan2(t_2, t_1)` ascending, defining `sigma` as
  the next counter-clockwise dart. Faces are the disjoint cycles of
  `sigma o alpha` (where `alpha` reverses a dart), started at the lowest
  unvisited dart index. Consequently every face cycle runs clockwise viewed
  from `+grad f`, i.e. orientation `-1` relative to `+grad f`, matching the
  P1-00/D-004 convention; the gyroid test pins the exact prototype dart order.
- **Face unwrapping and sub-box classification.** For each cycle the dart
  curves are oriented and joined end-to-start by the nearest lattice shift
  `round((previous - start)/period) * period`; join gaps and the final periodic
  closure must be at most `max(vertex_tolerance, 1e-12)` or `FaceAssembly` is
  returned. A length-weighted mean of segment midpoints gives the boundary
  centroid. Relative to the cell minimum modulo the period, a coordinate within
  the join tolerance of `0`, the period or the half period is
  `SubBoxAmbiguous`; otherwise the bit is `0` for the lower half and `1` for the
  upper half. The face is shifted to its fundamental centroid image and every
  unwrapped boundary point must lie in `[min, mid]` or `[mid, max]` per axis
  within the join tolerance, or `FaceNotContained` is returned.
- **Typed failures and validation order.** `LayoutError` contains
  `Trace(TraceError)`, `InvalidCell`, `InvalidOptions`,
  `DegenerateVertex { point }`, `ArcConflict { plane, vertex }`,
  `FaceAssembly { face }`, `SubBoxAmbiguous { face, centroid }` and
  `FaceNotContained { face, sub_box }`, with `Display` and `Error` and a source
  only for `Trace`. `build_layout` validates the surface level/tolerance, then
  the cell, then the layout options (including shared trace validation) before
  any field evaluation. No path uses `unwrap`, `expect`, panicking data
  indexing, `unsafe` or an unbounded loop, and no dependency was added.

## Consequences

- P1-09 and later fitting tasks receive a deterministic periodic planar graph
  with exact cut-plane offsets, open polylines and cumulative arc lengths,
  tangent directions at both ends, unique outgoing darts and one classified
  face per sub-box. The shared P1-07 helpers are reused through `pub(crate)`
  visibility instead of being duplicated.
- The gyroid phase cell reproduces the P1-00 prototype: eight vertices, 24
  edges (eight per normal axis, arc length about `3.62695` phase units), eight
  hexagonal faces with identical dart order and sub-box classification, all
  oriented `-1` around `+grad f`. Schwarz P and Schwarz D pass the same generic
  smoke checks. Vertex, edge and face extraction are deterministic across
  repeats.
- The graph only represents components that meet the twelve cut-plane lines;
  vertex-free closed loops are outside P1-08. Coarse `line_scan` or a coarse
  `vertex_tolerance` can miss narrow sign-changing features, miss non-sign-
  changing tangencies or merge distinct vertices within the deduplication
  radius, and approximate arrival can be premature; these are tunable by the
  caller and remain documented limits. Ambiguous or non-contained faces fail
  with typed errors rather than being clipped silently.
- Only axis-aligned cuts at `min` and midpoint are supported. Oblique planes,
  caps, n-gon splitting and interior curves belong to later tasks, and P2-00
  still requires the P1-15 fitted cell and P1-23 independent volume check.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Reuse the P1-07 face-rectangle tracer unchanged | `trace_section` produces open/closed curves inside one rectangle, not a periodic graph with vertex germs, edge identity and rotation-system faces |
| Trace complete loops from arbitrary per-plane seeds only | Does not enumerate the 12-line intersections as vertices, duplicates edges between germ directions and cannot guarantee one deterministic edge per vertex pair |
| Order outgoing darts by chord direction from corrected samples | Depends on finite-step sampling and is ambiguous near high curvature; sorting tangent angles in a `+grad f` tangent basis is local and deterministic |
| Reverse `sigma` so faces run counter-clockwise from `+grad f` | Conflicts with the P1-00/D-004 convention that all face cycles orient `-1` from `+grad f` and would add an extra orientation flip for every later patch |
| Classify faces from a boundary vertex or skip containment | Boundary vertices lie on cut planes and give no sub-box bit; skipping containment would silently misclassify a face that crosses a sub-box boundary |
| Use non-periodic distances or skip cut-plane snapping | Breaks lattice joins, closure checks and exact planarity of vertices and edges on their cut planes |
| Return `Option`/panic on degenerate vertices, conflicts or assembly failures | Layout callers need typed recovery and the guide requires `Result` failures with no panics |
| Add oblique cut planes, n-gon splitting or caps in P1-08 | Outside this task's acceptance; P1-09/P1-10 own interior curves, quads and thickness |
