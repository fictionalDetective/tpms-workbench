# D-010: Gradient scope is thickness, level and target density per cell/region

- **Status:** accepted
- **Date:** 2026-12-19
- **Deciders:** project maintainer
- **Guide:** §5 D-015; §19; §29
- **Evidence:** [Purpose, scope and traceability](../purpose.md)

> **Numbering.** Guide §5 calls this decision **D-015**. In this repository it is
> **D-010**; the mapping is kept in [`docs/decisions/index.md`](index.md).

## Context

"Gradient TPMS" can mean grading cell size, wall thickness, level, relative density or
material assignment. Cell-size grading changes the cell topology and breaks the
identical-cell assembly path; it needs a different meshing or conformal-mapping
strategy. The product purpose requires spatial variation through configurable
mathematical distribution functions, but does not require every parameter to be graded
in v0.1.

## Decision

v0.1 gradient mode grades **target wall thickness, level and target relative density**
per cell/region. The supported distribution functions are linear, radial, smoothstep and
formula-defined (using the existing parser). The user can bind a distribution to each
graded parameter and preview it as a plot and a viewport map. Cell-size grading and
blended heterogeneous transitions are deferred to a later release with their own
assembly decision. Material variation is recorded as relative density and metadata, not
as a simulation result.

## Consequences

- The gradient editor is a table of parameter, distribution, start/end values and units.
- The engine evaluates maps per cell/region and calibrates density locally.
- The UI states that cell size is constant in v0.1.
- The project schema stores the distribution definitions, not sampled values.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Grade cell size too | Breaks cell topology and instancing; needs a new assembly strategy and much more time |
| Formula-only gradients | Powerful but not discoverable for the stated users; a guided editor is still needed |
| Grade material properties | v0.1 has no solver; it would imply simulation the product does not provide |
