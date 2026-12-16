## 22. GPU design

**Shared device.** The render and local-compute code use the same `wgpu::Device` and `Queue` , so field samples and patch control points stay in GPU buffers between compute and draw, with no copies across the CPU.

**Shader generation.** Walk the expression arena in index order and emit one WGSL `let` per node, so common subexpressions are shared automatically. Parameters live in a uniform buffer.

- **Parameter change** (slider drag): update the uniform only, with no recompilation. This is what makes sliders feel instant.

- **Formula change:** regenerate WGSL, hash it, and look the pipeline up in a cache keyed by the AST hash; compile in the background (debounced by roughly 150 ms) and keep rendering the old pipeline until the new one is ready.

**Periodicity and precision.** Compute phase from a cell-local coordinate ( `X = 2*pi*fract(x / L)` ), not from the raw world coordinate, so f32 precision does not degrade far from the origin in large lattices.

**Raymarch (tier 0).** A TPMS field is not a distance field, so plain sphere tracing can step too far. Use `step = max(min_step, (abs(f - c) - t) / K)` where `K` is a conservative bound on `abs(grad f)` for the formula (derive it analytically for the presets, or estimate it by sampling and add a safety margin), with a relaxation factor around 0.7 to 0.9. Verify with visual tests: render known views and compare against a fine reference to catch missed thin walls. Normals come from the analytic gradient. A debug mode should colour pixels by step count to find slow regions.

**Newton kernel (tier 2 support).** One thread per sample, workgroup size 64, a fixed iteration count (about 8), a per-sample `converged` flag, and output buffers for position and residual. The CPU then re-polishes unconverged samples and every boundary sample in f64.


**Conformance tests.** A fixed set of input points per preset runs through the CPU f64 evaluator and the GPU f32 kernel. The test asserts agreement within a stated tolerance relative to the cell size (start with `1e-4` ) and records the worst case. Run on a real-GPU machine nightly, and on a software adapter (WARP on Windows) in hosted CI so the pipeline is exercised on every PR.

**Profiling.** Use wgpu timestamp queries around each pass and show them in the diagnostics panel; capture frames with RenderDoc when debugging.
