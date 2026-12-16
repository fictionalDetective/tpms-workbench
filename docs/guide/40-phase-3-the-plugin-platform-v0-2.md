## 40. Phase 3: the plugin platform (v0.2)

1. **Freeze** **`tpms-proto` v1.** Define versioned types: scalar grids, meshes, B-spline patch sets, result fields, job descriptions. Use protobuf for RPC and `postcard` for internal messages; pass blocks over 1 MB through memory-mapped files.

2. **Write the plugin manifest spec** ( `plugin.toml` ): id, version, `api_version` , kind, entry point, and requested capabilities (filesystem scope, network hosts, GPU, memory and CPU limits).

3. **Process-plugin host:** launch the plugin executable, connect over a named pipe or localhost gRPC, handshake on `api_version` , enforce timeouts, and kill on cancel. Use Windows job objects to cap memory and CPU.

4. **Extension points:** define one trait and one proto service per kind: `FieldProvider` , `Evaluator` , `Solver` , `ComputeProvider` , `Importer` , `Exporter` , and declarative `Panel` .

5. **Declarative panels:** plugins describe UI as JSON (sliders, dropdowns, tables, plots); the host renders it with egui. Plugins never touch host UI types.

6. **Plugin manager UI:** install from a folder or a registry index, show requested capabilities, require user approval, enable and disable, show logs.

7. **SDK and templates:** publish `tpms-plugin-sdk` (Rust) plus a `cargo generate` template and a Python example. Provide a conformance test kit.


8. **Reference plugins:** (a) a metrics plugin (volume fraction, surface area, wall thickness), and (b) a solver wrapper around an external tool run as a separate process.

**Checkpoint:** someone outside the core team builds and installs a plugin using only the docs.
