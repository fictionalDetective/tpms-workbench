# D-018: N-gon faces split into quads through projected centres and shared interior curves

- **Status:** accepted
- **Date:** 2026-12-21
- **Deciders:** project maintainer (delegated to the agent for P1-09)
- **Guide:** §18.1 leading hypothesis; §18.4 Primitive 1, Primitive 3 and
  Coons-Newton quad boundaries; §18.8 P1-09; §20 `tpms-trace` API
  (`QuadFace`/`sample_patch`); D-004 patch layout; D-012 presets stay in phase
  coordinates; D-015 Newton projection; D-017 layout builder

## Context

P1-08 (`build_layout`, D-017) produces the periodic cut-plane graph for a
preset cell: for the gyroid phase cell `[0, 2*pi]^3` at level `0` it yields
eight vertices, twenty-four traced edges and eight clockwise hexagonal faces.
The P1-09 acceptance is that **every face of the graph is a quad**. The P1-00
prototype and guide §18.1 split an n-gon by adding a face centre, one midpoint
per side and an interior curve from the centre to each midpoint, yielding n
quads per face; sibling quads share the same interior curve. Guide §18.4
Primitive 3 builds each interior curve from a straight chord sampled densely
and projected with Primitive 1, rejecting consecutive samples that jump across
sheets. Guide §20 names `QuadFace` as the patch type later consumed by
`sample_patch`, but leaves the split API and conventions open.

The prototype fixed the load-bearing conventions: the centre is the Newton
projection of the mean of a uniformly arc-length-resampled boundary (721
samples including closure, 720 used in the mean); each midpoint is at half the
dart arc length; an interior curve has 121 samples with exact projected-centre
and midpoint endpoints; the jump check compares the largest consecutive step
with the median step (1.072 on the gyroid, no sheet jump); a quad's corners are
`(centre, midpoint_k, vertex_{k+1}, midpoint_{k+1})` and its boundary curves
are `C0 = centre -> midpoint_k`, `C1 = midpoint_{k+1} -> vertex_{k+1}`,
`D0 = centre -> midpoint_{k+1}`, `D1 = midpoint_k -> vertex_{k+1}`.

## Decision

**Implement `tpms-trace::split_layout(&SurfaceSpec, &Layout, &SplitOpts) ->
Result<SplitLayout, SplitError>`, splitting every layout face into n quads
through a projected centre, edge midpoints and projected interior curves that
sibling quads share by allocation.**

- **Options and validation.** `SplitOpts` defaults are
  `boundary_samples = 721` (`3..=1_000_000`), `interior_samples = 121`
  (`2..=1_000_000`), `half_edge_samples = 65` (`2..=1_000_000`),
  `max_jump_ratio = 4.0` (finite, `>= 1.0`), `join_tolerance = 1e-6` (finite,
  positive) and `ProjectOpts::default()` (`max_iterations = 30`,
  `min_gradient = 1e-6`, `max_step = pi/2`). Public constants are
  `DEFAULT_SPLIT_BOUNDARY_SAMPLES`, `DEFAULT_SPLIT_INTERIOR_SAMPLES`,
  `DEFAULT_SPLIT_HALF_EDGE_SAMPLES`, `DEFAULT_SPLIT_MAX_JUMP_RATIO` and
  `DEFAULT_SPLIT_JOIN_TOLERANCE`. `split_layout` validates the surface level
  and tolerance, the split/projection options, the cell and every face's
  darts/curves before any field evaluation; face assembly, boundary closure,
  midpoint and chord geometry are all prepared in a field-free first pass.
- **Face assembly and centre.** Each face's dart curves are joined with the
  P1-08 lattice-shift rule in the frame of its first dart (no reclassification
  shift), requiring joins and closure within `join_tolerance`. The boundary
  loop drops duplicated join/closure points; `boundary_samples` uniform
  arc-length fractions `i/(m-1)` are sampled, and the raw centre is the mean of
  the first `m-1` samples (the last repeats the first). The raw centre is
  projected once with `project`; a projection failure is
  `SplitError::CentreProjection { face, source }`.
- **Midpoints and interior curves.** Side `k` midpoint is the dart's point at
  arc-length fraction `0.5`. Its interior curve starts at the exact projected
  centre and ends at the exact midpoint, with `interior_samples` samples at
  uniform straight-chord fractions; interior samples are Newton-projected with
  `project` and the two endpoints are kept exact. Projection failures are
  `SplitError::InteriorProjection { face, side, sample, source }`. A curve with
  non-finite or zero spacing is `DegenerateFace`; otherwise the largest
  consecutive step divided by the median consecutive step (average of the two
  middle values for an even count) must be finite and no greater than
  `max_jump_ratio`, or `SplitError::SheetJump { face, side, ratio, limit }`.
