# D-029: STEP B-rep geometry/topology entities, units context and product structure

- **Status:** accepted (approved by the user with `go` on 2026-12-26,
  together with N8, before P1-20 production code)
- **Date:** 2026-12-26
- **Deciders:** project maintainer
- **Guide:** §18.6 `tpms-brep` and `tpms-step` design; §18.7 validation;
  §18.8 P1-20; §20 `Brep`/`Shell` and `write_step` contract; pipeline §20
  STEP/B-rep rules
- **Related:** D-026 (B-rep entities and explicit `same_sense`), D-027
  (planar caps and closed sheet cells), D-028 (STEP writer core), N7 (real
  formatting and self-check), N8 (entity graph emission and grammar extension),
  P1-19, P1-20, P1-21, P1-22, P1-24

## Context

P1-19 delivered a deterministic, dependency-free Part 21 core in `tpms-step`:
schema-parameterized header, one entity-ID counter, one always-decimal
real-number formatter, Part 21 text/value emission and a built-in self-check
parser. It has no typed geometry/topology construction, no `tpms-brep`
dependency, no `write_step` entry point, no geometric context or product
structure, and makes no CAD-validity claim.

P1-20 must emit the STEP entity subset named in guide §18.6 for a validated
[`Brep`], with explicit `Face::same_sense`, loop and edge-use orientations
preserved, knots written as distinct values plus multiplicities, length units
in millimetres, plane-angle units in radians, a geometric uncertainty and the
product-definition chain. The pipeline contract is a pure deterministic
function `write_step(&Brep, &StepOptions) -> Result<String, StepError>`, and
the P1-20 acceptance criterion is that a synthetic curved-face solid imports
into FreeCAD as a valid solid. The dependency architecture already permits the
one local edge `tpms-step -> tpms-brep`.

The P1-19 value grammar has no complex entity instance and no typed parameter.
The guide-required units/context entities need both: FreeCAD/OCCT writes units
and the combined geometric context as complex instances such as
`( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )`, and the
uncertainty needs a typed value such as `LENGTH_MEASURE(1.0E-3)`. D-028
expected P1-20 to add the context without changing the self-check; that
expectation is revised here in the additive sense only: P1-20 adds exactly
these two Part 21 forms to the core writer and self-check grammar without
changing any existing simple-entity output, numbering, real formatting or
error behaviour.

## Decision

**Implement schema-parameterized STEP AP242/AP214 B-rep export as a pure
`write_step` function over a validated `Brep`, with internal typed entity
emitters, complete millimetre/radian/uncertainty geometric context and product
structure, and additive complex-entity/typed-parameter support in the core
writer and self-check.**

- **Dependency and public API.** `tpms-step` adds only the internal production
  dependency `tpms-brep` (and `tpms-fit` as a dev-dependency for the synthetic
  fixture if needed); no external dependency, no `insta`, no `tpms-field` or
  `tpms-trace` production dependency, no `unsafe`, no production
  `unwrap`/`expect`/panicking data indexing and no lint silencing. The new
  high-level public entry point is
  `write_step(brep: &Brep, options: &StepOptions) -> Result<String, StepError>`.
  Materialising the output uses internal typed entity emitters in a private
  `tpms-step` module rather than a new public entity-builder API. The core
  gains only the syntax primitives required by the context:
  `StepValue::Typed { name, value: Box<StepValue> }` and
  `StepWriter::add_complex_entity(parts: &[(&str, &[StepValue])])`.
  `StepError` gains `InvalidBrep { source: BrepError }` (with `Error::source`
  exposing it) and `EmptyComplexEntity`; existing variants keep their
  meanings.
- **Validation and purity.** `write_step` first constructs `StepWriter` with
  `options` (so invalid uncertainty is reported as `InvalidUncertainty`), then
  calls `validate_brep(brep)`, mapping any validator error to
  `StepError::InvalidBrep { source }` before any geometry is emitted. It never
  reads the clock or environment and never mutates the input. Repeated calls
  with the same `Brep` and `StepOptions` produce byte-identical text. Shell
  validation guarantees closed manifold usage before any file is produced.
