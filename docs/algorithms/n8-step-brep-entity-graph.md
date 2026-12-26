# Algorithm dossier: N8 - STEP B-rep entity graph emission and complex/typed self-check extension

Status: `approved` (approved with D-029 on 2026-12-26 before P1-20
production code; implemented and validated 2026-12-26)
Used by: `tpms-step` entity emitter, `write_step`, and the additive
complex/typed paths of `tpms-step::parser`; guide task P1-20
Decision: [D-029](../decisions/D-029-step-brep-entities-and-product-structure.md)

## Purpose

Turn a validated `tpms-brep` `Brep` plus deterministic `StepOptions` into one
byte-deterministic ISO 10303-21 STEP file containing the required AP242/AP214
geometry, topology, millimetre/radian/uncertainty context and product
structure, and extend the writer's built-in self-check just enough to parse
the complex entity instances and typed parameter the context uses.

## Source

ISO 10303-21 exchange structure and value grammar (as summarised in guide
§18.6), ISO 10303-42/AP242/AP214 geometry and topology entities (argument
schemas checked against FreeCAD 26.3.0/OCCT 8.0 exports), guide §18.6-§18.8
P1-20, pipeline §20 STEP/B-rep rules, D-026/D-027/D-028 and D-029.

## Interface

- `write_step(brep: &Brep, options: &StepOptions) -> Result<String, StepError>`
  - validates `options.uncertainty` through `StepWriter::new`
    (`InvalidUncertainty`), then validates `brep` through `validate_brep`
    (`InvalidBrep { source: BrepError }`) before emitting geometry;
  - emits the fixed entity graph described below and returns finished text
    only after the built-in `self_check` succeeds;
  - preconditions: caller supplies any `Brep` and `StepOptions`; postconditions:
    on `Ok`, all `#n` resolve and output is byte-identical across repeated
    calls with the same inputs; on error, no partially emitted file is
    returned.
- `StepValue::Typed { name: String, value: Box<StepValue> }`
  - emits `NAME(value)` with `NAME` matching `[A-Z][A-Z0-9_]*`; invalid names
    return `InvalidEntityName`; the wrapper counts toward `MAX_LIST_DEPTH`.
- `StepWriter::add_complex_entity(parts: &[(&str, &[StepValue])]) -> Result<EntityId, StepError>`
  - emits `#id=(KEYWORD(args) KEYWORD(args) ...);\n` with one space between
    parts; requires at least one part (`EmptyComplexEntity`), validates every
    keyword and value, and allocates the ID only after the whole line formats
    successfully (atomic like `add_entity`).
- `self_check(text) -> Result<SelfCheckReport, StepError>`
  - accepts existing simple entities plus complex `#id=(...)` DATA entities
    and typed `NAME(value)` values; `data_entities` counts each `#id` once,
    `reals` counts literals inside typed values, `references` counts refs in
    complex parts/typed values, and every reference must resolve.
- `StepError` additions: `InvalidBrep { source: BrepError }` (source exposed
  through `Error::source`) and `EmptyComplexEntity`.

## Pseudocode

`write_step(brep, options)`:

1. `writer = StepWriter::new(options)?`; `validate_brep(brep).map_err(|source|
   StepError::InvalidBrep { source })?`.
2. Emit and remember IDs for the product/application chain in fixed order:
   `APPLICATION_CONTEXT`, `APPLICATION_PROTOCOL_DEFINITION`, `PRODUCT_CONTEXT`,
   `PRODUCT`, `PRODUCT_DEFINITION_FORMATION`, `PRODUCT_DEFINITION_CONTEXT`,
   `PRODUCT_DEFINITION`, `PRODUCT_DEFINITION_SHAPE`,
   `PRODUCT_RELATED_PRODUCT_CATEGORY`. The application context/protocol
   strings and year are selected by `options.schema`; `PRODUCT` uses file name
   and description from options.
3. Emit complex length/plane-angle/solid-angle unit entities, then
   `UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(options.uncertainty), ...)`,
   then the complex `GEOMETRIC_REPRESENTATION_CONTEXT(3)` combining unit,
   uncertainty and `REPRESENTATION_CONTEXT` parts.
