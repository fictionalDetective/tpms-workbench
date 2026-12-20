# D-013: Expression printer round-trips grammar trees

- **Status:** accepted
- **Date:** 2026-12-20
- **Deciders:** project maintainer (delegated to the agent for P1-04)
- **Guide:** §18.3 tests (print then parse gives the same hash-consed root);
  §18.8 P1-04 and P1-05 (fuzz targets for parser and expression printer);
  D-005 / repository D-005 (explicit multiplication)

## Context

The §18.3 test list requires a round trip: print an expression and parse it back to
the same hash-consed root. P1-05 will fuzz the parser and the expression printer, so
the printer must be total over arena inputs and return typed errors rather than panic
or loop. The arena and the parser grammar are not identical: the arena has a
`Node::Sign` added in P1-02 that the parser cannot spell, constants are arbitrary
`f64` bit patterns (including negative values, `-0.0`, NaN and infinities), and the
parser has no negative numeric literal because `-x` builds a `Neg` node around a
positive literal. Named parameters are stored on `ParsedExpression` and assigned ids
in first-occurrence order.

Printing a negative `Const` as `-1` would parse back as `Neg(Const(1))`, a different
root, and printing `Sign` or non-finite constants has no grammar spelling at all.
The printer therefore has to define exactly which arena trees are printable and how
they round-trip.

## Decision

**`print_expression(arena, root, parameter_names) -> Result<String, PrintError>`
emits minimally parenthesised formula source for exactly the trees the grammar can
recreate, and returns a typed error for everything else.**

- The walk is iterative (explicit task stack), emits explicit `*` (D-005) and
  lowercase `x`, `y`, `z`, and adds parentheses only when precedence or right-child
  association requires them. `Add(lhs, Neg(rhs))` prints as `lhs - rhs`; `Powi`
  exponents print as signed integers, with `i32::MIN` spelled `(-2)^31` using the
  grammar's nested integer power.
- Non-negative finite constants print in a form that reparses to the same `f64`
  bits (integer digits below `1e16`, otherwise Rust's shortest round-tripping
  decimal/exponent form, which the lexer accepts).
- Typed errors (`PrintError`, `Display` and `std::error::Error`) are returned for:
  unknown expression ids, non-finite constants, negative constants (including
  `-0.0`), missing/invalid/duplicate parameter names, `Node::Sign`, and malformed
  graphs whose child is missing or not earlier than its parent (guarding against
  cross-arena id aliasing and cycles).
- Parameter names are supplied by the caller (normally
  `ParsedExpression::parameters()`); exact round trip requires the table to be in
  first-use order with no gaps, which parsed expressions already satisfy. The
  printer validates names when it prints them and does not rewrite parameter ids or
  canonicalise the tree.

## Consequences

- Every preset and every parsed formula round-trips to the same hash-consed root and
  adds zero nodes; the parser and printer stay exact inverses on grammar trees.
- Unsupported arena trees (`Sign`, negative literal constants, non-finite constants)
  fail with an error instead of silently changing the tree or the evaluated result.
- The printer is bounded by the arena's child-before-parent invariant, so malformed
  or cross-arena graphs cannot cause an unbounded loop, which supports the P1-05
  fuzz target.
- Negative constants must be represented as `Arena::neg(arena.constant(positive))`
  to be printable. A future grammar extension for `Sign`, negative literals or
  simplification belongs in a new decision, not a silent printer rewrite.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Print `Const(-1.0)` as `-1` | Parses back to `Neg(Const(1.0))`, a different hash-consed root; violates the same-root round-trip requirement |
| Canonicalise or renumber parameter ids while printing | Masks caller table mismatches and changes the tree; parsed parameter tables already have a deterministic first-use order |
| Add `Sign` and real-number powers to the parser grammar in P1-04 | Changes the §18.3 grammar and the P1-03 contract; `Sign` is an internal sub-gradient node, not user formula syntax |
| Panic or return only a string on unsupported nodes | Violates the error-value policy, cannot underline/diagnose the offending node, and breaks the P1-05 no-panic fuzz acceptance |
