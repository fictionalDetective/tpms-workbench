# Performance baselines

Guide §24 asks for measured baselines in place of the provisional budgets
after P1-27, and for `docs/performance.md` to keep the current numbers and the
hardware they were measured on. This page is that record for the Phase 1
geometry pipeline: field evaluation, Newton projection, section tracing,
layout and splitting, sampling, curve and surface fitting, and full unit-cell
sheet assembly. Decision record: [D-036](decisions/D-036-benchmarks-and-performance-baselines.md).
Task card: [P1-27](tasks/P1-27.md).

## Reference host and build

| Item | Value |
| --- | --- |
| Machine | Windows 10 Pro 19045 x64 (build 19045), 7.83 GiB RAM |
| CPU | Intel Core i7-10510U, 4 cores / 8 logical threads, 1.80 GHz base (2.30 GHz max on this host) |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1, `x86_64-pc-windows-msvc` |
| Profile | Cargo `bench` profile (release optimizations), `cargo bench --locked` |
| Harness | `criterion` 0.8.2 (dev-only, D-036); default sampling (100 samples, 3 s warm-up, 5 s measurement), except the full-cell bench with 10 samples and 5 s measurement |
| Measured | 2026-12-29 |
| Stored baseline | `docs/performance/baseline-windows-i7-10510u.json` (`tpms-bench-baseline/1`) |

The host is a shared 4-core/8-thread laptop CPU, not an isolated benchmark
machine. Reruns drift by a few percent and fast benchmarks occasionally show
outliers; the stored JSON keeps mean, median and the 95 percent confidence
interval of the mean so that noise is visible. These numbers are a snapshot
of this host and toolchain, not a cross-machine budget.

## How to reproduce

From the repository root (release `bench` profile, Windows host above):

```powershell
$env:RUSTC_WRAPPER=''; $env:CARGO_BUILD_JOBS='3'
cargo bench --locked -p tpms-trace --bench projection -- --noplot
cargo bench --locked -p tpms-trace --bench tracing -- --noplot
cargo bench --locked -p tpms-fit --bench fitting -- --noplot
cargo bench --locked -p tpms-brep --bench fitting -- --noplot

# Refresh the stored baseline after a deliberate change (records mean,
# median and mean confidence interval in nanoseconds):
python tools/bench/baseline.py collect --criterion-dir target/criterion `
  --label "Windows 10 Pro 19045 x64, Intel Core i7-10510U (4C/8T), rustc 1.100.1, release profile, 2026-12-29" `
  --output docs/performance/baseline-windows-i7-10510u.json

# Check a fresh run against the stored baseline (10 percent policy):
python tools/bench/baseline.py check --criterion-dir target/criterion `
  --baseline docs/performance/baseline-windows-i7-10510u.json