4. For each vertex `i` in ascending order: emit `CARTESIAN_POINT(point)` and
   `VERTEX_POINT(#point)`; store both IDs.
5. For each edge `j` in ascending order:
   - build its curve control-point IDs: first/last reuse the start/end vertex
     point IDs when bitwise equal to the endpoint coordinates; every other
     control emits a fresh `CARTESIAN_POINT`;
   - compress `curve.knots()` into distinct ordered values and consecutive
     multiplicities;
   - emit `B_SPLINE_CURVE_WITH_KNOTS(...,.UNSPECIFIED.,.F.,.F.,...,
     .UNSPECIFIED.)` and then `EDGE_CURVE(#start_vertex,#end_vertex,#curve,
     .T.)`; store the `EDGE_CURVE` ID.
6. For each face `f` in ascending order:
   - emit its geometry support: for a `Plane`, emit origin point, unit axis
     direction, deterministic perpendicular reference direction, placement and
     `PLANE`; for a `BSpline` surface, emit every control point row-major
     (u rows, v columns), compress `knots_u`/`knots_v`, and emit
     `B_SPLINE_SURFACE_WITH_KNOTS` with degrees, control grid rows/columns,
     closed/self-intersect `.F.`, multiplicities and knot values;
   - for `face.outer` emit each edge use as `ORIENTED_EDGE('',*,*,#edge_curve,
     .T. if forward else .F.)`, then `EDGE_LOOP`, then
     `FACE_OUTER_BOUND(#loop,.T.)`;
   - for each `face.inner` loop do the same edge-use/loop emission and emit
     `FACE_BOUND(#loop,.T.)`;
   - emit `ADVANCED_FACE('',(#outer_bound,#inner_bounds...),#surface,
     same_sense if face.same_sense else .F.)`; store its ID.
7. For each shell in ascending order: emit `CLOSED_SHELL` over the shell's
   face IDs in stored order, then `MANIFOLD_SOLID_BREP` over that shell; store
   solid IDs.
8. Emit the identity placement (`CARTESIAN_POINT((0,0,0))`,
   `DIRECTION((0,0,1))`, `DIRECTION((1,0,0))`, `AXIS2_PLACEMENT_3D`), then
   `ADVANCED_BREP_SHAPE_REPRESENTATION('',(#identity,#solids...),#context)`,
   then `SHAPE_DEFINITION_REPRESENTATION(#product_definition_shape,
   #shape_representation)`.
9. `writer.finish()` appends the terminators, runs `self_check` and returns
   the text.

`compress_knots(knots)`:

1. Start empty distinct-values and multiplicities vectors.
2. For each knot in input order, if it equals (`==`) the last distinct value,
   increment the last multiplicity; otherwise append the value and `1`.
3. Return both vectors in original sorted order. Knots are already finite and
   non-decreasing from `tpms-fit`; no map, sort or floating tolerance is used.

`reference_direction(normal)`:

1. Pick coordinate axis `k` with the smallest `abs(normal[k])`, tie-breaking
   `0 < 1 < 2`.
2. Compute `r = cross(unit_axis(k), normal)`, then `length = ||r||` via
   `f64::sqrt` of the squared sum.
3. If `length` is not finite or is zero (impossible for a validated unit
   normal), return a typed `InvalidBrep` fallback rather than dividing or
   indexing without checks; otherwise return `[r[0]/length, r[1]/length,
   r[2]/length]`.

`self_check` extension:

1. Existing preamble/header/footer and simple DATA parsing stays unchanged.
2. In `DATA`, after `#id =`: if the next token is `(`, parse a complex
   instance: require at least one `KEYWORD(args)` part separated by optional
   whitespace until `)`, validate each keyword, parse its arguments with the
   existing value parser, record the single entity ID once, then consume `;`.
3. In value position, if an uppercase identifier is followed by `(`, parse a
   typed value: validate the name as a keyword, increment the nesting depth
   (rejecting above `MAX_LIST_DEPTH`), parse exactly one value, expect `)`,
   and return without counting the wrapper as a list. Numeric literals inside
   still count as reals; references inside are still recorded for resolution.
