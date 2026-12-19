## 18. Phase 1 in detail: the geometry spike (about 61 developer-days)

### 18.1 Goal, scope, and the honest hard part

**Goal:** one gyroid sheet cell, from a formula to a valid STEP solid, with a measured error bound. **Out of scope for the spike:** GUI integration, GPU kernels (except the raymarch preview), lattices, grading, plugins.

**A correction to the shorthand in Section 17.2.** Section 17.2 says to generate patches by projecting a parametric grid onto the level set. That is fine _inside_ one patch, but it hides the real difficulty: **how the surface is divided into patches so that neighbouring patches share exactly the same boundary curve.** If two patches are projected independently from different grids, their edges will not coincide, and you would need the sewing step this design is trying to avoid. For example, a patch that is a height field over the xy plane


and its neighbour that is a height field over the yz plane have boundaries that cannot be made to match by construction. So the spike starts with a short, time-boxed layout experiment (task P1-00) before any fitting code is written.

#### **Leading hypothesis (to be validated, not assumed): section curves, n-gon splitting, Coons-Newton patches.**

1. Cut the unit cell with the coordinate planes at 0, 1/2, and 1 of the cell (and any other planes the symmetry suggests). The level set meets each plane in a _section curve_ ; these curves are computed once, shared by the two cells or sub-boxes on either side, and become the patch boundaries.

2. The surface inside each sub-box is a region bounded by section-curve segments. A region with n sides (n may be 3, 4, 6, and so on) is split into n quads by adding a centre point and a curve from the centre to the midpoint of each side. Those interior curves are produced by tracing and are shared only between sibling quads.

3. Each quad has four known boundary curves lying exactly on the surface. A **Coons patch** blends them into a surface guess, and every sample is then projected onto `f = c` by Newton. Because the boundary samples already satisfy `f = c` , projection leaves them in place, so the boundary of the patch equals the shared curve.

4. Surface fitting then approximates the projected samples with boundary control points held fixed.

**Why this should work:** all shared geometry is a curve fitted once and reused, so watertightness comes from construction, and the section curves on the cell faces are exactly what the cap faces of a sheet solid need (Section 18.6). **Where it might fail:** section curves can be tangent to planes at special points, regions can be non-disc-shaped (with holes or touching themselves) for some sub-box choices, and quads from n-gon splitting can be badly shaped. The layout experiment is there to find out.

**Fallbacks if the experiment fails** (decision gate D-001, Section 5): (a) trimmed heightfield patches, which need parameter-space trim curves and a more complex STEP writer; (b) derive the quad layout from a coarse isosurface mesh but keep the geometry exact (mesh gives topology only, every vertex and edge is Newton-projected onto the field); (c) as a last resort, ship v0.1 with dense mesh export (STL or 3MF) and treat B-spline export as a follow-up release. Option (c) must be named in the roadmap now so a failed spike changes the schedule rather than the whole project.


18.2 Units and tolerances (decide before writing code)

|Quantity|Default|Notes|
|---|---|---|
|Cell size<br>`L`|user parameter, in millimetres|Internally the field uses phase<br>coordinates<br>`X = 2*pi*x/L`|
|Geometric<br>tolerance<br>`eps`|`1e-3 * L`|Maximum allowed distance<br>between the fitted surface and<br>the true level set|
|Newton|`abs(f - c) / abs(grad f) <`|Measured as an estimated|
|convergence|`1e-10 * L`in f64|distance, not as raw<br>`f - c`|
|Minimum gradient|`abs(grad f) > 1e-6`(phase<br>units)|Below this a point is treated as<br>singular and the layout step must<br>avoid it|
|Spline degree|cubic in both directions|Fixed for the spike|
|Thickness|field offset<br>`t`(the sheet is<br>`abs(f - c) <= t`)|Approximate wall thickness is<br>`2t`<br>`/ abs(grad f)`, which varies over<br>the surface; report the true min,<br>mean, and max measured<br>numerically|


A subtle point: `f = c + t` and `f = c - t` are not equidistant offsets of `f = c` , because `abs(grad f)` varies. The _thickness is therefore not uniform_ in field-offset mode. This field-offset cell is the **Phase 1 baseline, not the final thickness model**: Phase 2 targets true uniform physical thickness in all three modelling modes, gated by the P2-00 spike with a recorded fallback to nominal field offset if the spike fails (Section 19; D-016). Make the true/nominal distinction visible in the UI and the docs so users do not assume otherwise.

