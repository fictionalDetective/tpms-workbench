# D-028: STEP writer core, real-number formatting and self-check

- **Status:** accepted (maintainer approval delegated for P1-19; approved before
  implementation)
- **Date:** 2026-12-26
- **Deciders:** project maintainer (delegated to the agent for P1-19)
- **Guide:** §18.6 `tpms-brep` and `tpms-step` design; §18.7 validation; §18.8
  P1-19; §20 `Brep`/`Shell`; pipeline §20 N7
- **Related:** D-026 (B-rep entities and explicit `same_sense`), D-027 (planar
  caps and closed sheet cells), P1-18, P1-19, P1-20, N7

## Context

P1-18 produces closed, validated Euclidean sheet-cell B-reps with explicit
`Face::same_sense`, outer/inner loops, planar caps and shared edges. Nothing
in `tpms-step` serializes them yet: the crate is still a documentation-only
scaffold. Guide §18.6 requires a pure writer function, deterministic entity
ordering and numbering from one counter, a single real-number formatter whose
outputs always contain a decimal point, explicit orientation (never flipped
silently), distinct knot values plus multiplicities, a schema string that is a
parameter, and a built-in self-check that re-reads the emitted text and
verifies every `#n` reference resolves.

P1-19 owns only the writer core: numbering, number formatting, header and
self-check, exercised by a synthetic box round-trip. Geometry/topology entity
builders, the product-definition chain and FreeCAD import of a curved-face
solid are P1-20. Guide §18.6 defers the AP242-versus-AP214 choice to the
interop matrix (called D-006 there, while repository D-006 is relative
density); that matrix cannot be filled before P1-20 emits a CAD-valid file, so
the schema must be a parameter now and both values will be tested later.
`insta` snapshots in the pipeline rules would add an external dev-dependency;
no dependency is approved for P1-19, so deterministic byte assertions stay in
the standard test harness.

## Decision

**Build the `tpms-step` writer core as a dependency-free, deterministic
Part 21 emitter with an explicit schema, one entity-ID counter, one
real-number formatter, and a built-in syntax/reference self-check.**

- **Public core API.** `StepSchema::{Ap242, Ap214}` with identifiers
  `AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF` (default) and
  `AUTOMOTIVE_DESIGN`; `StepOptions { schema, file_name, description, author,
  organization, timestamp, uncertainty }` with fixed deterministic defaults
  (`cell.step`, `TPMS Workbench export`, `TPMS Workbench`, empty organization,
  `1970-01-01T00:00:00`, uncertainty `1e-3` for the Phase 1 `1e-2` tolerance);
  `StepValue::{Real, Integer, Text, Enumeration, Reference, List, Omitted,
  Derived}`; opaque `EntityId`; `StepWriter::{new, add_entity, finish}`;
  `format_real`; `self_check` and `SelfCheckReport`; typed `StepError` with
  `Display`/`Error`. P1-20 adds typed entity builders on top of this core.
- **Header.** `ISO-10303-21;`, `HEADER;`, `FILE_DESCRIPTION((description),
  '2;1');`, `FILE_NAME(file_name,timestamp,(author),(organization),
  'tpms-step <crate version>','TPMS Workbench','');`, `FILE_SCHEMA((schema));`,
  `ENDSEC;` and `DATA;`, using `\n` line endings on every platform. The
  timestamp and names are options, never read from the clock; `uncertainty`
  must be finite and non-negative. P1-20 appends the geometric context with
  millimetre/radian units and the uncertainty value.
- **Real numbers (N7).** `format_real(f64)` rejects non-finite values with
  `NonFiniteReal`; maps both zeros to `0.0`; takes the shortest round-trip
  digits from Rust's `LowerExp` formatting; writes plain decimal for decimal
  exponents `-4..=12` with `.0` appended to integral values, and scientific
  form with uppercase `E` and an explicit exponent sign (`1.0E-5`, `1.0E+13`)
  outside that range. Every real therefore contains `.`, never a trailing
  dot, and re-parses to the same `f64` (except the sign of zero).
