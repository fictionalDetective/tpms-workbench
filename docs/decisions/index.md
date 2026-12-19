# Decision records

One page per decision, numbered in the order they were made:

```
docs/decisions/D-001-rust-first.md
docs/decisions/D-002-license-policy.md
docs/decisions/D-003-direct-field-tracing.md
```

The numbering is the guide's (`D-NNN`). The three below are ADR-001..003 in the Phase 0
task table — same records, one naming scheme.

| Record | Subject |
| --- | --- |
| [D-001](D-001-rust-first.md) | Rust-first language policy |
| [D-002](D-002-license-policy.md) | Licence and dependency policy |
| [D-003](D-003-direct-field-tracing.md) | Direct-from-field tracing, never mesh-to-NURBS |

Note on the directory: guide §5 puts decision records in `docs/decisions/D-NNN.md`, while
§9.5 says "create `docs/adr/`". One location is kept — `docs/decisions/` — with §5's
naming and §9.5's ADR numbering preserved in each title.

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