### 18.3 `tpms-field` design

#### **Expression arena with hash-consing:**


```
pub struct ExprId(u32);
```

```
pub enum Node {
    Const(u64),          // f64 bits, so nodes can be hashed
    Var(Axis),           // X, Y, Z
    Param(ParamId),      // named user parameter
    Add(ExprId, ExprId),
    Mul(ExprId, ExprId),
    Neg(ExprId),
    Powi(ExprId, i32),   // integer power only in the spike
    Sin(ExprId), Cos(ExprId), Exp(ExprId),
    Abs(ExprId), Min(ExprId, ExprId), Max(ExprId, ExprId),
}
```

```
pub struct Arena { nodes: Vec<Node>, intern: HashMap<Node, ExprId> }
```

Hash-consing means building `sin(X)` twice gives the same `ExprId` , which makes common-subexpression elimination, caching, and the content-addressed job keys (Section 19) cheap and reliable.

**Evaluation:** a scalar evaluator over the arena in topological order (nodes are created after their children, so index order is already topological), plus a batched evaluator that processes arrays for the CPU backend. **Gradient:** symbolic differentiation into three new expression roots, with constant folding and the rules `0 + a = a` , `1 * a = a` , `0 * a = 0` . Differentiation rules: `d(a+b) = da + db` , `d(a*b) = da*b + a*db` , `d(sin a) = cos(a)*da` , `d(cos a) = -sin(a)*da` , `d(exp a) = exp(a)*da` , `d(a^n) = n*a^(n-1)*da` . Abs, min, and max use a sub-gradient (document the behaviour at kinks). Hessians are not needed for the spike.

**Presets** (phase coordinates `X, Y, Z` , level `c` ):


|Name|Field||||
|---|---|---|---|---|
|Gyroid|`sin`|`X cos Y`|`+ sin Y`|`cos Z + sin Z cos X`|
|Schwarz P|`cos`|`X + cos`|`Y + cos`|`Z`|
|Schwarz D|`sin`|`X sin Y`|`sin Z +`|`sin X cos Y cos Z + cos`|
||`X si`|`n Y cos`|`Z + cos`|`X cos Y sin Z`|
|Neovius|`3 (`<br>`cos`|`cos X +`<br>`Z`|`cos Y +`|`cos Z) + 4 cos X cos Y`|


Check each against a trusted reference (a textbook or a published TPMS tool) in a test, since a transcription error here corrupts everything downstream.

**Parser grammar** (for `chumsky` ):

```
expr   = term { ('+' | '-') term }
term   = unary { ('*' | '/') unary }
unary  = '-' unary | power
power  = atom [ '^' unary ]
atom   = number | ident | ident '(' [ expr { ',' expr } ] ')' | '(' expr ')'
```

Decision D-004: whether to allow implicit multiplication such as `sin(x)cos(y)` . It is friendly for mathematicians but ambiguous ( `x(y)` could be a call). Recommended: **require explicit** **`*` in the spike** , and add a clearly specified implicit-multiplication rule later. Error messages must carry source spans so the UI can underline the exact token.

**Tests:** (1) the symbolic gradient matches central finite differences at 1000 random points for every preset; (2) each preset is periodic over `2*pi` in each axis; (3) round trip: print then parse gives the same hash-consed root; (4) parser fuzzing ( `cargo-fuzz` ) with no panics and no unbounded recursion on deeply nested input.

### 18.4 `tpms-trace` design

**Primitive 1: point projection.** Given a start point `p` near the surface, iterate

```
p <- p - (f(p) - c) * grad_f(p) / dot(grad_f(p), grad_f(p))
```

until `abs(f(p) - c) / abs(grad f(p))` is below the tolerance (maximum 30 iterations). Return failure if the gradient is below the minimum, if the step exceeds a fraction of the cell size (a runaway), or if the iteration count is exceeded. Failure must be a value


( `Result` ), never a panic, because the layout code needs to recover.

