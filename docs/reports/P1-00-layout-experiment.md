# P1-00 — Layout experiment: section curves, n-gon split, Coons–Newton patches

Guide: §17.1–17.2 (overview), §18.1 (goal and the honest hard part), §18.2
(tolerances), §18.4 (tracing and Coons–Newton sampling), §18.8 (P1-00)
· Role GEO · 5 developer-days (time-box) · Depends on P0-06
· Decision: [D-004](../decisions/D-004-patch-layout.md) (guide decision D-001 / ADR-004)

## Verdict

**The leading hypothesis works on the gyroid unit cell.** Cutting the cell with the
coordinate planes at 0 and 1/2, tracing the section curves once, splitting each
hexagonal face into 6 quads through its centre and sampling each quad with a
Coons blend projected onto `f = c` produces **48 quads, 0 folds, and a smallest scaled
Jacobian of 0.855** across 12,288 grid cells. Every boundary is shared exactly: sibling
quads reuse the same interior curve (gap 0.0) and faces on both sides of an edge share the
same half-arcs to 4×10⁻¹⁶. No sheet jump, no rejection, no fallback needed.

## Question and criteria

Question: can a TPMS unit cell be divided into patches so that **neighbouring patches
share exactly the same boundary curve** (no sewing step later), with a quad parameterisation
that does not fold when projected onto the level set?

Criteria, fixed from guide §18.1 and §18.4 for this experiment (nothing below was
relaxed after seeing a result; the record was written after the prototype ran in the same
session, so the "write criteria before the experiment" discipline was not literally
followed — see Known limits):

1. The planar graph of section curves on the cut planes has disc faces, every edge is
   used by exactly two faces, and Euler's formula gives the genus of the unit-cell
   surface.
2. Every face can be split into quads through a centre point and interior curves that
   stay on the same sheet (no jump between consecutive samples).
3. Every quad's Coons–Newton sample grid has no folded cells (all cells same orientation,
   positive scaled Jacobian) and covers the surface without overlap.
4. Shared boundaries are the same curves (identical samples).
5. Newton projection converges to the §18.2 tolerance (`|f−c|/|∇f| < 1e-10·L`, here
   `L = 1`).
6. Total patch area agrees with an independent estimate of the gyroid area.

Fallback triggers were those of guide §18.1: layout fails or is inconclusive after the
time-box → (a) trimmed heightfield patches, (b) mesh-derived layout with exact
projection, (c) dense mesh export. None triggered.

## Method

Cell `L = 1`, level `c = 0`, field in phase coordinates `X = 2πx`:
`f = sin X cos Y + sin Y cos Z + sin Z cos X`. Work is on the unit torus `[0,1)³`
(the periodic unit cell; caps for the finite sheet solid belong to P1-18).

1. **Section curves.** Cut planes `x, y, z ∈ {0, 1/2}`. On each plane the zero set of
   `f` is traced by predictor–corrector: tangent `t = (−g_v, g_u)/|∇₂g|`, step length from
   curvature (smaller near vertices), correct with 2D Newton on the plane. Arrival at a
   vertex is detected when the step chord passes the vertex image on the torus (within
   1e-7 in plane coordinates), not by hoping a sample lands inside a ball. The 2×2×2
   vertex set `{0, 1/2}³` consists of true zeros of `f`: each cut plane carries 4 vertices
   and 8 curve germs (2 per vertex), giving 24 arcs.
2. **Graph and faces.** At each vertex the six outgoing germs are ordered
   counter-clockwise in the tangent plane around `+∇f` (the surface normal); this
   rotation system defines the faces as the cycles of `φ = σ ∘ α` (dart successor after
   reversing the edge). No coordinates or grid guesses enter the face tracing.
