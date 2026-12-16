# D-001: Rust-first language policy

- **Status:** accepted
- **Date:** 2026-12-16
- **Deciders:** project maintainer
- **Guide:** §8 (Rust version and dependency policy), §9.5 (ADR-001)

## Context

The workbench is a Windows-first desktop application that renders an implicit field on
the GPU, projects millions of points onto a level set, solves sparse least-squares
systems, and writes a binary-adjacent text format consumed by CAD kernels. It has to run
on integrated graphics, ship as an MSI, and load third-party plugins safely.

Those constraints point at one language with: a mature GPU abstraction, a native window
and immediate-mode UI story, predictable numeric performance, no garbage collector in
the frame loop, and a sandboxed guest format for plugins.

## Decision

All product code is Rust, 2024 edition, pinned to an exact compiler in
`rust-toolchain.toml` (currently 1.100.1), targeting `x86_64-pc-windows-msvc` and
`wasm32-wasip2`.

`unsafe_code` is forbidden workspace-wide. Numeric code is `f64`.

Non-Rust code is permitted only where it cannot ship inside the product:

- scripts that validate output (FreeCAD Python for STEP round-trips),
- build, packaging and CI configuration (PowerShell, YAML, WiX XML),
- an external solver process, if one is ever needed — that requires its own decision
  record and must remain optional at runtime.

## Consequences

- One toolchain to install, pin, cache and upgrade; CI matches local builds exactly.
- The plugin boundary is WASM, not a C ABI, so a plugin cannot corrupt the host by
  pointer arithmetic.
- No C++ geometry kernel is available. B-spline fitting, topology and the STEP writer
  are ours to implement and to get wrong — which is why the gate, oracles and golden
  hashes carry so much weight in this project.
- The UI toolkit choice is effectively made here too: `egui`/`eframe`/`wgpu`, upgraded
  together because they share exact versions.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| C++ with Qt | Memory-safety burden on parsers handling untrusted files; MSVC+Qt packaging; licence review for a public repo |
| Python with NumPy | Cannot meet the frame budget or the point-projection throughput; packaging a Python runtime into an MSI is a project of its own |
| Rust core with a C++ geometry kernel | Doubles the build, the CI matrix and the debugging surface for a kernel we would still have to validate |
| TypeScript/Electron | Memory footprint on a 8 GB machine; GPU access through a browser layer; distribution size |