- **Entity graph and fixed emission order.** IDs come only from the single
  `StepWriter` counter, starting at `#1`, in this fixed dependency order:
  1. product/application chain: `APPLICATION_CONTEXT`,
     `APPLICATION_PROTOCOL_DEFINITION`, `PRODUCT_CONTEXT`, `PRODUCT`,
     `PRODUCT_DEFINITION_FORMATION`, `PRODUCT_DEFINITION_CONTEXT`,
     `PRODUCT_DEFINITION`, `PRODUCT_DEFINITION_SHAPE`,
     `PRODUCT_RELATED_PRODUCT_CATEGORY`;
  2. geometric context: three complex unit entities, the uncertainty entity
     and the complex geometric representation context;
  3. all vertices in `Brep::vertices` order (`CARTESIAN_POINT` then
     `VERTEX_POINT`);
  4. all edges in `Brep::edges` order (control points, curve, then
     `EDGE_CURVE`);
  5. all faces in `Brep::faces` order (geometry/support entities, then
     geometry, loops/bounds and `ADVANCED_FACE`);
  6. all shells in `Brep::shells` order (`CLOSED_SHELL` then one
     `MANIFOLD_SOLID_BREP` per shell), with no map iteration or reordering;
  7. the identity `AXIS2_PLACEMENT_3D` for the shape representation, then
     one `ADVANCED_BREP_SHAPE_REPRESENTATION` listing that placement and the
     solids in shell order, then `SHAPE_DEFINITION_REPRESENTATION`.
  A multi-shell validated `Brep` therefore becomes one closed solid per shell
  in one shape representation; it is not a product assembly (D-008 scope).
- **Product and geometric context metadata.**
  - AP214 (`StepSchema::Ap214`): `APPLICATION_CONTEXT('core data for
    automotive mechanical design processes')`;
    `APPLICATION_PROTOCOL_DEFINITION('international standard',
    'automotive_design', 2000, #application_context)`.
  - AP242 (`StepSchema::Ap242`, default): `APPLICATION_CONTEXT('Managed model
    based 3d engineering')`; `APPLICATION_PROTOCOL_DEFINITION('international
    standard', 'ap242_managed_model_based_3d_engineering', 2014,
    #application_context)`. Both variants were accepted by the installed
    FreeCAD 26.3.0 reader in reference probes.
  - `PRODUCT_CONTEXT('', #application_context, 'mechanical')`;
    `PRODUCT` id is `options.file_name`, name is `options.description`,
    description `''`; `PRODUCT_DEFINITION_FORMATION('','',#product)`;
    `PRODUCT_DEFINITION_CONTEXT('part definition', #application_context,
    'design')`; `PRODUCT_DEFINITION('design','',#formation,#pd_context)`;
    `PRODUCT_DEFINITION_SHAPE('','',#product_definition)`;
    `PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#product))`;
    `SHAPE_DEFINITION_REPRESENTATION(#product_definition_shape,
    #advanced_brep_shape_representation)`.
  - Units are complex instances in the standard/FreeCAD order: length
    `( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )`, plane angle
    `( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )`, solid angle
    `( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )`.
    `UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(uncertainty), #length_unit,
    'distance_accuracy_value','confusion accuracy')` carries
    `options.uncertainty` (default `1e-3`).
    The context is `( GEOMETRIC_REPRESENTATION_CONTEXT(3)
    GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#uncertainty))
    GLOBAL_UNIT_ASSIGNED_CONTEXT((#length,#plane_angle,#solid_angle))
    REPRESENTATION_CONTEXT('','3D Context with UNIT and UNCERTAINTY') )`.
