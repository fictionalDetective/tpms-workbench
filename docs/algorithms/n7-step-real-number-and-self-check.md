# Algorithm dossier: N7 - STEP real-number formatter and reference self-check

Status: `implemented` (2026-12-26, P1-19; approved 2026-12-26 before production
code)
Used by: `tpms-step::number` and `tpms-step::parser`; guide tasks P1-19
Decision: [D-028](../decisions/D-028-step-writer-core.md)

## Purpose

Serialize finite `f64` values as deterministic ISO 10303-21 (STEP Part 21)
real literals that always contain a decimal point and round-trip exactly, and
validate the writer's own output by re-parsing it and checking that every
`#n` entity reference resolves to a defined `DATA` entity.

## Source

ISO 10303-21 exchange structure and value grammar (as summarized in guide
§18.6: `1.` or `1.0E-3`, never `1` or `1e-3`); pipeline §20 row N7
("STEP real-number formatter and reference self-check"); D-028.

## Interface

- `format_real(value: f64) -> Result<String, StepError>`
  - Rejects NaN and both infinities with `StepError::NonFiniteReal { value }`.
  - Accepts every finite `f64`.
  - Postconditions: the output is non-empty ASCII, contains `.`, contains no
    lowercase `e` or whitespace, and `output.parse::<f64>()` is bitwise the
    same value except that `-0.0` normalizes to `0.0`.
- `self_check(text: &str) -> Result<SelfCheckReport, StepError>`
  - `SelfCheckReport { header_entities, data_entities, references, reals }`
    counts header entities, `#`-numbered `DATA` entities, `#n` reference
    occurrences (header and data) and real literals parsed.
  - Accepts `ISO-10303-21; HEADER; <header entities> ENDSEC; DATA; <#id=
    KEYWORD(args); entities> ENDSEC; END-ISO-10303-21;` with optional ASCII
    whitespace between tokens.
  - Values: reals, integers, single-quoted strings with doubled `''`
    apostrophes, `.ENUM.` literals, `#n` references, parenthesized lists,
    `$` (omitted) and `*` (derived).
  - Errors: `Syntax { line, column, expected }`,
    `UnterminatedString { line, column }`, `RealMissingDecimalPoint { line,
    column, text }`, `InvalidNumber { line, column, text }`,
    `InvalidEntityId { line, column, text }`, `DuplicateEntityId { id,
    first_line, line }`, `UnresolvedReference { id, line, column }` and
    `NestingTooDeep { depth, max }` (maximum list depth `32`).
  - Not a general STEP importer: comments, entity-specific argument schemas,
    escape decoding and geometry semantics are out of scope.

## Pseudocode

`format_real(value)`:

1. If `!value.is_finite()`, return `NonFiniteReal { value }`.
2. If `value == 0.0`, return `"0.0"` (covers `-0.0`).
3. Format `value` with Rust `LowerExp` (`{:e}`), yielding the shortest
   round-trip decimal mantissa and a decimal exponent `exp`; split off the
   optional `-` sign and remove the `.` from the mantissa digits.
4. If `-4 <= exp <= 12`, render plain decimal:
   - decimal point position `point = exp + 1`;
   - `point <= 0`: `sign` + `"0."` + `-point` zeros + digits;
   - `point >= digits.len()`: `sign` + digits + zero padding + `".0"`;
   - otherwise: `sign` + digits before `point` + `"."` + digits after.
5. Otherwise render scientific form: `sign`, first digit, `"."`, remaining
   digits (or `"0"` when one digit), `"E"`, and the signed exponent with an
   explicit `+` or `-`.

`self_check(text)`:

1. Start a character cursor at line 1, column 1; maintain a map of `DATA`
   entity IDs to definition line and a list of reference occurrences with
   locations; count reals.
2. Consume `ISO-10303-21;`, `HEADER;`; parse `KEYWORD(args);` entities until
   `ENDSEC;`.
3. Consume `DATA;`; loop: if the next non-whitespace character is `#`, parse a
   positive `u32` ID, reject `#0`, overflow, missing digits and duplicates
   (`DuplicateEntityId`), then `=`, keyword, arguments and `;`; otherwise
   parse a keyword, which must be `ENDSEC` followed by `;`. Return the entity
   count.
4. Consume `END-ISO-10303-21;` and require only whitespace to end of input.
5. For each recorded reference in source order, reject the first whose ID is
   absent from the `DATA` ID map as `UnresolvedReference`; forward references
   are therefore accepted. Return the four counts.

