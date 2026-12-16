## 10. Workspace scaffolding

Create the workspace root `Cargo.toml` :

```
[workspace]
resolver = "2"
members = ["crates/*", "xtask", "sdk/tpms-plugin-sdk"]
[workspace.package]
edition = "2024"
license = "Apache-2.0"
rust-version = "1.100"
[workspace.dependencies]
glam = "*"
nalgebra = "*"
faer = "*"
serde = { version = "1", features = ["derive"] }
thiserror = "1"
tracing = "0.1"
```

Pin real versions once you pick them; `*` is a placeholder only.

Create these crates (all `cargo new --lib` except where noted):

|Crate|Responsibility|
|---|---|
|`tpms-field`|Field AST, parser, symmetries, evaluation, gradients|
|`tpms-trace`|Newton projection of parametric grids onto the<br>level set|
|`tpms-fit`|B-spline fitting and error estimation|
|`tpms-brep`|Topology, instancing, sewing by shared boundaries|
|`tpms-step`|STEP AP242 writer|
|`tpms-proto`|Wire types and protobuf definitions|
|`tpms-backend`|`ComputeBackend`trait plus CPU and GPU<br>implementations|
|`tpms-engine`|Job DAG, cache, scheduler|


|Crate|Responsibility|
|---|---|
|`tpms-render`|wgpu viewport|
|`tpms-app`(bin)|egui application|
|`tpms-worker`(bin)|Remote worker|
|`xtask`(bin)|Build automation|


Dependency direction must stay one-way: `field` has no dependencies on other TPMS crates; `trace` depends on `field` ; `fit` on `trace` ; `brep` on `fit` ; `step` on `brep` ; `engine` on all of those; `app` on `engine` and `render` . Enforce this with a CI check (for example `cargo-depgraph` or a simple test over `cargo metadata` ).

Add `xtask` commands as you need them: `cargo xtask ci` , `cargo xtask dist` , `cargo xtask licenses` , `cargo xtask sbom` .

**Checkpoint:** `cargo build --workspace` and `cargo nextest run` pass on empty crates.
