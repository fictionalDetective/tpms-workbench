## 7. First day: machine setup

1. Install **Visual Studio Build Tools 2022** with the _Desktop development with C++_ workload (MSVC linker and Windows SDK).

2. Install Rust with `rustup` , choosing the `x86_64-pc-windows-msvc` toolchain.

3. Install Git, VS Code (with rust-analyzer), and optionally Windows Terminal.

4. Install cargo tools:

```
cargo install cargo-nextest cargo-deny cargo-about cargo-cyclonedx cargo-wix
cargo-generate sccache
```


5. Install WiX Toolset v4 (the .NET tool) for the MSI installer.

6. Install **FreeCAD** (to validate STEP output) and **RenderDoc** (GPU debugging).

7. Set `RUSTC_WRAPPER=sccache` to speed up the heavy wgpu/egui builds.

**Checkpoint:** `rustc --version` , `cargo --version` , and `cargo nextest --version` all work in a fresh terminal.