3. **n-gon split.** Each face gets a centre: the mean of its boundary (resampled by arc
   length), Newton-projected onto `f = 0`. Each side gets an edge midpoint (half arc
   length) and an interior curve from the centre to the midpoint: a chord, sampled at 121
   points and Newton-projected (the guide's straight segment in a local chart, Primitive
   1 and 3), with the two endpoints kept exact. A face with `n` sides becomes `n` quads
   `(centre, midpoint_k, vertex_{k+1}, midpoint_{k+1})`.
4. **Coons–Newton sampling.** For the boundary curves `C0(u) = c→m_k`, `C1(u) = m_{k+1}→v_{k+1}`,
   `D0(v) = c→m_{k+1}`, `D1(v) = m_k→v_{k+1}` and corners `P00=c, P10=m_k, P01=m_{k+1}, P11=v_{k+1}`:

   ```
   S(u,v) = (1−v)·C0(u) + v·C1(u) + (1−u)·D0(v) + u·D1(v)
            − [(1−u)(1−v)P00 + u(1−v)P10 + (1−u)v·P01 + u·v·P11]
   ```

   A 17×17 grid (`u, v ∈ {0, 1/16, …, 1}`): boundary samples come directly from the four
   boundary curves (arc-length parameterised traced polylines), interior samples are the
   Coons blend followed by 3D Newton projection
   `p ← p − (f(p)−c)·∇f(p)/|∇f(p)|²`. Per cell: signed area about the averaged surface
   normal; fold if its sign disagrees with the patch orientation; quality = minimum over
   the four corners of the scaled Jacobian `det(du, dv, n)/(|du||dv|)` using the exact
   gradient normal.

Code (throwaway, Python 3.13.7 + NumPy 2.3.3 + Matplotlib 3.10.6, never merged into the
product):

| File (`experiments/p1-00-layout/`) | Role |
| --- | --- |
| `explore.py` | first look: contour plots of `f = 0` on 9 cut planes, intersection roots on 27 grid lines (all 8 vertices found) |
| `prototype.py` | field/gradient, plane tracer, arc graph, rotation system, face cycles (PASS summary) |
| `layout.py` | n-gon split, interior curves, Coons–Newton sampling, fold/Jacobian checks, plots, `out/results.json` |
| `verify.py` | independent checks A–H below, negative control, writes `out/verify.txt` |
| `area_mt.py` | independent marching-tetrahedra area of the level set |

Reproduce: `python prototype.py; python layout.py; python verify.py` from
`experiments/p1-00-layout/`. The verification transcript is
`experiments/p1-00-layout/out/verify.txt` (every line `PASS`, last line `RESULT: PASS`).

## Results

### 1. The graph: 8 vertices, 24 arcs, 8 hexagons, genus 5

| Quantity | Value |
| --- | --- |
| Cut planes | `x, y, z ∈ {0, 0.5}`, 6 planes on the torus |
| Vertices | 8, the `{0, 0.5}³` grid, degree 6 each (2 germs per cut plane through it) |
| Arcs | 24 (all traced to the next vertex), arc length 0.577247 each (min = max) |
| Trace accuracy | 1,968 points; max `abs(f)/abs(grad f)` after tracing 7.8×10⁻¹⁵; germ tangent · traced first/last step = 1.000000 |
| Faces | 8, every face a hexagon (`[6,6,6,6,6,6,6,6]`), boundary length 3.46326 each |
| Euler | `V − E + F = 8 − 24 + 8 = −8` → **genus 5** |
| Edge use | each of 24 edges appears once per dart direction across two face cycles (48 darts) |
| Independent genus | periodic voxel check of the sign of `f`: χ = −8 at N = 24, 32, 48, 64, 96 → genus 5 |

The graph is the 2×2×2 grid on the 3-torus with every edge doubled (two arcs between each
pair of neighbouring vertices, one on each side of the sheet). The faces fixed by the
tangent-plane rotation system are hexagons; `V − E + F = −8` equals the surface Euler
characteristic, so the embedding is cellular and every face is a disc.

![Section curves on the nine cut planes](p1-00/explore_sections.png)