**Primitive 2: section curve tracing.** For the plane `x = x0` , define `g(y, z) = f(x0, y, z) - c` . Starting from a seed on the curve, use predictor-corrector steps: tangent `t = (- g_z, g_y)` normalised, predict `q = p + h*t` , correct by projecting `q` onto `g = 0` using the 2D gradient. Choose the step `h` from the local curvature (smaller where the curve bends) and stop when the curve closes on itself or exits the face rectangle. Find seeds by scanning the face on a coarse grid for sign changes of `g` and bisecting along the cell edges. Output an ordered polyline in f64 with the arc length of each point. Because the plane is fixed, every traced point lies exactly on the plane (to rounding), which is important later: a planar curve fitted with a B-spline stays in the plane automatically (the basis functions sum to one, so affine constraints are preserved).

**Primitive 3: interior curve.** To connect a centre point to an edge midpoint, build a straight segment between them in a local chart, sample it densely, and project each sample onto the surface with Primitive 1. Reject the curve if two consecutive samples are more than a few times the average spacing apart (a sign of jumping across sheets).

**Layout builder (output of the experiment, P1-00 to P1-04):** produces a _planar graph on the surface_ : vertices (points where section curves meet), edges (traced curves), and faces (n-gons). A validation pass checks Euler's formula for each closed shell and that every edge is used by exactly two faces (or one face plus a cell-boundary cap).

**Coons-Newton patch sampling:** for a quad with boundary curves `C0(u), C1(u)` (bottom and top) and `D0(v), D1(v)` (left and right), corners `P00, P10, P01, P11` :

```
S(u,v) = (1-v)*C0(u) + v*C1(u) + (1-u)*D0(v) + u*D1(v)
         - [ (1-u)(1-v)*P00 + u(1-v)*P10 + (1-u)v*P01 + u*v*P11 ]
```

Sample `S` on an `N x M` grid in `(u, v)` and project each interior sample with Primitive 1. Boundary samples come directly from the fitted boundary curves. Check the Jacobian sign of the sampled grid (the signed area of every grid cell) to detect folds, and reject the patch if any cell flips. Report the minimum cell quality so you can see which layouts are marginal.

### 18.5 `tpms-fit` design

**Curve fitting.** Parameterise the traced points by chord length, use a clamped cubic knot vector with `n` control points (uniform interior knots at first), and solve the least-squares problem with the end points interpolated. The normal equations of a B-spline are banded


with bandwidth 4 for cubic, so use a banded Cholesky solve (from `faer` , or a small handwritten solver). Output control points and the knot vector.

**Surface fitting with fixed boundaries.** Let the sample grid be `Q` (an `N x M` array of 3D points) and let `Bu` , `Bv` be the basis matrices at the sample parameters. The full tensorproduct model is `S = Bu * P * Bv^T` . Keep the boundary rows and columns of `P` fixed from the fitted boundary curves, and solve only for the interior control points. The key observation is that the interior problem is still separable: subtract the contribution of the fixed boundary control points from the samples to get a residual `R` , then

```
R = Bu_int * P_int * Bv_int^T
P_int = pinv(Bu_int) * R * pinv(Bv_int)^T
```

where `Bu_int` and `Bv_int` are the basis matrices restricted to the interior control indices. This is two small banded least-squares solves per coordinate, not one huge system. Patches meet with position continuity (C0), which is what STEP B-rep solids require; tangent continuity (G1) is not enforced and not needed for a valid solid.

#### **Error estimate and refinement loop.**

1. Evaluate the fitted surface on a grid four times denser than the sample grid.

2. For each evaluated point `S` , the geometric error estimate is `abs(f(S) - c) / abs(grad f(S))` .

3. If the maximum error is above `eps` , increase the number of control points ( `n` and `m` by 2) and refit.

4. Stop at a maximum control-point budget and report the achieved error, never silently accept a patch that misses tolerance.

For the spike, **use the same resolution** **`N` for every patch and every shared edge** in a cell (the loop above refines all of them together). That wastes control points but guarantees that neighbouring patches have identical boundary curves, with no knot or degree reconciliation. Adaptive per-patch resolution is a later optimisation (decision D-005) and needs either degree elevation or knot insertion on shared edges.