Argument/list parser (iterative per list, recursion limited to 32 levels):

- Real/integer token: consume digits and `+ - . e E`; if it contains `.` or an
  exponent, require `.` (`RealMissingDecimalPoint` otherwise), parse `f64`,
  require finite (`InvalidNumber`), count as a real; otherwise parse `i64`
  (`InvalidNumber` on overflow).
- String: consume until an unescaped `'` (doubled `''` is one apostrophe);
  raw newline or end of input is `UnterminatedString`.
- Reference: `#` + positive `u32` digits (`InvalidEntityId` on failure),
  record the occurrence; do not resolve yet.
- Enumeration: `.` + `[A-Z][A-Z0-9_]*` + `.`; `$` and `*` are single-token
  values; lists recurse with depth + 1 and reject depth above 32
  (`NestingTooDeep`).

## Complexity

`format_real`: O(number of decimal digits), a few short heap strings per call.
`self_check`: O(bytes) time, O(data entities + references) memory; no
recursion beyond 32 list levels. The writer already holds the whole file in
one pre-sized `String`; self-check walks it once.

## Numerical notes

- Rust's `LowerExp` without precision emits the shortest decimal string that
  round-trips to the same `f64`, including subnormals and extreme exponents;
  rebuilding the same digits with an explicit decimal point/exponent preserves
  that round-trip property.
- `-0.0 == 0.0` so both zeros serialize as `0.0`; callers needing the sign of
  zero must not rely on STEP text.
- Plain notation is capped at exponent 12 for magnitude and floor exponent -4
  for smallness, avoiding long zero runs while keeping typical millimetre
  coordinates readable.
- The parser rejects non-finite parsed reals (for example overflow from
  `1.0E999`), so a syntactically numeric token cannot hide infinity.

## Chosen variant and rejected alternatives

Chosen: shortest round-trip `LowerExp` digits re-rendered into plain or
scientific Part 21 form by one pure function shared by every real value.

- Always scientific notation: valid, but noisy and unlike common CAD exports.
- Rust `Display`/`Debug` verbatim: `1e-5` lowercase exponents and integer-like
  floats without a decimal point violate the Part 21 real requirement.
- External formatter/parser crate: no new dependency approved; the required
  grammar is small enough to own and test.

## Precision tier and tolerance

Deterministic scalar `f64` formatting only; no arithmetic beyond taking the
shortest round-trip decimal representation. There is no tolerance in the
formatter: finite values must round-trip exactly. `StepOptions::uncertainty`
defaults to `1e-3` (one tenth of the Phase 1 `1e-2` fit tolerance) and is a
validated option, not part of `format_real`.

## Test oracles and invariants

- Table cases for zero, negative zero, integers, fractions, boundary
  exponents (`-4`, `12`, `-5`, `13`), `f64::MIN_POSITIVE`, `f64::MAX`,
  `f64::MIN`, a subnormal and non-finite inputs.
- Seeded property test (fixed SplitMix64 seed, deterministic) over 1000
  finite bit patterns: output contains `.`, has no lowercase `e` or
  whitespace, parses back to the same bits (apart from zero sign), and is
  stable across repeated calls.
- Parser oracle: hand-written valid files (forward references, `$`, `*`,
  doubled apostrophes, real with exponent decimal point) pass with exact
  counts; malformed files (unresolved/duplicate/zero/overflow IDs, missing
  decimal point, malformed number, unterminated string, missing sections,
  trailing content, excessive nesting) fail with the expected typed error.
- Writer round-trip: a synthetic 102-entity box graph with 159 references and
  66 reals finishes, passes `self_check`, and is byte-identical across two
  runs.

## Benchmark plan

No hot path: formatting runs once per exported real value and self-check runs
once per completed file. A future large-sheet export benchmark (P1-27) should
record entity count, bytes and self-check time; optimize only if self-check
exceeds export time materially.

## Results

Measured on 2026-12-26 with `cargo test -p tpms-step` (details and exact test
counts in `docs/tasks/P1-19.md`):

- all formatter table cases matched the pinned strings; non-finite inputs
  returned `NonFiniteReal`;
- 1000 seeded finite bit patterns round-tripped exactly with `.` in every
  result;
- the synthetic box produced 102 `DATA` entities, 159 resolved references and
  66 reals, parsed cleanly for both AP242 and AP214 headers, and repeated
  exports were byte-identical;
- malformed-input tests covered every typed parser error listed above.

## Approval

Approved by the user in chat (`go`) on 2026-12-26 together with D-028 before
production code; implementation/tests completed the same day.
