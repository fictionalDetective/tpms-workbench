# D-007: Explicit Uniform, Gradient and Heterogeneous modelling environments

- **Status:** accepted
- **Date:** 2026-12-19
- **Deciders:** project maintainer
- **Guide:** §5 D-012; §19; §26; §28; §29
- **Evidence:** [Purpose, scope and traceability](../purpose.md)

> **Numbering.** Guide §5 calls this decision **D-012**. In this repository it is
> **D-007**; the mapping is kept in [`docs/decisions/index.md`](index.md).

## Context

The guide provided presets and a node graph that could blend, grade and set thickness,
but no explicit modelling environments. The product purpose names three primary
environments with different parameter sets and validation rules. A node graph is a
powerful composition tool, but it is not a guided workflow for a researcher who wants a
uniform, graded or multi-family specimen.

## Decision

A project has one `ModelMode`: **Uniform**, **Gradient** or **Heterogeneous**. The mode
is a project property, not a separate application or workspace. It configures the
Design workspace, the Specimen panel and the field graph, and it selects the validation
and assembly rules. Switching mode preserves compatible state and warns about parameters
that cannot be carried over. The node graph remains an optional advanced view, not the
primary way to choose a mode.

## Consequences

- The New Project flow and the Specimen panel expose the mode.
- Each mode has its own acceptance workflow and sample project.
- The engine and project schema carry the mode explicitly, so a project cannot be
  reopened with silently different semantics.
- The node graph can be deferred without blocking any of the three environments.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Presets only | Presets choose a family, not a modelling workflow or validation rule |
| Node graph only | Too open-ended for the stated users and hard to validate; first item to cut under schedule pressure |
| Three separate applications | Duplicates UI, project format and export code; contradicts one workbench |