4. Resolve all recorded references against all DATA IDs, including complex
   instance IDs, after the section as before; reject the first unresolved one
   with its recorded location.

## Complexity

For `V` vertices, `E` edges with total `K_e` control points, `F` faces with
total `K_s` surface controls and `L` loop edge uses, time and output bytes are
linear in `V + E + K_e + F + K_s + L`, plus O(log-ish decimal conversion) per
real by `format_real`; stored IDs are O(`V+E+F+shells`). No map is needed for
emission. The self-check remains O(bytes) with O(data entities + references)
memory. No recursion beyond bounded list/typed depth `<= 32`.

## Numerical notes

- Every coordinate, knot, control value and uncertainty goes through N7
  `format_real`; no arithmetic rounding or tolerance is introduced by the
  writer, and `-0.0` serialises as `0.0` as in P1-19.
- Knot compression uses exact `==` grouping (validated non-decreasing values),
  preserving the distinct values and multiplicities; repeated clamped ends and
  interior repeated knots are therefore emitted without loss.
- Vertex/control reuse for edge endpoints compares input bits (`to_bits`), as
  validation guarantees endpoint agreement; if a caller supplies something
  that would violate this, `validate_brep` rejects it before emission.
- `reference_direction` is the only emitted direction arithmetic; its cross
  product is normalised in scalar `f64`, only for a validated finite unit
  normal, and has a typed fallback for impossible degenerate input.
- The product/graph order and protocol metadata are pure functions of
  `StepOptions`; no clock, locale, environment or hash iteration affects bytes.

## Chosen variant and rejected alternatives

Chosen: internal typed emitters over the existing single-counter `StepWriter`,
fixed leaf-to-parent order, exact stored orientation, compressed knots and
minimal additive grammar support for complex entity instances and typed
parameters.

- External STEP writer/parser crate: no dependency approved; the required
  entity subset and self-check are small and deterministic to own.
- General Part 21 parser with comments/escape decoding/schema checking: not
  needed for the writer self-check; adding it broadens risk and scope.
- Flattening units/context into simple or omitted entities: produces a
  non-portable/incomplete product shape and violates guide §18.6.
- Reversing loops/senses in the writer: hides orientation defects and
  contradicts D-026 and the explicit `same_sense` contract.
- One flat face/shell list without product representation: not a valid
  single-product STEP shape; one solid per validated shell is retained.

## Precision tier and tolerance

Deterministic `f64` serialization tier: no fitting or geometric computation in
the writer. The only option-level numeric value is `StepOptions::uncertainty`
(validated finite non-negative; default `1e-3`, one tenth of the Phase 1 `1e-2`
fit tolerance), written as `LENGTH_MEASURE(...)`. Runtime acceptance uses
FreeCAD's solid validity plus positive volume; exact volume 1050 mm^3 for the
synthetic fixture is evidence only (the independent volume gate is P1-23).

## Test oracles and invariants

- Fixture invariant: hand-built `[0,10]^3` six-face curved solid validates
  with `V=8`, `E=12`, `F=6`, one shell, `chi=2`, genus `0`; the top Bezier
  patch has boundary controls at `z=10`, interior controls at `z=12`, and
  analytic volume `1050 mm^3`.
- Emission invariants: expected entity counts and named lines; surface knots
  multiplicities `(4,4)/(4,4)`, cubic top-edge curves `(4,4)`, degree-1
  curves `(2,2)`; `ADVANCED_FACE` same_sense `.T.`/`.F.` copied, edge-use
  `.F.` preserved, loops not reversed; `FACE_OUTER_BOUND` for outer loops and
  `FACE_BOUND` for inner loops (pinned with a multi-loop planar test or unit
  helper); every output passes `self_check` with all references resolved.
- Determinism oracle: two calls on the same fixture/options produce
  byte-identical strings; AP242 and AP214 differ only in schema/protocol
  metadata as specified; repeated exports with default options are exact.
