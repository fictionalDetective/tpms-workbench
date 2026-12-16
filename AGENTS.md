# AGENTS.md

TPMS Workbench: a Windows-first Rust desktop app for triply periodic minimal surfaces.
The public spec is `docs/guide/`. **It always wins.** If this file and a guide section
disagree, the guide wins and this file gets fixed.

## Read order, every task, nothing else

1. Last 20 lines of `docs/PROGRESS.md` — the resume pointer.
2. `docs/tasks/<ID>.md` — the card for this task.
3. Only the files you will change.

Never read `docs/guide/full.md`. Open a guide section only when the task card is genuinely
contested, and then only that one section.

## The loop

1. Reply with a plan: files, public API, tests, risks. Ten lines maximum. No code.
2. Wait for `go`.
3. Tests first, then the smallest implementation that passes them.
4. Run the gate after each meaningful edit. Read only the first error.
5. Report: files changed, gate summary lines, what was deferred, any deviation.

## Commands

| Purpose | Command |
| --- | --- |
| Gate | `cargo xtask check` |
| Quick gate | `cargo xtask check --quick` |
| Full suite | `cargo xtask check --full` |
| Format the tree | `cargo xtask fix` (the `fmt` stage only checks) |
| Golden hashes | `cargo xtask golden` |

Until `xtask` exists (that is task P0-07), the gate is
`cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo nextest run --workspace`.

## Hard rules

- No new dependency without explicit approval in the request.
- Never edit `docs/guide/*`, `rust-toolchain.toml`, or a value in `tol.rs` without approval.
- No `unsafe`. No `unwrap`, `expect`, or panicking index on data-dependent paths.
- Every source file starts with `// SPDX-License-Identifier: Apache-2.0`.
- Every new public item gets a doc comment.
- Deterministic tier: scalar or non-fused `f64`, fixed reduction order, never dependent on
  thread count or SIMD width. Fast tier may differ only within a stated tolerance.
- Seeded randomness only; a failing property test prints its seed.
- Never silence a lint. Fix the code or ask.

## Stop rules

- **Three failed attempts on one error: stop.** State what you tried and learned in three
  lines, then ask. Do not keep swinging.
- Guide silent or wrong: stop and say so. Do not invent scope.
- Plan touches more than 3 files or 2 concerns: split into segments and say so before coding.

## Token discipline

- Read line ranges, not whole files. Search before opening.
- Never paste a full log. Point at `target/xtask/check.log` and quote the summary line.
- No tool output over 40 lines: filter it, or write it to a log and report the path.
- Do not re-read a file already in context. Do not restate the task back to the user.

## Done means

Gate green; a test for the new behaviour; public items documented; changelog line if the
change is user-visible; a decision recorded in `docs/decisions/` if one was made; one line
appended to `docs/PROGRESS.md`.
