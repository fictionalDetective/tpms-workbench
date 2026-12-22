# Algorithm dossier: `<name>`

Status: `draft | approved | implemented`
Used by: `<crate::module>`; guide tasks `<IDs>`

## Purpose

Two lines.

## Source

Book, paper, or standard, with algorithm or equation number.

## Interface

Inputs, outputs, preconditions, postconditions, error cases (typed errors).

## Pseudocode

Numbered steps, no recursion unless it is the oracle.

## Complexity

Time, memory, allocations per call (target: zero in the hot path).

## Numerical notes

Stability, conditioning, cancellation risks, edge cases (repeated knots, last span,
`u` equal to the domain end, degenerate or duplicate data).

## Chosen variant and rejected alternatives

Why this one; up to three alternatives, each with the reason it lost.

## Precision tier and tolerance

Deterministic `f64` or fast tier; the tolerance and where it is defined (`tol.rs`).

## Test oracles and invariants

List (see pipeline Section 21).

## Benchmark plan

Sizes, hardware profile, baseline, the threshold that justifies a faster variant.

## Results

Filled after implementation: measured times, measured errors, machine (`cargo xtask env`).

## Approval

Date and decision by the user.