- **Text and names.** Text literals double `'`; printable ASCII is literal;
  backslash, control characters and non-ASCII characters are encoded as
  `\X2\` plus four uppercase hex digits (or `\X4\` plus eight) per character
  terminated by `\X0\`. Entity keywords and enumeration values must match
  `[A-Z][A-Z0-9_]*`; invalid ones return typed errors instead of emitting
  malformed Part 21. Lists are limited to `MAX_LIST_DEPTH = 32`.
- **Numbering and emission.** `StepWriter` owns a pre-sized `String` and one
  `Option<u32>` counter starting at `1`; `add_entity` formats and validates
  the complete entity into a scratch line before allocating the ID and
  appending, so failed calls leave writer state and bytes unchanged. Overflow
  returns `EntityIdOverflow`. `finish` appends `ENDSEC;` and
  `END-ISO-10303-21;`, runs `self_check` on the complete text, and returns it
  only after the self-check passes. Header entities stay unnumbered, as in
  the guide's sketch. The writer never emits, drops or flips orientation
  tags; P1-20 must pass `Face::same_sense` explicitly.
- **Self-check.** The built-in parser reads the preamble, header entities,
  `DATA` entities and footer; accepts only the Part 21 value grammar the
  writer emits (reals, integers, strings, enumerations, references, lists,
  `$`, `*`); requires decimal points in every real; rejects duplicate/non-
  positive/malformed entity IDs; allows forward references; and after parsing
  verifies every reference resolves to a `DATA` entity, returning
  `UnresolvedReference` with its location. It is a syntax/reference gate for
  our own output, not a general STEP importer or a substitute for FreeCAD or
  commercial-CAD validation.
- **Scope and constraints.** P1-19 adds no `tpms-brep` dependency yet, no
  external crate, no `unsafe`, no `unwrap`/`expect`/panicking data indexing in
  production, no lint silencing and no guide/toolchain/`tol.rs` edits. The
  synthetic box fixture builds its 102-entity, 159-reference, 66-real graph
  through the generic emitter in tests; typed entity constructors, units
  context, product structure and CAD-valid import are P1-20.

## Consequences

- P1-20 can add schema-specific entity constructors, the geometric context
  and product/assembly structure without changing header, numbering, number
  formatting or self-check.
- Every exported file gets a syntax/reference check for free, and
  deterministic tests can assert exact bytes.
- The parser deliberately accepts only the writer's value grammar and does
  not decode `\X2\`/`\X4\` escapes back to Rust text; P1-20 tests that need
  semantic comparison should compare constructed entity arguments directly.
- AP214 schema validity is only structural until the FreeCAD/commercial-CAD
  interop matrix runs after P1-20; the schema identifier is isolated in one
  enum method.
- Snapshot coverage uses plain byte assertions rather than `insta`; adding
  `insta` later would need a dependency decision.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Use Rust `Display`/`Debug` for floats directly | `1e-5`-style lowercase exponents and values without decimal points violate Part 21/N7; `Debug` still needs rewriting. |
| Always emit scientific notation | Valid but noisy and unlike common STEP exports; fixed/scientific threshold keeps normal coordinates compact. |
| Hardcode AP242 only | Guide §18.6 requires the schema string as a parameter and later tests both AP242 and AP214. |
| Add an external STEP parser/formatter crate | No external dependency is approved for P1-19; the self-check only needs the small emitted grammar. |
| Build a full AST/value round-trip and decode all Part 21 escapes | Not needed to verify syntax and `#n` resolution; increases parser surface before P1-20 defines the entity model. |
| Number header entities or assign IDs in multiple passes | Guide §18.6 requires one counter in one place; the sketch leaves header entities unnumbered. |
| Write the ID prefix before validating arguments | A failed `add_entity` would waste an ID or leave a partial line, making recovery/determinism harder. |
| Use `insta` snapshots now | External dev-dependency was not approved; byte equality assertions provide the same determinism evidence. |
| Implement geometry/topology/product entities in P1-19 | P1-20 owns those; P1-19's synthetic box proves the core and parser without a CAD-validity claim. |
