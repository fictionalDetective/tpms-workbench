# D-008: Gradient and heterogeneous specimens export as a multi-body STEP compound

- **Status:** accepted
- **Date:** 2026-12-19
- **Deciders:** project maintainer
- **Guide:** §5 D-013; §18.6; §19; §21; §24
- **Evidence:** [Purpose, scope and traceability](../purpose.md)

> **Numbering.** Guide §5 calls this decision **D-013**. In this repository it is
> **D-008**; the mapping is kept in [`docs/decisions/index.md`](index.md).

## Context

The guide's lattice payoff assumes identical cells: opposite section curves are
translations and adjacent cap faces cancel, so no Boolean operation is needed. Gradient
and heterogeneous specimens break that assumption. If thickness, level or family varies
between adjacent cells, their cap faces no longer match, and the identical-cell
instancing path cannot assemble a single watertight solid.

## Decision

Uniform specimens keep the cell-instancing path. Gradient and heterogeneous specimens
are assembled from validated per-cell or per-region solids and exported as a STEP
compound/assembly, with interface caps retained. v0.1 does **not** require a Boolean
union or a single fused solid. Each body is validated for closure and orientation, and
the compound is validated as a whole. STL may contain multiple watertight shells.

## Consequences

- The STEP writer needs product/assembly structure and multiple solids, not only one
  manifold solid.
- Interface caps and region boundaries become explicit validation objects.
- The UI and documentation say "compound/assembly", never "single solid", for these
  modes.
- A fused-solid strategy remains a later decision, with continuous-field fitting or
  Boolean union as the candidates.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Boolean union every cell | The guide deliberately avoids Boolean operations for lattice assembly; fragile and slow at scale |
| Continuous field fit over the whole specimen | Attractive long-term, but it needs a new domain layout and is too large for v0.1 |
| STL only for gradient/heterogeneous | Does not meet the stated STEP export purpose |