- **Quads and sharing.** A face with `n` darts produces `n` quads indexed by
  `(face, side)`: corners are
  `[centre, midpoint_k, midpoint_{k+1}, vertex_{k+1}]`, where
  `vertex_{k+1}` is the start of the face's dart `k+1`. Boundary curves are
  `c0` (centre to `midpoint_k`), `c1` (`midpoint_{k+1}` to `vertex_{k+1}`),
  `d0` (centre to `midpoint_{k+1}`) and `d1` (`midpoint_k` to
  `vertex_{k+1}`), each an `Arc<Polyline>`. `c0` and `d0` are the shared
  interior curves: quad `(face, k)`'s `c0` and quad `(face, k-1)`'s `d0`
  point at the same allocation stored once in `SplitLayout::interior`.
  `c1` and `d1` are the second halves of face darts `k+1` and `k`, sampled at
  `half_edge_samples` uniform arc-length fractions from `0.5` to `0` (for
  `c1`) or `1` (for `d1`), with both endpoints snapped bit-exactly to the
  shared split points, so every quad boundary endpoint equals its corner.
  `QuadFace` is self-contained for guide §20's
  `sample_patch(&SurfaceSpec, &QuadFace, res)`.
- **Public data and typed failures.** `SplitLayout { layout, faces, interior,
  quads }` carries a clone of the input `Layout`, per-face `SplitFace
  { centre, midpoints, interior, quads }`, `InteriorCurve { face, side,
  curve }` and `QuadFace { face, side, corners, c0, c1, d0, d1 }`.
  `SplitError` has `InvalidLevel`, `InvalidTolerance`, `InvalidOptions`,
  `InvalidCell`, `DegenerateFace { face }`, `CentreProjection { face, source }`,
  `InteriorProjection { face, side, sample, source }` and `SheetJump { face,
  side, ratio, limit }`; `Display` and `Error` are implemented and only the
  projection variants expose a source. No path uses `unwrap`, `expect`,
  panicking data indexing, `unsafe`, an unbounded loop or a new dependency.

## Consequences

- Every face of the gyroid phase cell graph becomes six quads (8 x 6 = 48),
  with 48 interior curves of 121 samples shared pairwise by sibling quads,
  centre/midpoint endpoints exact, and maximum jump ratio matching the
  prototype order (near 1.07, well below the default limit). The Schwarz P
  phase cell splits into one quad per side too. Repeated calls are
  bit-deterministic.
- Quads carry their four boundary curves and corners in the exact Coons order
  expected by P1-13 `sample_patch` and P1-14 boundary-fixed fitting; boundary
  curves already lie on the level set within the P1-08 tracing tolerance
  except that C1/D1 are arc-length resamplings of traced half-darts.
- The split inherits P1-08's graph limits (vertex-free loops, coarse scan or
  tolerance losses, axis-aligned minimum/midpoint cuts only). A coarse
  `join_tolerance` can hide a face gap; a small `max_jump_ratio` rejects valid
  curves while a large one can miss a sheet jump. The default median-based
  ratio is insensitive to one outlier but is not a full self-intersection test,
  and P1-09 does not fold-check or sample patches (P1-13) or fit B-splines
  (P1-12/P1-14).
- Schwarz D's large triangular phase-cell faces put the boundary mean far from
  the level set. With the decided centre convention its face 0 fails the
  default centre projection as `CentreProjection` (`Runaway`: the Newton step
  3.0 exceeds `max_step = pi/2`), and raising `max_step` to 4.0 reaches a
  `SheetJump` on face 0 side 0 (step ratio about 91 against limit 4).
  Supporting Schwarz D split layouts is deferred to later pipeline work
  (P1-10+) and any change to the centre or projection convention needs a new
  decision record; Schwarz P splits with defaults.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Use the length-weighted boundary centroid as the face centre | P1-00 explicitly resamples by arc length before averaging so traced point density cannot bias the centre; keeping the resampled mean preserves the prototype centre |
| Project the midpoint or centre again after choosing exact endpoints | Endpoints are already on the traced boundary/level set; re-projecting can move them and break exact shared corners |
| Compare jumps against the mean step instead of the median | A single sheet jump inflates the mean and can mask itself; the prototype and P1-00 evidence use max/median |
| Store four independent copies of every quad boundary | Sibling quads would only agree by value and could drift; `Arc<Polyline>` sharing makes the interior curve literally one allocation |
| Keep `QuadFace` as indices into a separate curve table only | Guide §20's `sample_patch(spec, &QuadFace, res)` takes only the quad; it must own/access its boundary curves directly |
| Reclassify and shift each face to a fundamental sub-box before splitting | Re-running classification can change the stored face frame or fail on synthetic/test layouts; the first-dart frame already satisfies P1-08 joins and matches the P1-00 assembly convention |
| Return `Option` or panic on projection failure, bad spacing or jumps | Layout callers need typed recovery and the guide requires `Result` failures with no panics |
| Fold-check or Coons-sample quads in P1-09 | Outside the acceptance ("every face of the graph is a quad"); P1-13 owns sampling and fold detection |