- **Geometry/topology argument schemas.** Entity arguments follow the
  parameter-first AP214/AP242 forms confirmed against FreeCAD/OCCT exports:
  `CARTESIAN_POINT('',(x,y,z))`, `DIRECTION('',(x,y,z))`,
  `AXIS2_PLACEMENT_3D('',#location,#axis,#ref_direction)`,
  `PLANE('',#axis2_placement)`, `VERTEX_POINT('',#point)`,
  `B_SPLINE_CURVE_WITH_KNOTS('',degree,(#controls),.UNSPECIFIED.,.F.,.F.,
  (multiplicities),(knots),.UNSPECIFIED.)`,
  `EDGE_CURVE('',#start_vertex,#end_vertex,#curve,.T.)`,
  `ORIENTED_EDGE('',*,*,#edge_curve,.T./.F.)`,
  `EDGE_LOOP('',(#oriented_edges))`,
  `FACE_OUTER_BOUND('',#loop,.T.)` / `FACE_BOUND('',#loop,.T.)`,
  `ADVANCED_FACE('',(#bounds),#surface,.T./.F.)`,
  `B_SPLINE_SURFACE_WITH_KNOTS('',u_degree,v_degree,((#u0v0,...),...),
  .UNSPECIFIED.,.F.,.F.,.F.,(u_multiplicities),(v_multiplicities),
  (u_knots),(v_knots),.UNSPECIFIED.)`,
  `CLOSED_SHELL('',(#advanced_faces))`,
  `MANIFOLD_SOLID_BREP('',#closed_shell)` and
  `ADVANCED_BREP_SHAPE_REPRESENTATION('',(#identity_placement,#solids...),
  #geometric_context)`.
- **Orientation is explicit and never flipped.** `EDGE_CURVE` always has
  `.T.` because each stored `Edge` curve runs from `Edge::start` to
  `Edge::end`; `EdgeUse::forward` maps directly to `ORIENTED_EDGE`
  `.T.`/`.F.`. `ADVANCED_FACE` writes `Face::same_sense` verbatim. Stored face
  loops are already in face traversal order (outer counter-clockwise, inner
  clockwise around the outward face normal after `validate_brep`), so loops
  are emitted in stored order with `.T.` on both `FACE_OUTER_BOUND` (for
  `Face::outer`) and `FACE_BOUND` (for each `Face::inner`). The writer never
  reverses a control polygon, knot vector, loop, bound list, face list or
  shell list. `PLANE` uses `Plane::origin` and `Plane::normal` as the axis2
  placement location and axis; its reference direction is the deterministic
  normalised cross product of the unit normal with the coordinate axis of
  smallest absolute normal component (lowest index on ties). The shape
  representation placement is the identity `(0,0,0)` / `+Z` / `+X`.
- **Knots, controls and points.** Knots are compressed into consecutive
  distinct values plus multiplicities in their original sorted order, never
  via an unordered map. Surface rows are emitted in `u` order and columns in
  `v` order. One `CARTESIAN_POINT` is emitted per `Brep` vertex and reused by
  `VERTEX_POINT` and by edge endpoints whose control point is bitwise equal
  (guaranteed by validation); every remaining edge control and every surface
  control gets a fresh `CARTESIAN_POINT` in row-major order. No coordinate or
  knot value is rounded outside the single N7 `format_real` formatter.
- **Self-check extension (N8).** The existing simple-entity grammar is
  unchanged. `DATA` additionally accepts `#id = ( KEYWORD(args) ... );`
  complex instances (one or more non-empty parts, one entity ID), and any
  value position additionally accepts a typed `TYPE_NAME(value)` wrapper
  whose name matches `[A-Z][A-Z0-9_]*`. The parser validates typed and complex
  part keywords, rejects empty complex entities, counts each complex instance
  once as a data entity, counts numeric literals inside typed wrappers as
  reals, records and resolves references inside complex parts and typed
  wrappers, and applies `MAX_LIST_DEPTH` to nested lists/typed wrappers.
  Writer complex-entity emission is atomic like `add_entity`: arguments are
  formatted before the ID is allocated, and an empty part list returns
  `EmptyComplexEntity` without changing state.
- **Synthetic curved-face fixture and acceptance.** A hand-built closed solid
  on the 10 mm cell box `[0,10]^3` has six faces: five planar faces (bottom
  plus four sides, with explicit mixed `same_sense` to exercise `.F.` and
  `.T.`) and one bicubic top B-spline face whose 4x4 control net has boundary
  controls at `z = 10` and the four interior controls at `z = 12`. Its four
  top boundary edges are cubic clamped B-splines on the patch boundary; base
  and vertical edges are degree-1 clamped B-splines. The patch is the tensor
  product Bezier surface `z = 10 + 18 u(1-u)v(1-v)` over `[0,10]^2`, so its
  exact enclosed volume is `1000 + 50 = 1050 mm^3` and the tight-knot
  multiplicities are `(4,4)` for both surface directions and `(2,2)` for
  linear curves. Tests assert `validate_brep` reports `V=8, E=12, F=6`,
  one shell, `chi=2`, genus `0`, exact entity counts/lines, explicit
  orientation flags and byte-identical repeated output for both schemas.
  Runtime FreeCAD 26.3.0 validation (dev-only local procedure, later
  institutionalised by P1-22) reads both exported files headlessly, requires
  a valid closed solid with one solid/one shell/6 faces/12 edges, positive
  volume agreeing with 1050 mm^3, and no shape-check errors. No commercial CAD
  result is claimed until the P1-24 interop matrix.
