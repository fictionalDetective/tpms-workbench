# Decision records

One page per decision in `docs/decisions/D-NNN-<slug>.md`, numbered in the order the
records were merged in this repository:

- `D-001` … `D-003` are the Phase 0 ADRs of guide §9.5 (`ADR-001` … `ADR-003`).
- From Phase 1 on, a record takes the next free repository number and states its guide
  reference in the header. The guide's two series both start at 001 and therefore collide
  with the Phase 0 records: the first case is the patch layout decision, which the guide
  calls **D-001** in §5 and §18.1 but **ADR-004** in §18.8/§18.9 — here it is **D-004**.

| Record | Guide reference | Subject |
| --- | --- | --- |
| [D-001](D-001-rust-first.md) | §9.5 ADR-001 | Rust-first language policy |
| [D-002](D-002-license-policy.md) | §9.5 ADR-002 | Licence and dependency policy |
| [D-003](D-003-direct-field-tracing.md) | §9.5 ADR-003 | Direct-from-field tracing, never mesh-to-NURBS |
| [D-004](D-004-patch-layout.md) | §5 D-001 / §18 ADR-004 | Patch layout strategy: section curves, n-gon split, Coons–Newton patches |
| [D-005](D-005-explicit-multiplication.md) | §5 D-004 / §18.3 D-004 | Formula source requires explicit `*` for multiplication |

Note on the directory: guide §5 puts decision records in `docs/decisions/D-NNN.md`, while
§9.5 says "create `docs/adr/`". One location is kept - `docs/decisions/` - with §5's
naming and the guide's ADR labels recorded in each header and in the table above.

## Template

```markdown
# D-NNN: Title

- **Status:** proposed | accepted | superseded by D-MMM
- **Date:** YYYY-MM-DD
- **Deciders:** names

## Context

What forces the decision. Two or three paragraphs, no more.

## Decision

One sentence, then what it implies in practice.

## Consequences

What becomes easy, what becomes impossible, what we now have to maintain.

## Alternatives rejected

Each alternative and the specific reason it lost.
```

## Rules

- A record is written **before** the code that depends on it, not after.
- Superseding a record means writing a new one that says what changed. Do not edit
  history.
- If a pull request changes a public API, a file format, a numeric tolerance or the
  dependency policy, it needs a record. See `GOVERNANCE.md`.