**Invariants to test with** **`proptest` :** shared boundary control points are bit-identical between neighbours; the fitted patch interpolates its four corners exactly; the error estimate is never lower than a brute-force nearest-point distance by more than a stated margin (validate the estimate itself against a slow reference on a few patches).


18.6 `tpms-brep` and `tpms-step` design

**Topology of a clipped sheet cell.** A sheet TPMS cell is the region `abs(f - c) <= t` inside the box `[0,L]^3` . Its boundary consists of three kinds of faces:

1. **Skin faces:** the B-spline patches of the `f = c + t` level set.

2. **Skin faces** of the `f = c - t` level set (opposite orientation, because the solid lies between the two).

3. **Cap faces:** planar faces on the six box faces, each bounded by the section curves of both skins on that plane, plus any straight segments along the box edges.

Edges are either section curves (shared by one skin patch and one cap face) or interior patch edges (shared by two skin patches), or box-edge segments (shared by two cap faces). Vertices are where curves meet. A closed, manifold shell requires that **every edge is used exactly twice, in opposite directions** , and the validator in P1-10 and P1-17 must check this before any STEP file is written. This clipped-cell assembly is the second hardest part of the spike after the layout, so it has its own tasks (P1-17, P1-18) and its own risk entry in Section 4.

**Lattice payoff (Phase 2):** section curves on opposite cell faces are translations of each other, and the cap faces between two adjacent cells are identical and oppositely oriented. When you fuse cells into one solid, those cap pairs cancel and are simply omitted, so **no Boolean operation is needed** to merge a lattice.

**STEP file structure (AP242 or AP214: decide in D-006).** Many importers read AP214 more reliably than AP242; implement the entity subset once and make the schema string a parameter, then test both in the FreeCAD and commercial-CAD checks. Header sketch (verify against the standard):

```
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('TPMS Workbench export'),'2;1');
FILE_NAME('cell.step','2026-12-13T00:00:00',('author'),('org'),'tpms-step
0.1','TPMS Workbench','');
FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));
ENDSEC;
DATA;
/* entities */
ENDSEC;
END-ISO-10303-21;
```


**Entity subset to implement:** `CARTESIAN_POINT` , `DIRECTION` , `AXIS2_PLACEMENT_3D` , `PLANE` (for caps), `VERTEX_POINT` , `B_SPLINE_CURVE_WITH_KNOTS` , `EDGE_CURVE` , `ORIENTED_EDGE` , `EDGE_LOOP` , `FACE_OUTER_BOUND` and `FACE_BOUND` , `ADVANCED_FACE` , `B_SPLINE_SURFACE_WITH_KNOTS` , `CLOSED_SHELL` , `MANIFOLD_SOLID_BREP` , `ADVANCED_BREP_SHAPE_REPRESENTATION` , the product definition chain ( `PRODUCT` , `PRODUCT_DEFINITION` , `SHAPE_DEFINITION_REPRESENTATION` and friends), and the geometric context with length units (millimetre), plane-angle units, and an uncertainty value (set it to about one tenth of `eps` ).

A bicubic patch entity looks like this (argument order from memory; check it against the schema):

```
#40=B_SPLINE_SURFACE_WITH_KNOTS('',3,3,((#1,#2,#3,#4),(#5,#6,#7,#8),
(#9,#10,#11,#12),(#13,#14,#15,#16)),.UNSPECIFIED.,.F.,.F.,.F.,(4,4),(4,4),
(0.,1.),(0.,1.),.UNSPECIFIED.);
```

The knot vector is written as _distinct values plus multiplicities_ , not as a flat list. Real numbers in STEP must contain a decimal point ( `1.` or `1.0E-3` , never `1` or `1e-3` ), so write one number formatter and test it.

**Writer design rules:** (1) a pure function from the in-memory B-rep and options to a `String` , with no global state; (2) **deterministic output** (stable entity ordering and numbering, fixed number format) so `insta` snapshots are meaningful; (3) entity IDs assigned by a single counter in one place; (4) every B-rep face stores `same_sense` explicitly, and the writer never flips orientation silently; (5) a built-in self-check pass that re-reads its own output with a tiny parser and verifies that every `#n` reference resolves. **Develop the writer in parallel with the geometry.** Start P1-19 and P1-20 with a synthetic solid (a box with one bicubic bulging face) so the STEP work does not wait for the layout experiment. Real geometry then plugs in later.