*Figure 1 — first look (`explore.py`): zero contours of the gyroid on the cut planes of the
cell; the grid points where they meet are the 8 vertices.*

![24 traced arcs in the unit cell and face 0 split into six quads](p1-00/cell_and_face0.png)

*Figure 2 — left: the 24 traced arcs wrapped in the unit cell, colour = cut-plane axis
(red x, green y, blue z). Right: face 0 in its unwrapped frame — boundary arcs (black),
six interior curves centre→midpoint (red), Coons–Newton sample grid of its six quads
(cyan).*

### 2. n-gon split: 48 quads

- 8 hexagons → **48 quads** (6 per face). Face centres at Newton-projected boundary means
  near `(±0.25, ±0.25, ±0.25)` (mod 1), the 8 points of the dual grid; boundary length
  and centroid are identical to 10⁻⁵ over all 8 faces (symmetry).
- **Interior curves:** 48 curves, 121 samples each (chord from centre to edge midpoint,
  projected). Max consecutive-step / median-step ratio = **1.072** (jump rejection
  threshold "a few times the average spacing" never approached) → interior curves stay on
  the same sheet.
- **Shared curves:** sibling quads in a face use the same interior curve object —
  max gap **0.0** (bit-identical samples). Across a face edge, the two half-arcs of the
  edge used by the two neighbouring faces agree to **4.04×10⁻¹⁶** after the lattice shift
  (48 edge halves, 2 users each). Grid corners are the exact split points (gap 0.0).
  Boundary sharing is therefore by construction; nothing has to be sewn.

![The eight hexagonal faces with centre, interior curves and midpoints](p1-00/faces_split.png)

*Figure 3 — the 8 hexagonal faces in a local chart (best-fit plane of each face), with
vertices (black), edge midpoints (blue squares), face centre (green star) and the six
projected interior curves (red).*

### 3. Coons–Newton sampling: no folds, min scaled Jacobian 0.855

Per quad: 17×17 samples → 16×16 = 256 cells; 48 quads → **12,288 cells**.

| Check | Result |
| --- | --- |
| Folded cells (orientation flipped) | **0 of 12,288** |
| Min scaled Jacobian (per cell, min over 4 corners) | **0.8552** (quad 0, face 0, k = 0); per-quad minima 0.8552–0.8556 — effectively uniform, as symmetry predicts |
| Max Newton residual `|f|/|grad f|` of projected interior samples | **9.797×10⁻¹³** (tolerance 10⁻¹⁰) |
| Min cell area | 2.230×10⁻⁴ (no degenerate cells); per-quad area 0.064411–0.064415 |
| Orientation consistency | all 48 quads have the same orientation relative to `+∇f` (−1: the face cycles of `φ = σ∘α` run clockwise seen from `+∇f`) |
| Sheet jump during projection | none (no rejection was needed in `layout.py`) |

![Scaled Jacobian distribution and per-quad minimum](p1-00/jacobian_quality.png)

*Figure 4 — left: distribution of cell scaled Jacobians over all 12,288 cells (min 0.855,
dashed); right: per-quad minimum scaled Jacobian — all 48 quads between 0.8552 and
0.8556.*

![All 48 quads sampled in the unit cell, four views](p1-00/surface_all_quads.png)

*Figure 5 — all 48 Coons–Newton quads sampled in the unit cell from four viewpoints,
coloured by face (the 17×17 grid shown every second point).*

Six lowest-quality quads are all the same by symmetry (min 0.855):

![Worst quads cell quality maps](p1-00/worst_quads.png)

### 4. Area: two independent estimates agree

| Estimate | Value (`L = 1`, so `a²`) |
| --- | --- |
| Sum of the 48 quad areas, 17×17 samples | 3.091830 |
| Same at 9×9 / 25×25 / 33×33 | 3.092403 / 3.091727 / **3.091691** |
| Marching tetrahedra on the field, N = 24 / 48 / 64 | 3.102262 / 3.094228 / 3.093110 |
| Marching-tetrahedra O(h²) extrapolation (48, 64) | **3.091674** |
| Difference, patch sum vs independent estimate | **0.002 %** |
| Commonly quoted gyroid area per cubic cell | ≈ 3.091 a² → within 0.02 % |

