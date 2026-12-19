# TPMS Workbench

A Windows-first desktop application for designing, validating and exporting triply
periodic minimal surfaces (TPMS) as CAD geometry.

Given a surface family (gyroid, Schwartz P, diamond, and point- and space-group
symmetries thereof), the workbench builds a field, traces the level set, fits it with
B-splines, sews a B-rep and writes STEP AP242 — directly from the field, never through
an intermediate mesh.

**Status: Phase 1, geometry spike in progress.** The workspace, the gate and the
tooling work, and `cargo run -p tpms-app` opens the application shell — a window with a menu bar and a
status bar. P1-00 has validated the patch layout in a throwaway prototype
(`docs/reports/P1-00-layout-experiment.md`); the Rust geometry crates are being built.
There is no viewport and no geometry in the product yet, so do not expect a
working workbench in this tree until Phase 1 closes.

## Requirements

| Requirement | Notes |
| --- | --- |
| Windows 10/11 x64 | The only supported host |
| Visual Studio 2022 Build Tools | MSVC toolchain and the Windows SDK |
| Rust | Installed automatically from `rust-toolchain.toml` by rustup |
| `cargo-nextest` | Optional; the gate falls back to `cargo test` |
| `cargo-deny` | For the licence, source and advisory stages |

## Build and check

```powershell
cargo run -p tpms-app      # the application shell: window, menu bar, status bar

cargo xtask check          # fmt + clippy + test: the gate
cargo xtask check --full   # also spdx, deny, doc
cargo xtask check --quick  # re-run only the stage that failed last time
cargo xtask fix            # apply rustfmt (the fmt stage only checks)
cargo xtask check --full; if ($LASTEXITCODE -ne 0) { Get-Content target/xtask/check.log }
cargo xtask docs           # build the docs site into docs/book (needs mdBook)
```

`cargo xtask check` is the only definition of "green". It prints one `PASS`/`FAIL` line
per stage, caps failures at 40 lines, and writes the full text to
`target/xtask/check.log` only when a stage fails — the file is deleted on a green run, so
its presence always means the last gate failed.

## Layout

| Path | Contents |
| --- | --- |
| `crates/tpms-field` | Field AST, parser, symmetries, evaluation, gradients |
| `crates/tpms-trace` | Newton projection of parametric grids onto the level set |
| `crates/tpms-fit` | B-spline fitting and error estimation |
| `crates/tpms-brep` | Topology, instancing, sewing by shared boundaries |
| `crates/tpms-step` | STEP AP242 writer |
| `crates/tpms-proto` | Wire types |
| `crates/tpms-backend` | `ComputeBackend` trait, CPU and GPU implementations |
| `crates/tpms-engine` | Job DAG, cache, scheduler |
| `crates/tpms-render` | wgpu viewport |
| `crates/tpms-app` | The desktop application |
| `crates/tpms-worker` | Remote compute worker |
| `xtask` | Build automation: the gate lives here |

Dependency direction is one-way and enforced by a test (`xtask/tests/architecture.rs`).

## Documentation

| Path | Purpose |
| --- | --- |
| <https://fictionaldetective.github.io/tpms-workbench/> | The docs site (mdBook), deployed from `main` by `.github/workflows/docs.yml` |
| `docs/SUMMARY.md`, `docs/book.toml` | What the docs site publishes, and its configuration |
| `docs/guide/INDEX.md` | The specification, split by section. Start here |
| `docs/guide/NN-*.md` | One section per file; read only the one a task needs |
| `docs/tasks/` | One task card per unit of work |
| `docs/PROGRESS.md` | Resume pointer: one line per finished task |
| `docs/decisions/` | Decision records |
| `AGENTS.md` | Working agreement for human and AI contributors |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Commits must be signed off (`git commit -s`)
under the Developer Certificate of Origin. The gate must be green before a pull
request is opened.

## Licence

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
