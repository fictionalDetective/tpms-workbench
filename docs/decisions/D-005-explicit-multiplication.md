# D-005: Explicit multiplication in formula source

- **Status:** accepted
- **Date:** 2026-12-19
- **Deciders:** project maintainer (delegated to the agent for P1-03)
- **Guide:** §5 decision log — D-004 "Implicit multiplication in formulas", gated
  "before P1-03"; §18.3 parser grammar and decision D-004

> **Numbering.** The guide calls this decision **D-004** in §5 and §18.3. In this
> repository `D-004` is already the patch-layout record from P1-00, so this record takes
> the next free number, **D-005**, and answers to the guide's D-004. The mapping is kept
> in [`docs/decisions/index.md`](index.md).

## Context

Formula authors frequently write `sin(x)cos(y)` or `2x`. The guide's parser grammar has
no implicit multiplication, and §18.3 asks for a decision before the P1-03 parser lands:
supporting `ident(` as multiplication is ambiguous because the same tokens are a function
call in `sin(x)` and a variable-times-parenthesis in `x(y)`. The spike's formulas are the
four presets and user-edited fields in the formula editor, whose diagnostics are driven
by source spans; a surprising parse is worse than an explicit rejection.

## Decision

**Require explicit `*` for multiplication in the spike parser.** Adjacent atoms such as
`sin(x)cos(y)`, `2x` or `(x+y)(x-y)` are rejected with a source span and a message that
says implicit multiplication is not supported and suggests `*`. A later implicit-
multiplication rule, if added, must be specified separately and must not change how
identifier calls are parsed.

## Consequences

- The grammar is exactly the §18.3 grammar with explicit operators; tokenisation stays
  context-free and the printer can always emit unambiguous `*`.
- `ident(` is always a function call. `x(y)` is reported as "`x` is a variable, not a
  function", while an unknown name followed by `(` is reported as an unknown function;
  both diagnostics point at the call and mention multiplication.
- Formulas copied from prose with juxtaposition need one edit before they parse; the
  error message states the fix.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Allow implicit multiplication everywhere | Ambiguous at `ident(` (`sin(x)` versus `x(y)`), needs lookahead and special cases, and makes the printer/round-trip contract harder to reason about |
| Whitespace-sensitive juxtaposition (allow `2 x`, reject `2x`) | Fragile in a text editor and still ambiguous for `x (y)`; two visually similar formulas would parse differently |
| Treat unknown `ident(` as multiplication | Hides typos such as `sni(x)` as products instead of reporting an unknown function; still needs a rule for `2x` and `(x)(y)` |