The two estimates share no code path (patch sampling vs piecewise-linear level set of the
field on 1.57 M tetrahedra at N = 64); their agreement to 0.002 % also confirms that the
48 quads cover the whole surface exactly once.

### 5. Negative control

Swapping the two interior boundary sides (`C0 ↔ D0`) of quad 0 makes the Coons blend
twist: the detector reports **30 folded cells of 256** and a minimum scaled Jacobian of
**−0.999** (`verify.py`, check H). The fold check is not vacuous.

## What this means for the design

- **The leading hypothesis is validated for the gyroid cell** and becomes the layout
  strategy (decision [D-004](../decisions/D-004-patch-layout.md)). P1-07/P1-08/P1-09 can
  build on section curves on the cut-plane grid, the rotation-system face tracing, and
  the centre + edge-midpoint split; P1-12/P1-13 can fit the resulting shared curves and
  sample the 48 quads.
- **Quad faces are not the natural faces here.** The cut-plane graph gives hexagons; the
  n-gon split is what produces the 48 quads and it behaves uniformly (all quads congruent
  by symmetry, min scaled Jacobian 0.855 — far from a fold).
- **Section curves on the coordinate planes are enough for the gyroid**; no extra cut
  planes were needed (guide §18.1 allows "any other planes the symmetry suggests").
- **Performance note (not a concern here):** 48 quads is a small patch count for the
  cell; the quality margin is large, so adaptive refinement (D-005) is not driven by
  layout quality on this cell.

## Known limits, recorded rather than hidden

- **Throwaway prototype, not product code.** Python + NumPy + Matplotlib, outside the
  cargo workspace and the gate; no property tests, no fixture or snapshot tests, not
  compiled by CI. The product implementation is the P1-01…P1-25 Rust work. SciPy is not
  installed; only NumPy and Matplotlib are used.
- **Criteria timing.** The criteria are the guide's (§18.1/§18.4) and were not tuned to
  the output, but the decision record was written after the prototype ran in the same
  agent session — the "write criteria before the experiment" discipline of guide §5 was
  not literally met.
- **One surface, one level, no caps.** Only the genus-5 sheet `f = 0` of the gyroid on
  the periodic unit cell (`L = 1`) was exercised: no finite-cell caps, no thickness
  offsets (`f = ±t`), no Schwarz P, Schwarz D or Neovius. Those are P1-08/P1-10/P1-18.
- **Sampling, not fitting.** Boundaries are traced polylines resampled by arc length,
  not B-splines; boundary control-point identity and the fit error to `eps = 1e-3 L` are
  P1-12…P1-16. Here boundary sharing is exact because the same polylines are used.
- **Face centre = projected boundary mean.** The centre is the Newton projection of the
  boundary sample mean, not an intrinsic (area) centroid; deviation from the symmetry
  point `(±0.25, ±0.25, ±0.25)` is ≤ 4×10⁻⁶ in cell units and the layout is symmetric to
  ~10⁻⁵.
- **Vertex arrival rule.** The tracer stops when the step chord passes a vertex image
  within 1e-7 (plane units) — this replaces a fixed ball radius that missed a vertex at
  3.9×10⁻⁶ in the first attempt. The Rust tracer (P1-07) needs its own designed stopping
  rule and tests.
- **Orientation convention.** The rotation system uses `φ = σ ∘ α` with `σ` ordered
  counter-clockwise around `+∇f`; the resulting face cycles run clockwise relative to
  `+∇f` (all patches orient −1). Consistent everywhere; the Rust B-rep code must pick and
  document one convention.
- **Area reference.** The "commonly quoted" 3.091 a² was not read from a file in the
  repository; the load-bearing check is the agreement of the two independent internal
  estimates (0.002 %).
