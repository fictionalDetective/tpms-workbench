# D-036: Criterion benchmarks, stored baselines and the nightly regression policy

- **Status:** accepted (2026-12-29, under the user's instruction to complete the
  deferred Phase 1 items in order)
- **Date:** 2026-12-29
- **Deciders:** project maintainer
- **Guide:** §24 performance budgets; §18.8 P1-27; §8 Rust version and
  dependency policy
- **Related:** D-001, D-002, D-034, D-035, P1-27, P1-28

## Context

P1-27 requires `criterion` benchmarks for projection, tracing and fitting and
stores the baseline numbers in the repository. Guide §24 replaces the
provisional performance budgets with measured baselines after P1-27 and sets
the regression policy: `criterion` benchmarks run nightly on a fixed machine,
and a drop of more than 10 percent against the stored baseline opens an issue
automatically. `docs/performance.md` must keep the current numbers and the
hardware they were measured on.

The project dependency policy (D-002) and the user's instructions make a new
external crate an approval point. The user approved pinned, dev-only
`criterion` 0.8.2 on 2026-12-29 specifically for benchmark targets. It must
never be linked into the shipped `tpms-cli`, the desktop app or any other
normal dependency.

The workspace already had two ad-hoc release examples in `tpms-fit`
(`fit_bench`, `bspline_bench`) that print timings by hand. They have no
statistical treatment, no stored baseline and no comparison step, so they
cannot enforce the §24 regression policy.

## Decision

Add `criterion = "0.8.2"` as a workspace dependency used only from
`[dev-dependencies]` and `[[bench]]` targets of `tpms-trace`, `tpms-fit` and
`tpms-brep`, record measured baselines as versioned JSON under
`docs/performance/`, and enforce the 10 percent regression policy with a
nightly GitHub Actions workflow and a small dependency-free Python checker.

In practice:

- **Dependency isolation** - `criterion` is a workspace entry pinned to
  `0.8.2` and appears only under `[dev-dependencies]` in the three crate
  manifests that own bench targets (`tpms-fit` also lists the internal
  `tpms-field` crate as a dev-dependency for analytic bench fixtures; it is
  not a new external crate). `cargo tree -p tpms-cli -e normal` and
  `cargo tree -p tpms-app -e normal` contain no `criterion`; Cargo's dev
  dependency edges never reach normal binaries, and the bench targets are
  `harness = false` binaries that are not built by `cargo build` or
  `cargo xtask check` (clippy still lints them, and the gate must pass).
  `Cargo.lock` records the transitive dev-only graph; `cargo deny` still
  passes.
- **Targets** - four bench binaries:
  - `tpms-trace --bench projection`: gyroid `Field::eval` and `Field::grad`
    over 64 deterministic points, and Newton `project` batches for gyroid and
    Schwarz P at level 0.5, `tol = 1e-10`, with 64 converging starts filtered
    once at setup.
  - `tpms-trace --bench tracing`: gyroid level-0 `trace_section` on `X = 0`
    over `[-pi, pi]^2`, `build_layout` on `[0, 2*pi]^3`, `split_layout` on that
    layout and `sample_patch` on the first split quad at the default 17x17
    resolution.
  - `tpms-fit --bench fitting`: gyroid `fit_curve` on the longest `X = 0`
    section polyline at level 0.25; fixed-boundary `fit_patch` and
    `fit_patch_refined` on the smooth product-bump patch
    `z = 0.5 + 0.05 sin(pi x) sin(pi y)` (21x21 samples, cubic, tolerance
    `3e-3`, budget 12 control points for the refined case); the 81x81
    `estimate_patch_error` on the refined bump; and `refine_patch_edges` on
    the 4x4 cubic planar edge set.
  - `tpms-brep --bench fitting`: `assemble_sheet` for one full gyroid cell at
    `t = 0.5` with `FitOpts::default()` overridden to `tolerance = 1e-2`,
    after precomputing the two `split_layout` inputs outside the timed
    closure.