### 18.7 Validation harness

#### **Automated checks on every exported cell:**

1. **Pure-Rust topology check:** edge-use count, closedness, orientation consistency, no degenerate faces.

2. **FreeCAD import script** (run with the FreeCAD command-line executable, a dev-only Python dependency): read the file, then assert the shape is valid, has exactly one solid, and has a positive volume. Also run FreeCAD's shape check and fail on any reported error.


3. **Independent volume check:** compute the volume of the region `abs(f - c) <= t` by dense grid sampling (for example 300 samples per axis) or Monte Carlo with a fixed seed, and require that FreeCAD's volume agrees within 1 percent (tighten after you see real numbers). A wrong sign convention or a missing cap face shows up here immediately.

4. **Round trip stability:** export, import, re-export (when the importing tool allows it) and compare face and edge counts.

**Manual checks (record results in** **`docs/interop-matrix.md` ):** open the same file in at least one commercial CAD system and one other free viewer. For each, record: opens or not, solid or shell or surfaces only, any healing messages, and whether a Boolean cut with a simple block succeeds. This matrix is the real definition of STEP validity, so grow it every release.

### 18.8 Phase 1 task table (about 61 developer-days)

|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P1-00|Layout experiment on one gyroid<br>cell: section curves, n-gon split,<br>Coons-Newton; throwaway<br>prototype is fine (Python with<br>NumPy is acceptable, never<br>merged into the product)|GEO|5|P0-06|Written report: which strategy<br>works, with images; decision D-<br>001 recorded|
|P1-01|Expression arena, hash-consing,<br>scalar and batched evaluators|GEO|2|P0-06|Unit tests pass; building the same<br>expression twice returns the<br>same id|
|P1-02|Symbolic gradient and simplifier|GEO|2|P1-01|Gradient matches finite<br>differences at 1000 random<br>points per preset|
|P1-03|Parser with source spans and<br>readable errors|GEO|2.5|P1-01|Grammar tests plus a snapshot<br>test of error messages|
|P1-04|Presets, reference-value tests,<br>periodicity tests|GEO|1|P1-02|All four presets verified against a<br>trusted reference|
|P1-05|Fuzz targets for the parser and<br>the expression printer|GEO|0.5|P1-03|10 minutes of fuzzing with no<br>panic|
|P1-06|Newton point projection with<br>explicit failure modes|GEO|1.5|P1-02|10,000 random starts converge or<br>fail cleanly; none panic|


|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P1-07|Planar section curve tracer<br>(seeds, predictor-corrector,<br>closing, exit detection)|GEO|3|P1-06|Traced curves satisfy the<br>tolerance; closed loops close to<br>within<br>`eps`|
|P1-08|Layout builder: sub-box<br>classification, vertices, edges|GEO|4|P1-00, P1-<br>07|Planar graph produced for the<br>gyroid cell|
|P1-09|n-gon splitting and interior curves|GEO|3|P1-08|Every face of the graph is a quad|
|P1-10|Layout validator (edge-use, Euler<br>characteristic, orientation)|GEO|1.5|P1-09|Validator passes on gyroid, P, D;<br>fails on a deliberately broken<br>layout|
|P1-11|B-spline basis, knot vectors, curve<br>and surface evaluation|GEO|2|P0-06|Partition of unity and derivative<br>tests pass|
|P1-12|Curve fitting with banded solve|GEO|2|P1-11|Fits section curves under<br>`eps`;<br>planar curves stay planar|
|P1-13|Coons-Newton sampler with fold<br>detection|GEO|2|P1-06, P1-<br>09|No folds on the test cell;<br>boundary samples match curves<br>exactly|
|P1-14|Surface fit with fixed boundary<br>control points (separable solve)|GEO|3|P1-11, P1-13|Interpolates corners; boundary<br>control points bit-identical to the<br>curves|
|P1-15|Error estimator and refinement<br>loop with a control-point budget|GEO|2|P1-14|Reports achieved error; never<br>silently accepts a bad patch|
|P1-16|Slow reference error checker and<br>property tests|GEO|1.5|P1-15|Estimator agrees with brute force<br>within the stated margin|
|P1-17|B-rep data structures and skin<br>assembly with topology checks|GEO|3|P1-10, P1-<br>15|Skins form closed, consistently<br>oriented shells|
|P1-18|Cap faces from box-face section<br>curves and box-edge segments|GEO|3|P1-17|Full sheet cell is one closed<br>manifold shell|
|P1-19|STEP writer core: numbering,<br>number formatting, header, self-<br>check|GEO|3|P0-06|Synthetic box round-trips<br>through the self-check parser|
|P1-20|STEP geometry and topology<br>entities, product structure|GEO|2|P1-19|Synthetic curved-face solid<br>imports into FreeCAD as a valid<br>solid|
|P1-21|`insta`snapshots and a<br>determinism test|INF|1|P1-20|Two runs produce byte-identical<br>files|
|P1-22|FreeCAD validation script and CI<br>job|INF|2|P1-20|CI fails on an invalid solid|