- **Out of scope.** No STL/CSV/`.tpms` export, no app export UI or `tpms-cli`,
  no product assemblies or assembly constraints, no schema selection UI, no
  independent volume checker or dense volume gate (P1-23), no committed
  FreeCAD CI job (P1-22), no commercial-CAD matrix or
  `docs/interop-matrix.md` results (P1-24), no `insta` dependency (P1-21 may
  revisit only with dependency approval), and no change to the inherited
  Schwarz D P1-09 split limitation.

## Consequences

- `tpms-step` can serialize any `Brep` that passes `validate_brep` into a
  deterministic AP242 or AP214 STEP file with explicit product and
  millimetre/radian/uncertainty context; the synthetic curved solid is the
  first CAD-validity-checked output and establishes the entity graph P1-22,
  P1-25 and later sheet exports reuse.
- The core self-check grows two additive grammar forms; all P1-19 tests and
  output stay valid, but future parser work must keep complex instances and
  typed values in the syntax/reference gate. The gate remains a
  writer-grammar checker, not a general STEP importer or CAD validator.
- `tpms-step` now has an internal production dependency on `tpms-brep`, which
  the architecture test already allows; `tpms-fit` enters only as a
  dev-dependency if needed by the synthetic fixture.
- FreeCAD 26.3.0 headless acceptance is recorded as manual evidence for P1-20
  (and AP214/AP242 both remain parameter choices); licensed commercial CAD and
  the volume-agreement gate stay open for P1-23/P1-24.
- README/docs claims must say only that validated B-reps can be exported
  through the library API and that the synthetic curved solid passed FreeCAD;
  there is still no app export UI/command, STL/CSV/`.tpms` path or commercial
  CAD claim.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Omit the geometric context/units/uncertainty or emit only simple entities | Violates guide §18.6 and produces a schema-incomplete file; complex instances and `LENGTH_MEASURE` are required for a portable AP242/AP214 product shape. |
| Extend the core to a general Part 21 parser or add an external STEP crate | No external dependency is approved; only the two emitted forms (complex instance, typed value) are needed, and the self-check remains a writer-grammar gate. |
| Reverse loops or flip `same_sense` inside the writer to suit an assumed CAD convention | Guide §18.6 and D-026 require explicit stored orientation; silent reversal hides topology bugs and breaks the synthetic `.F.` test. |
| Emit one flat collection of faces/shells without the product chain or `ADVANCED_BREP_SHAPE_REPRESENTATION` | Not a valid STEP product shape for CAD import and fails the requested entity subset/product structure. |
| Hardcode only AP242 or only AP214 | The schema is a parameter in D-028 and both headers must be tested in FreeCAD; protocol metadata is selected by the same schema option. |
| Emit each `Brep` shell as a separate file or reject multi-shell B-reps | Validated sheet cells can contain multiple closed shells; one `MANIFOLD_SOLID_BREP` per shell in one representation preserves determinism without claiming multi-body assembly support. |
| Add `insta` snapshots now | Still no approved external dev-dependency; exact byte/line assertions and repeat equality cover P1-20 determinism. |
| Limit P1-20 to Rust-only checks and defer all FreeCAD work to P1-22 | The P1-20 acceptance criterion explicitly requires FreeCAD import of the synthetic curved solid; P1-22 later turns the local procedure into a committed script and CI job. |
| Add a public typed entity-builder API now | The guide contract is `write_step`; private emitters avoid locking a large public surface before multi-body/assembly needs are known. |

## Approval

Approved by the user in chat (`go`) on 2026-12-26 together with the N8
dossier before P1-20 production code. Implementation, tests, the local FreeCAD
26.3.0 curved-solid check and the local gate/docs evidence are recorded in
[`docs/tasks/P1-20.md`](../tasks/P1-20.md) and the N8 Results section.
