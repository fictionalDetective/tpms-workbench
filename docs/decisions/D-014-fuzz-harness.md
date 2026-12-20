# D-014: Parser and printer fuzzing use a dependency-free seeded harness

- **Status:** accepted
- **Date:** 2026-12-20
- **Deciders:** project maintainer (delegated to the agent for P1-05)
- **Guide:** §18.8 P1-05 (`Fuzz targets for the parser and the expression printer`,
  acceptance `10 minutes of fuzzing with no panic`); §45 testing strategy (`Fuzzing`
  row: `cargo-fuzz` for formula parser, project loader, STEP writer inputs);
  §8 Rust version and dependency policy; D-002 licence/dependency policy

## Context

Guide §45 names `cargo-fuzz` as the fuzzing tool, and §18.8 asks P1-05 for fuzz
targets for the parser and expression printer with 10 minutes of fuzzing and no
panic. `cargo-fuzz` is not installed on the development laptop, is not a workspace
dependency, requires a nightly toolchain plus compiler runtime support for libFuzzer,
and its targets normally add `libfuzzer-sys` and `arbitrary` crates. The workspace
pins stable Rust 1.100.1 (`rustfmt`, `clippy` only), forbids new dependencies without
explicit approval, and P1-05 is a half-day task.

The acceptance is about confidence after sustained, varied input, not about the
particular fuzzing engine. The parser and printer are pure functions over `&str` and
`&Arena` with typed results, so a seeded generator can exercise them from a standard
library binary target with no external tooling and can be replayed exactly.

## Decision

**Implement the P1-05 fuzz targets as a standard-library, seeded mutation harness in
`crates/tpms-field/tests/support/fuzz/`, runnable as
`cargo run -p tpms-field --release --example fuzz -- <parser|printer|both>`.**

- **No new dependency, no nightly toolchain, no `Cargo.toml` change.** The harness
  uses a SplitMix64 generator (`Rng`) and shares its modules between the example
  runner (`crates/tpms-field/examples/fuzz.rs`) and deterministic integration tests
  (`crates/tpms-field/tests/fuzz.rs`).
- **Parser target.** Inputs come from a seeded mix of grammar-shaped expressions,
  mutations of a corpus (the four preset formulas and parser test formulas), token
  sequences, random ASCII, arbitrary Unicode, and nesting wrappers up to 300 levels.
  Each input is capped at 8,192 bytes. Every call must return without panicking; on
  error the span must lie on UTF-8 boundaries with matching line, column, message and
  `Display`; on success the root and parameter table must be valid, the printer must
  accept the tree, and re-parsing the printed form must yield the same root and table
  with zero added nodes and idempotent output.
- **Printer target.** A seeded mix of printable grammar trees (including `i32::MIN`
  exponents, subnormal constants and subtraction), arbitrary arenas (all node kinds
  including `Sign`, negative/zero/NaN/infinite/subnormal/random constants, missing or
  invalid parameter tables and cross-arena ids) and forced cases for every
  `PrintError` variant. Every call must return without panicking, print `Ok` output
  must parse, and every error variant must be reached and have a non-empty `Display`.
- **Bounded runs and replay.** A run takes either `--iterations N` or
  `--duration-secs N` (default 600 seconds per selected target) and stops at the first
  property failure or panic. Failures print the seed, iteration, generated context
  and `--seed S --iterations <iteration + 1>` replay command; success prints one
  `RESULT: PASS ...` line with iteration counts and outcome counters. Progress lines
  print every `--progress-secs` seconds (default 30).
- **Acceptance sessions.** P1-05 runs separate parser and printer sessions of at
  least 600 seconds each on the release example binary and records seeds, iteration
  counts, counters and exit codes on the task card and `PROGRESS.md`.

## Consequences

- The fuzz targets run on the pinned stable toolchain with no approval, network or
  extra tooling, and the same seeded loop runs in the gate as fast deterministic
  tests. Replaying a failure is one command with the printed seed and iteration.
- The targets check invariants beyond "does not panic" (span geometry, typed error
  coverage, round-trip equality, zero added nodes, idempotence), so regressions in
  P1-03/P1-04 behaviour fail the run with a small context instead of only crashing.
- Ten minutes of each session produces millions of iterations in release mode, but
  the input space is seeded mutation rather than coverage-guided evolution: there is
  no persistent corpus, no mutation feedback and no OSS-Fuzz integration.
- Guide §45's `cargo-fuzz` choice is not implemented by P1-05. If the project later
  approves `cargo-fuzz` and a nightly toolchain, its targets can reuse this harness's
  generators and round-trip predicates; future fuzz targets (`project loader`, `STEP
  writer`) inherit this decision unless a later decision changes the tooling.
- This decision does not approve new dependencies or a nightly toolchain for any
  other task.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Install and add `cargo-fuzz` with `libfuzzer-sys` / `arbitrary` | Needs explicit dependency approval, a nightly toolchain and toolchain runtime support for a half-day task; not reproducible with the pinned stable workspace on the laptop |
| Rely on the existing parser/printer unit tests only | Deterministic examples already pass but cannot satisfy the 10-minute sustained-input acceptance or explore mutated/Unicode/malformed inputs |
| Write an external Python fuzzer and leave it outside the repository | Not part of the workspace, gate or reproducible task records; duplicates parser/printer knowledge outside the crate |
| Add a property-testing crate such as `proptest` | Still a new dependency and still needs a long-running duration runner; the standard-library harness supplies both without approval |
