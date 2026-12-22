# P1-11 - B-spline core feasibility spike (throwaway prototype)

Not product code and not part of the cargo workspace or the gate. This directory holds
the standalone Rust experiment for the D-020 B-spline core choice (guide §5 decision
D-003, §17.3, §18.5, §18.8 P1-11; pipeline §19). It fits one clamped bicubic
tensor-product patch with repeated interior knots, evaluates it with a custom A1-A4
prototype and, when enabled, with `curvo` 0.4.0 and `truck-geometry` 0.5.0, and compares
positions and first derivatives against an independent slow recursive Cox-de Boor / de
Boor oracle.

The result, criteria and recommendation are recorded in:

- `docs/reports/P1-11-bspline-core-spike.md` (report)
- `docs/decisions/D-020-bspline-core.md` (decision record, status proposed)

## Files

| File | Role |
| --- | --- |
| `src/main.rs` | custom A1-A4 prototype, independent recursive oracle, banded Cholesky fixed-boundary separable fit, seeded target, feature-gated `curvo`/`truck-geometry` evaluation, timing |
| `Cargo.toml` | standalone package; optional `curvo-dep` (curvo + nalgebra) and `truck-dep` (truck-geometry) features, both on by default |
| `Cargo.lock` | pinned spike dependency graph (experiment only, never shipped) |
| `out/run-{none,curvo,truck,default}.txt` | release-run logs for each feature variant |
| `out/cargo-tree-{none,curvo,truck,default}.txt` | dependency trees for each feature variant |
| `out/build-times.txt` | clean release build times and unique package counts per variant |

## Reproduce

Needs Rust 1.100.1 (the repository toolchain). From this directory, with the shared
wrapper disabled and bounded build jobs (the development laptop has 8 logical CPUs and
7.8 GiB RAM):

```powershell
$env:RUSTC_WRAPPER=''
$env:CARGO_BUILD_JOBS='3'
cd experiments/p1-11-bspline-spike

# Custom prototype only (uses no external dependency)
cargo run --release --no-default-features

# Custom prototype plus one candidate at a time
cargo run --release --no-default-features --features curvo-dep
cargo run --release --no-default-features --features truck-dep

# All three in one process
cargo run --release
```

The run prints the fitted patch, fit residuals, oracle checks, candidate errors and
best-of-three timing. To reproduce the clean release build times and package counts:

```powershell
$env:RUSTC_WRAPPER=''
$env:CARGO_BUILD_JOBS='3'
cd experiments/p1-11-bspline-spike

foreach ($args in @(
  @('--no-default-features'),
  @('--no-default-features','--features','curvo-dep'),
  @('--no-default-features','--features','truck-dep'),
  @()
)) {
  cargo clean
  Measure-Command { cargo build --release @args }
}

cargo tree --target x86_64-pc-windows-msvc --edges normal --prefix none --no-dedupe --no-default-features
```

The seeded fixture generator is separate dev-only Python tooling at
`tools/oracle/gen_bspline_fixtures.py`; run it from the repository root to regenerate
`crates/tpms-fit/tests/fixtures/bspline_scipy.json`. It needs Python 3.13 with NumPy
2.3.3 and SciPy 1.18.1 and is never shipped.

## Limits

One seeded 7x7 bicubic patch (`41x41` sample grid) with a repeated interior knot, one
smooth target surface, 215 evaluation parameters and one parameter point for timing
(best-of-three). The fitting layer is written in this spike, not supplied by either
candidate crate; `curvo` requires homogeneous positive-weight `Point4` control points and
`truck-geometry` uses `KnotVec`/`Point3`. Candidate validation and error paths are
inspected in source and reported, not exhaustively fuzz-tested. Timing and build numbers
are this machine only; they are evidence for D-020, not a product benchmark. The SciPy
fixture is prepared for the production P1-11 tests and is not consumed by this spike.