- Core grammar oracles: complex/typed writer output passes self-check with
  correct entity/reference/real counts; malformed/empty complex entities,
  invalid typed names, excessive nesting, unresolved references inside parts
  and typed values return typed errors; failed `add_complex_entity` leaves the
  buffer and next ID unchanged.
- Failure oracles: invalid `Brep` returns `InvalidBrep` carrying the validator
  error before any file; invalid uncertainty returns `InvalidUncertainty`;
  tests use seeded/hand-built fixtures only, no sleeps/network/order reliance.
- Manual CAD oracle for P1-20: FreeCAD 26.3.0 headless import of AP242 and
  AP214 output reports a valid closed solid with one solid, one shell, six
  faces, twelve edges, positive volume near `1050 mm^3`, and no shape-check
  errors. Commercial CAD and the interop matrix are not part of this oracle.

## Benchmark plan

No hot-path benchmark is required for P1-20: export runs once per requested
file and the graph is linear in the B-rep size. The task card records fixture
entity counts, bytes and FreeCAD validation results; P1-27 may benchmark real
sheet exports later.

## Results

Implemented and validated on 2026-12-26 (details and exact test evidence in
[`docs/tasks/P1-20.md`](../tasks/P1-20.md)):

- `tpms-step` now emits the complete fixed entity graph through private
  emitters and public `write_step(&Brep, &StepOptions)`, with the additive
  `StepValue::Typed`, `StepWriter::add_complex_entity` and self-check support.
- The hand-built synthetic curved solid validates as `V=8, E=12, F=6`, one
  shell, `chi=2`, genus `0`. Default AP242 output is 7,729 bytes and AP214
  output is 7,694 bytes; both pass the built-in self-check with
  `header_entities=3, data_entities=154, references=207, reals=179` and are
  byte-identical across repeated calls. AP214 differs from AP242 only in the
  schema and protocol metadata.
- Entity totals match the pinned graph: 38 `CARTESIAN_POINT`, 12 `DIRECTION`,
  6 `AXIS2_PLACEMENT_3D`, 5 `PLANE`, 1
  `B_SPLINE_SURFACE_WITH_KNOTS`, 12 `B_SPLINE_CURVE_WITH_KNOTS`, 8
  `VERTEX_POINT`, 12 `EDGE_CURVE`, 24 `ORIENTED_EDGE`, 6 `EDGE_LOOP`, 6
  `FACE_OUTER_BOUND`, 0 `FACE_BOUND`, 6 `ADVANCED_FACE`, 1 `CLOSED_SHELL`,
  1 `MANIFOLD_SOLID_BREP`, 1 `ADVANCED_BREP_SHAPE_REPRESENTATION` and 1
  `SHAPE_DEFINITION_REPRESENTATION`, plus 9 product/application metadata
  entities and 4 complex context/unit instances.
  Surface and cubic edge knots are emitted as `(4,4)` multiplicities; degree-1
  edges as `(2,2)`; mixed face `same_sense` and edge-use orientation flags are
  preserved verbatim.
- Headless FreeCAD 26.3.0 read both exported files as valid closed `Solid`
  shapes: 1 solid, 1 shell, 6 faces, 12 edges, 8 vertices, volume `1050.0`
  mm^3, area `603.5156712559492` mm^2 and no shape-check findings
  (`check(True)` returned `None`). The AP242 file SHA-256 was
  `8bbd0b96128ee906d1a180f0a3b4d58e6ab47da7246465be438deacc23af3735`; the
  AP214 file SHA-256 was
  `edd1bd4eb72698058c7d128f0cd8113b772dc6b90d14eeaaf4a9550ce58a8fbd`.
- `cargo test -p tpms-step --locked` passed 30 tests (3 unit, 5 entities, 3
  number, 9 self-check, 10 writer). No external dependency, `unsafe`,
  production `unwrap`/`expect`/panicking indexing or lint silencing was added.
- Deviation/limit: the FreeCAD procedure is a local headless validation run,
  not a committed CI script; commercial CAD and the interop matrix remain
  P1-24, and the independent volume gate remains P1-23.

## Approval

Approved by the user in chat (`go`) on 2026-12-26 together with D-029 before
P1-20 production code.
