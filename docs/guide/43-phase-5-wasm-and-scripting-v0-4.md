## 43. Phase 5: WASM and scripting (v0.4)

1. Embed `wasmtime` with the Component Model. Write WIT interfaces for field presets, evaluators, and post-processors.

2. Enforce capabilities: a plugin that tries to read an undeclared path or open an undeclared host must fail. Write tests that prove it.

3. Embed Rhai for user scripting: parameter sweeps, batch export, and custom field formulas. Expose a small, documented host API.

4. Add hot reload and log streaming for plugin authors.