|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P1-23|Numerical volume check|GEO|1.5|P1-18, P1-<br>22|FreeCAD volume within the<br>agreed percentage of the<br>numerical volume|
|P1-24|Commercial CAD import matrix|GEO|1|P1-23|Matrix committed with results<br>and screenshots|
|P1-25|`tpms-cli`: formula in, STEP and a<br>statistics report out|GEO|1|P1-23|One command reproduces the<br>exit-criteria cell|
|P1-26|Minimal wgpu window with<br>raymarched implicit preview|GFX|3|P0-16|Gyroid renders interactively;<br>changing<br>`c`updates in real time|
|P1-27|`criterion`benchmarks for<br>projection, tracing, fitting|INF|1|P1-15|Baseline numbers stored in the<br>repo|
|P1-28|Spike report, ADR-004 (patch<br>layout), decision log updates|ARCH|1|all|Report merged; Phase 2 scope<br>confirmed or adjusted|


**Critical path:** P1-00, P1-08, P1-09, P1-13, P1-14, P1-17, P1-18, P1-23, P1-25. Everything else (field crate, B-spline basics, STEP writer on synthetic geometry, raymarch preview) can run in parallel. With one developer, expect about 12 to 13 weeks of focused work, or about 18 with the 1.5x planning buffer; with three, about 5 weeks of focused work, or about 8 with the buffer. A 7-week Phase 1 is realistic only with about three developers working in parallel.

### 18.9 Phase 1 exit criteria and contingency triggers

#### **Exit criteria (all required):**

1. For a gyroid sheet cell ( `L = 10 mm` , `c = 0` , a chosen `t` ), the maximum estimated geometric error is at most `1e-3 * L` , and the report lists it.

2. The exported STEP imports as a single valid solid in FreeCAD, and in at least one commercial CAD system, with no healing needed.

3. FreeCAD's volume matches the independent numerical volume within the agreed percentage.

4. One command ( `tpms-cli` ) reproduces everything from the formula, and the export is byte-deterministic.

5. The same pipeline also works for Schwarz P and Schwarz D (it does not have to be pretty, but it must be valid).

6. The spike report, ADR-004, and the interop matrix are merged.


**Contingency triggers (decide the thresholds now so nobody argues later):**

|Trigger|Action|
|---|---|
|P1-00 report is inconclusive after 5 days|Take fallback (b), mesh-derived layout with<br>exact projection, and continue|
|P1-08 through P1-10 exceed 12 days in total|Stop, review with the whole team, consider<br>fallback (a) or (b)|
|The B-rep passes the Rust topology check<br>but FreeCAD reports an invalid shape|Isolate with the synthetic solid; compare<br>against a FreeCAD-exported file of a similar<br>shape before touching the geometry|
|STEP opens in FreeCAD but not in the<br>commercial CAD tool|Try the other schema string (D-006), then<br>check entity subset and unit declarations<br>before anything else|
|Fit error cannot reach<br>`eps`within the<br>control-point budget|Check layout quality (badly shaped quads)<br>before raising the budget|
|Total spike effort passes 1.5 times the<br>estimate|Invoke fallback (c): plan v0.1 around mesh<br>export, and move B-spline export to v0.2|
