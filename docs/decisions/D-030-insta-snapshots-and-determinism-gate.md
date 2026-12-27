# D-030: `insta` snapshots and the STEP export determinism gate

- **Status:** accepted (approved by the user with `go for P1-21` on
  2026-12-27, before implementation and before adding the dependency)
- **Date:** 2026-12-27
- **Deciders:** project maintainer
- **Guide:** §18.6 writer determinism; §18.8 P1-21; pipeline §18 Determinism
  and test conventions
- **Related:** D-028 (STEP writer core), D-029 (STEP B-rep entities and
  product structure), N7, N8, P1-19, P1-20, P1-21, P1-22

## Context

P1-19 and P1-20 deliberately deferred `insta` because no external
dev-dependency had been approved; byte-exact assertions and repeated-export
equality covered determinism for those tasks. P1-21 explicitly requires
`insta` snapshots and a determinism test whose acceptance criterion is that
two runs produce byte-identical files.

The pipeline's test conventions require snapshot tests to use `insta` with
`INSTA_UPDATE=no` set by `xtask`, so the gate never accepts a changed snapshot
automatically. Only the user accepts snapshot changes, through
`cargo insta review`. The pipeline also pins LF handling for `.snap` files and
marks `.step` files as non-text so byte-exact STEP snapshots travel unchanged
between machines.

## Decision

Add pinned `insta` as a dev-only dependency of `tpms-step`, snapshot the
complete AP242 and AP214 exports of the P1-20 synthetic curved solid, add a
determinism test that independently constructs the fixture twice and requires
byte-identical exports, and make `xtask` run tests with `INSTA_UPDATE=no`.

In practice:

- `insta = "1.49.0"` (Apache-2.0) is declared in workspace dependencies and
  used only under `tpms-step`'s `[dev-dependencies]`; `Cargo.lock` pins the
  resolved graph. No production crate gains an external dependency.
- `crates/tpms-step/tests/entities.rs` gains two `insta::assert_snapshot!`
  cases with named snapshots for the full default AP242 and AP214 STEP text
  of the synthetic curved-face solid, stored as committed `.snap` files under
  `crates/tpms-step/tests/snapshots/`. The determinism test asserts byte
  equality of two exports from independently built copies of the fixture and
  checks the stable byte length, LF-only text and terminator.
- `xtask` sets `INSTA_UPDATE=no` on its test stage command (both nextest and
  the `cargo test` fallback). A failed or missing snapshot fails the gate
  without rewriting a `.snap` file; accepting a snapshot change remains a
  user review action through `cargo insta review`.
- `.gitattributes` adds `*.snap text eol=lf` and `*.step -text` so snapshot
  bytes are checked out identically on Windows and Unix.
- The P1-21 baseline snapshots are generated once, inspected, and committed;
  later changes to them require explicit review, not bulk acceptance.

## Consequences

- The complete emitted STEP text for both schemas is guarded, not only selected
  lines and counts; accidental numbering, order, formatting, metadata or
  orientation changes show up as a snapshot diff.
- The gate cannot silently rewrite snapshots. Developers who intentionally
  change output must run `cargo insta review` and accept the diff themselves.
- The dev-dependency graph grows by `insta` and its transitive crates, but
  release binaries and production dependency edges are unaffected; the
  license/advisory/ban gate still covers the lockfile.
- Snapshot acceptance becomes a human review step; this is intentional and
  must not be automated in CI or by `xtask`.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Keep only hand-written substring/count assertions and skip `insta` | P1-21 explicitly requires `insta` snapshots, and partial assertions do not guard the complete deterministic file. |
| Set `INSTA_UPDATE=always` or leave `INSTA_UPDATE` unset in `xtask` | The gate could accept changed snapshots automatically, contrary to the pipeline's snapshot rule. |
| Inline snapshots inside the test source | Blots out the test file with a full STEP document and makes review and byte-level diffs less clear than committed `.snap` files. |
| Add `insta` as a workspace-normal or production dependency | Snapshot testing is test-only; production crates must not pay for or depend on it. |
| Snapshot only the fixed header, or only a hash | A header-only snapshot misses geometry/topology changes; a bare hash provides no reviewable diff. |
| Snapshot real gyroid/Schwarz P sheet exports now | P1-20's validated fixture is the synthetic curved solid; real sheet exports and FreeCAD validation are P1-22/P1-23 work. |
| Add `insta` to every crate pre-emptively | Only `tpms-step` has snapshot requirements in P1-21; other crates add it when their task needs it. |

## Approval

Approved by the user in chat (`go for P1-21`) on 2026-12-27 before
implementation and before adding `insta`. Implementation, snapshot and
determinism evidence, gate results and delivery verification are recorded in
[`docs/tasks/P1-21.md`](../tasks/P1-21.md).