```

`baseline.py check` exits 0 when every stored benchmark is present and no mean
is more than 10 percent above the stored mean, 1 on a regression or a missing
benchmark, and 2 when the check cannot run. `--max-regression` overrides the
0.10 limit.

## Benchmark results

All setup (arena and field construction, tracing the curve-fit input,
converging-start filtering, split layouts, fixture validation) runs once
before the timed closure. Times below are per iteration of the timed closure;
the mean is the baseline value compared by `baseline.py` (criterion's `mean`
estimate, the statistic its own change report uses). Criterion's console
`time:` line prints the slope estimate instead, which differs from the stored
mean by a fraction of a percent; the table and JSON are authoritative for the
regression check. Full precision values and confidence bounds are in
`docs/performance/baseline-windows-i7-10510u.json`.

| Benchmark | Workload | Mean | Median | 95% CI of mean |
| --- | --- | ---: | ---: | ---: |
| `projection_field/eval_gyroid_64pts` | Gyroid `Field::eval`, 64 fixed points in `[-pi, pi]^3` | 9.2 µs | 9.2 µs | 9.2 µs – 9.3 µs |
| `projection_field/grad_gyroid_64pts` | Gyroid `Field::grad`, same 64 fixed points | 48.6 µs | 48.6 µs | 48.3 µs – 48.9 µs |
| `projection/project_gyroid_level0.5_tol1e-10` | 64 converging Newton projections, gyroid, level 0.5, `tol = 1e-10` | 182.6 µs | 183.1 µs | 181.3 µs – 183.9 µs |
| `projection/project_schwarz_p_level0.5_tol1e-10` | 64 converging Newton projections, Schwarz P, level 0.5, `tol = 1e-10` | 133.0 µs | 130.5 µs | 130.7 µs – 135.5 µs |
| `tracing/trace_section_gyroid_x0` | Gyroid level 0, `X = 0` section over `[-pi, pi]^2`, default `TraceOpts` | 731.4 µs | 732.0 µs | 725.9 µs – 737.1 µs |
| `tracing/build_layout_gyroid` | Gyroid level 0 layout of `[0, 2*pi]^3`, default `LayoutOpts` | 4.11 ms | 4.10 ms | 4.09 ms – 4.13 ms |
| `tracing/split_layout_gyroid` | `split_layout` of that layout, default `SplitOpts` | 17.61 ms | 17.64 ms | 17.56 ms – 17.65 ms |
| `tracing/sample_patch_gyroid_quad_17x17` | `sample_patch` on the first split quad, 17x17 (`DEFAULT_PATCH_RESOLUTION`) | 722.7 µs | 727.0 µs | 720.2 µs – 725.1 µs |
| `fitting/fit_curve_gyroid_x0_curve` | `fit_curve` on the longest gyroid `X = 0`, level-0.25 section polyline, default `FitOpts` | 83.9 µs | 82.4 µs | 83.1 µs – 84.9 µs |
| `fitting/fit_patch_bump_21x21_4x4` | `fit_patch`, bump patch 21x21 grid, cubic 4x4 controls, tolerance 1.0 | 75.3 µs | 75.5 µs | 75.0 µs – 75.6 µs |
| `fitting/fit_patch_refined_bump_21x21` | `fit_patch_refined`, same grid, tolerance `3e-3`, budget 12 controls | 9.00 ms | 9.08 ms | 8.96 ms – 9.04 ms |
| `fitting/estimate_patch_error_bump_81x81` | `estimate_patch_error` on the refined bump at 81x81 | 4.39 ms | 4.41 ms | 4.37 ms – 4.41 ms |
| `fitting/refine_patch_edges_bump_4x4` | `refine_patch_edges` on the 4x4 cubic planar edge set | 2.2 µs | 2.2 µs | 2.2 µs – 2.2 µs |
| `fitting_unit_cell/assemble_sheet_gyroid_t0.5` | `assemble_sheet`, full gyroid cell, `t = 0.5`, tolerance `1e-2` field units, splits precomputed | 1.790 s | 1.786 s | 1.775 s – 1.807 s |

Notes on what each group covers:

- **Projection** - gyroid `Field::eval` and `Field::grad` on 64 fixed points
  in `[-pi, pi]^3`; Newton `project` on 64 starts per preset around an exact
  level-0.5 point (`SurfaceSpec.tol = 1e-10`, default `ProjectOpts`). Starts
  that do not converge in the setup filter are excluded, so `project_*`
  measures successful projections only.
- **Tracing** - gyroid level 0 at `tol = 1e-10`. `trace_section` is one
  `X = 0` section over `[-pi, pi]^2`; `build_layout` covers the full
  `[0, 2*pi]^3` cell; `split_layout` and `sample_patch` consume that layout
  and its first quad (17x17 samples, `DEFAULT_PATCH_RESOLUTION`).
- **Fitting** - `fit_curve` fits the longest gyroid `X = 0`, level-0.25
  section polyline with default `FitOpts`. The bump benchmarks fit the
  analytic patch `z = 0.5 + 0.05 sin(pi x) sin(pi y)` on a 21x21 grid:
  `fit_patch` with 4x4 cubic controls and tolerance 1.0, `fit_patch_refined`
  with tolerance `3e-3` and a 12-control budget, `estimate_patch_error` on
  the refined surface at 81x81, and `refine_patch_edges` on the 4x4 cubic
  planar edge set.
- **Full unit-cell fit** - `assemble_sheet` for a gyroid cell at `t = 0.5`
  with `FitOpts { tolerance: 1e-2, ..Default::default() }`, measuring both
  fitted skins, caps and validation after precomputing the two split layouts.
  This is the guide §24 "fit of one unit cell" row.

For context, the `tpms-cli` release binary from P1-25 on this same host took
2855.465 ms end to end for the physical gyroid cell (fit stage 2686.520 ms)
and 871.814 ms for Schwarz P (fit stage 812.056 ms) at the physical
`L = 10 mm` tolerance of `1e-3 * L = 0.01 mm`, which is a tighter fit
tolerance in field units (`0.01 / (10 / 2*pi) = 0.00628`) than the 1e-2
benchmark above. Those end-to-end timings are machine-specific and are
recorded in [P1-25](tasks/P1-25.md).

## Ubuntu runner baseline

The nightly regression check compares against a second stored baseline,
`docs/performance/baseline-ubuntu-24.04.json`, produced by the `bench`
workflow itself: `workflow_dispatch` with `mode = collect`, run
`52431497802` on 2026-12-29 (bench job 3m21s) on a GitHub-hosted
`ubuntu-24.04` x86_64 runner, Rust 1.100.1, release profile, criterion
default sampling (the full-cell bench 10 samples). Its label is
`Ubuntu 24.04 x64, GitHub-hosted ubuntu-24.04 runner, rustc 1.100.1, release
profile`. Means from that run:

| Benchmark | Mean |
| --- | ---: |
| `projection_field/eval_gyroid_64pts` | 5.7 µs |
| `projection_field/grad_gyroid_64pts` | 37.3 µs |
| `projection/project_gyroid_level0.5_tol1e-10` | 167.9 µs |
| `projection/project_schwarz_p_level0.5_tol1e-10` | 107.1 µs |
| `tracing/trace_section_gyroid_x0` | 741.4 µs |
| `tracing/build_layout_gyroid` | 3.80 ms |
| `tracing/split_layout_gyroid` | 14.68 ms |
| `tracing/sample_patch_gyroid_quad_17x17` | 655.3 µs |
| `fitting/fit_curve_gyroid_x0_curve` | 56.9 µs |
| `fitting/fit_patch_bump_21x21_4x4` | 58.1 µs |
| `fitting/fit_patch_refined_bump_21x21` | 6.41 ms |
| `fitting/estimate_patch_error_bump_81x81` | 3.18 ms |
| `fitting/refine_patch_edges_bump_4x4` | 896 ns |
| `fitting_unit_cell/assemble_sheet_gyroid_t0.5` | 1.515 s |

The Ubuntu numbers are lower than the Windows reference host because the
runner CPU is different (and is not guaranteed to be the same model between
nights). They are the comparison baseline for nightly CI only and must not be
mixed with the Windows reference series: compare Windows runs against
`baseline-windows-i7-10510u.json` and Ubuntu runs against
`baseline-ubuntu-24.04.json`. Median and 95 percent confidence bounds are in
each JSON file.

**Observed runner-class spread.** Three hosted runs of the same benchmarks on
effectively the same code (`06e83f1` for the first two; `175ff2e` after them
changes docs only) landed on different VMs and disagreed far more than the
10 percent threshold:

- run `52431497802` (2026-12-29 02:14 UTC, `mode = collect`, the committed
  baseline): `assemble_sheet_gyroid_t0.5` mean 1.515 s,
  `eval_gyroid_64pts` 5.74 µs.
- run `52454472362` (2026-12-29 05:11 UTC, first scheduled run): criterion
  console times were 25-31 percent faster than the baseline across all 14
  benchmarks (`assemble_sheet` 1.050 s, `eval` 4.26 µs, `split_layout`
  10.63 ms vs 14.68 ms).
- run `52652556891` (2026-12-30 01:12 UTC, `mode = check`, head `175ff2e`):
  means were 20-61 percent slower than the baseline on all 14 benchmarks
  (`assemble_sheet` 1.990 s, `eval` 6.89 µs, `grad` +61.3%,
  `refine_patch_edges` +54.6%). The check exited 1, opened issue #3 with the
  full report and failed the job, verifying the check, issue and failure
  path end to end; the issue was then triaged and closed as runner variance
  because no benchmark code changed.

That is the quantified cost of GitHub-hosted runners not being a fixed
machine: the 10 percent threshold is a nightly smoke alarm for large
regressions, not a precise budget, and VM assignment alone moves
`assemble_sheet` from 1.050 s to 1.990 s across the three runs (about a
factor of two). The committed baseline is one sample of the runner class. A
VM slower than the baseline can open a regression issue with no code change;
triage such an issue by checking that the code is unchanged, re-running or
refreshing the baseline with `mode = collect` (and recording the refresh
here), and closing it as runner variance. A dedicated fixed or self-hosted
benchmark runner is an open action for P1-28 / Phase 2; the Windows
reference host baseline is the fixed-host comparison available locally.

## Guide §24 budget status

P1-27 replaces the provisional note for what exists now. Rows whose feature
does not exist yet stay provisional and are not claimed as measured.

| §24 row | Status after P1-27 |
| --- | --- |
| Fit of one unit cell (CPU, 8 cores); initial goal a few seconds | **Measured**: 1.790 s mean (1.786 s median) for the gyroid cell on the 4-core/8-thread reference host, single-threaded scalar pipeline (`fitting_unit_cell/assemble_sheet_gyroid_t0.5`). Within the "a few seconds" initial goal; P1-25 physical CLI fit stage is 2.687 s at the tighter `0.01 mm` tolerance. |
| Projection, tracing and curve/surface fitting microbenchmarks | **Measured**: the 14 stored baselines above. |
| Preview frame (tier 0) at 1080p, mid-range discrete GPU; 16 ms target | Provisional. P1-26 recorded a smoothed ~16.8 ms UI frame interval on an NVIDIA MX250 in a debug build, but that is not a 1080p GPU-timestamp measurement; a real measurement needs the GPU timestamp path (not built). |
| Preview frame on integrated GPU; 33 ms target with resolution scaling | Provisional; not measured. |
| Slider movement to visible update; 50 ms | Provisional; P1-26 confirmed the uniform-only redraw path visually but did not instrument latency. |
| UI thread blocked by any computation; never more than 100 ms | Provisional; not measured. |
| Cancellation of a running job; under 100 ms | Provisional; no job engine yet (Phase 2). |
| Density calibration per specimen (CPU, 8 cores); under 2 s uniform, 10 s gradient/heterogeneous | Provisional; not implemented (Phase 2). |
| Offset-shell construction and fit per cell; a few seconds, P2-00 records the baseline | **Measured baseline (P2-00, 2026-01-02): about 30 s per cell single-threaded** on the reference host (Windows i7-10510U, release, standalone prototype, gyroid `L = 10 mm`, 192 skin patches on two offset surfaces): const total `29,949 ms` (sampling + fit `28,241 ms`), linear total `31,350 ms` (sampling + fit + continuation/refit `29,697 ms`); STEP ~`90 ms`, STL ~`30 ms`, thickness measurement + CSV ~`590 ms`. This **overruns the "a few seconds" initial goal**; the overrun is recorded with a revised estimate and a performance work item in [P2-04](tasks/P2-04-true-thickness-shell.md). The constant-offset sheet fit (no true-thickness shell) remains the measured unit-cell row above. |
| STL tessellation and write (1M triangles); under 2 s | Provisional; STL writer not implemented. |
| CSV export and `.tpms` project save; under 100 ms | Provisional; CSV and `.tpms` writers not implemented. |
| Startup to interactive window; under 2 s on an SSD | Provisional; not measured. |
| Idle memory; under 300 MB | Provisional; not measured. |
| Installer size; about 60 MB | Provisional; not measured here. |

## Regression policy and nightly workflow

- **Policy (guide §24)** - a mean more than 10 percent above the stored
  baseline fails the comparison and opens an issue automatically. A stored
  benchmark missing from a run (for example because a fixture was skipped) is
  also a failure. Per-benchmark means are compared, so the issue names the
  benchmark that moved.
- **Nightly workflow** - `.github/workflows/bench.yml` runs at 03:17 UTC every
  day and on `workflow_dispatch` (`mode = check | collect`) on
  `ubuntu-24.04` with the pinned Rust 1.100.1 toolchain. It runs the four
  bench targets with `--locked --noplot`, then
  `python3 tools/bench/baseline.py check --baseline
  docs/performance/baseline-ubuntu-24.04.json`. On exit 1 it opens a new issue
  titled `Performance regression: nightly criterion benchmarks` (or comments
  on the existing open one) with the report and run link, then fails the job.
- **Ubuntu baseline** - `docs/performance/baseline-ubuntu-24.04.json` stores
  the 14 means from the first `mode = collect` dispatch (run `52431497802`,
  2026-12-29). Nightly runs check the fresh run against it; `mode = collect`
  still produces a candidate artifact on demand (for example after a
  deliberate baseline refresh or a runner-image change), and the stored file
  is updated only by committing that artifact after review.
- **Fixed-machine caveat** - a GitHub-hosted `ubuntu-24.04` runner is a runner
  class, not one physically fixed machine: three hosted runs of effectively
  the same code spread from 25-31 percent faster to 20-61 percent slower than
  the stored baseline (see the Ubuntu runner baseline section), far beyond the
  10 percent threshold, and the one hosted `mode = check` dispatch so far
  produced exactly such a runner-variance issue (#3, closed after triage).
  The committed Ubuntu baseline is one runner-class sample; treat a nightly
  regression issue as a smoke alarm that may be runner variance until
  triaged. The committed Windows baseline covers the fixed reference host
  locally. For strict fixed-machine enforcement, point the same workflow and
  `tools/bench/baseline.py` at a self-hosted runner or the reference host.
- **Not in per-commit CI** - the `ci` gate lints and compiles the bench
  targets (`clippy --all-targets`) but does not run them, so ordinary pushes
  stay fast. Benchmark regression enforcement is the nightly workflow, as
  guide §24 specifies.