- **Method** - setup (arena/field construction, tracing the fit input,
  converging-start filter, split layouts, initial fit validation) runs once
  before the timed closure; timed closures use `std::hint::black_box` on
  inputs and outputs (criterion's `black_box` is deprecated in 0.8.2). There
  is no wall-clock threshold assertion in `cargo test`: timing tests on
  shared CI are noisy, and the baseline check is the enforcement point.
- **Stored baselines** - `docs/performance/baseline-windows-i7-10510u.json`
  is the reference-host baseline collected from criterion's
  `target/criterion/<group>/<benchmark>/new/estimates.json` files with
  `python tools/bench/baseline.py collect`. Schema
  `tpms-bench-baseline/1` stores, per benchmark, mean, median and the 95
  percent confidence interval of the mean in nanoseconds, plus a label
  naming the host, toolchain and date. `docs/performance.md` is the human
  record of the current numbers, hardware, method, and which §24 budget
  rows are measured versus still provisional.
- **Checker** - `tools/bench/baseline.py` is dependency-free Python. `collect`
  writes a baseline JSON; `check` compares the current criterion means with a
  stored baseline: exit 0 when every stored benchmark is present and no mean
  is more than 10 percent above the stored mean (override with
  `--max-regression`), exit 1 on a regression or a missing benchmark, and
  exit 2 when the check itself cannot run (missing directory or malformed
  baseline). It lives in `tools/` as dev-only tooling, like the FreeCAD
  scripts, and is not shipped.
- **Nightly workflow** - `.github/workflows/bench.yml` runs at 03:17 UTC
  daily (and on `workflow_dispatch`) on `ubuntu-24.04`, with the pinned
  Rust 1.100.1 toolchain. It runs the four `cargo bench --locked` targets
  with `--noplot` and calls `baseline.py check` against
  `docs/performance/baseline-ubuntu-24.04.json`. On a regression (exit 1) it
  opens a new issue titled
  `Performance regression: nightly criterion benchmarks`, or comments on the
  existing open one, and fails the job. When dispatched with
  `mode = collect`, the run instead collects and uploads the candidate
  baseline as an artifact so the stored file is always produced by the same
  workflow. The Ubuntu baseline was collected this way on 2026-12-29 (run
  `52431497802`, `mode = collect`): its 14 means are committed in
  `docs/performance/baseline-ubuntu-24.04.json`, so scheduled runs now
  compare against it; the artifact path remains as the refresh mechanism.
- **Honest scope of "fixed machine"** - a GitHub-hosted `ubuntu-24.04` runner
  is a runner class, not one physically fixed machine: the VM may land on
  different CPU models between runs. Three hosted runs of effectively the
  same code spread from 25-31 percent faster to 20-61 percent slower than the
  stored baseline across all 14 benchmarks: collect run `52431497802`
  (2026-12-29 02:14 UTC, the baseline), scheduled run `52454472362` (05:11
  UTC, `assemble_sheet` console time 1.050 s vs the baseline mean 1.515 s),
  and check dispatch `52652556891` (2026-12-30 01:12 UTC, head `175ff2e`
  with docs-only changes, `assemble_sheet` mean 1.990 s, all benchmarks
  +20.1 to +61.3 percent). The last run therefore verified the check,
  automatic issue creation (issue #3) and job-failure path end to end, but
  the issue was a runner-variance false positive and was closed after
  triage because no benchmark code changed. The threshold is a nightly
  smoke alarm; a regression issue must be triaged as possible runner
  variance (confirm no code change, re-run or refresh with `mode = collect`)
  before it is treated as a code regression. A dedicated fixed or
  self-hosted benchmark runner is an open infrastructure action for P1-28 /
  Phase 2; the same workflow and script can be pointed at one, and the
  Windows reference baseline covers fixed-host local runs today.

Not part of this decision: budgets for features that do not exist yet (GPU
tier 0/1 timings and timestamps, slider latency, cancellation, density
calibration, STL tessellation, CSV/`.tpms` export, startup, idle memory,
installer size, true-thickness offset shells). Those §24 rows stay
provisional and unmeasured until the owning Phase 2 tasks build and measure
them.

## Consequences

- `cargo bench --locked -p <crate> --bench <name>` reproduces every stored
  number on the reference host; `python tools/bench/baseline.py check`
  compares a new run against the stored baseline with the 10 percent policy.
- The gate grows only by linting the bench targets (`clippy --all-targets`);
  `cargo test` does not run benches and the 411-test count is unchanged.
  `Cargo.lock` gains criterion and its transitive dev-only dependencies;
  `cargo deny` and the 102-file SPDX check (four new `.rs` bench files) pass.
- Baseline numbers are machine-, toolchain- and profile-specific. Comparing
  across hosts is not meaningful; the stored JSON carries its label and the
  docs name the hardware, OS and rustc version.
- The Windows reference baseline is a snapshot from 2026-12-29 on a shared
  4-core/8-thread laptop CPU; reruns drift a few percent. It should be
  refreshed deliberately with `baseline.py collect` when the reference host
  or toolchain changes, and the change recorded in `docs/performance.md`.
- `docs/performance/baseline-ubuntu-24.04.json` holds the Ubuntu runner-class
  baseline collected from the workflow's first `mode = collect` dispatch
  (run `52431497802`, 2026-12-29); every nightly run checks against it, and
  `mode = collect` refreshes the candidate artifact on demand. The Windows
  reference baseline stays the fixed-host comparison for local runs, and the
  two baselines are never compared with each other.
- The first scheduled run before the baseline was committed (run
  `52454472362`, 2026-12-29 05:11 UTC, head `06e83f1`) exposed a condition
  order bug in the pre-baseline fallback: the collect step wrote
  `baseline-ubuntu-24.04.json`, the upload step's `hashFiles` test then saw
  the new file and skipped the upload, and the check step compared the run
  against its own fresh collection. Its console times were also 25-31 percent
  faster than the baseline collected three hours earlier. The workflow now
  records baseline presence in a `Check for committed Ubuntu baseline` step
  before any write and gates collect/upload/check on that output, so the
  no-baseline fallback uploads its artifact and does not check, and a
  committed baseline is checked, never overwritten by a scheduled run.
- The single hosted `mode = check` dispatch (`52652556891`) exercised the
  failure path end to end: `baseline.py check` exited 1, the workflow opened
  issue #3 titled `Performance regression: nightly criterion benchmarks`
  with the full report and run link, and the job failed. Every benchmark was
  20-61 percent slower than the stored baseline only because the VM was
  slower; the issue was closed as runner variance, and the fixed-runner
  action is carried into the P1-28 spike report.
- Future benchmark groups (for example preview or export) add targets the
  same way: a `[[bench]]` target, a stored baseline produced by the same
  script, and a row in `docs/performance.md`.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Nightly `#[bench]` from libtest | Requires a nightly compiler; the repository pins stable Rust 1.100.1. |
| Keep hand-timed release examples (`tpms-fit/examples/*_bench.rs`) | No statistics, no stored baseline, no automated comparison; they remain ad-hoc local tools only. |
| `criterion` as a normal dependency or in production crates | Would ship the benchmark harness; dev-only placement keeps `tpms-cli` and the app unaffected (verified with `cargo tree -e normal`). |
| `cargo-criterion` or criterion's default plotting output in CI | Adds a tool dependency and gnuplot/plotter noise; text output plus the `new/estimates.json` files already carry mean, median and confidence intervals, so the workflow uses `--noplot` and the small Python checker. |
| Wall-clock assertions inside `cargo test` | Flaky on shared CI runners and slows the every-commit gate; the nightly baseline check is the enforcement point, matching guide §24. |
| Only a self-hosted fixed runner | No self-hosted machine is provisioned; GitHub-hosted `ubuntu-24.04` is the available automatable runner, labelled honestly as a runner class, and the script is portable to a self-hosted runner later. |
| Single global threshold on total suite time | Hides which benchmark regressed; per-benchmark stored means with a 10 percent limit name the offending benchmark in the issue body. |
