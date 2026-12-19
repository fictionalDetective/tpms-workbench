## 21. Engine: job model, caching, cancellation

The v0.1 project compiles to the DAG
`Parse -> FieldSpec -> Grade -> Field -> DensityCalibrate -> Layout -> Curves ->
OffsetShell -> Patches -> Assemble -> Export`, plus side branches for previews
(`FieldSamples`, `PreviewMesh`), validation, metrics and project save. Uniform specimens
may reuse one cell definition; gradient and heterogeneous specimens assemble per-cell or
per-region solids into a compound. Each node is a pure function of its inputs.

#### **Cache key.**

```
key = blake3( stage_name || stage_algorithm_version ||
canonical_bytes(inputs) || canonical_bytes(params) )
```

`stage_algorithm_version` is an integer in the code that you **bump whenever a stage's output could change** (a bug fix in fitting, a different default). Without it, a persistent cache silently serves stale geometry after an upgrade. `canonical_bytes` uses a fixed field order, floats as their bit patterns, and no unordered maps. Add a test that serialising the same inputs twice gives identical bytes.

**Chunking.** Patch results are cached per patch ( `key` includes the patch id), so a remote worker that dies after finishing 70 percent of the patches loses only the unfinished 30 percent, and a local re-run reuses finished patches when only a downstream parameter changed.

**Scheduling and priority.** Three priority classes: _interactive_ (preview tiers, must start within one frame and finish quickly), _refine_ (fitted patches, background), and _export_ (user-triggered, may take minutes). A new interactive request cancels any obsolete interactive and refine jobs for the same project revision.

**Cancellation.** Cooperative: each long loop (Newton batches, tracing steps, fit iterations) checks a token at least every few milliseconds, and tests assert cancellation latency under 100 ms for every stage. Cancelled jobs never write partial results into the cache unless the results are valid chunks.


**Persistent cache.** A `redb` database under `%LOCALAPPDATA%\TPMSWorkbench\cache` with a schema version, a size cap, and least-recently-used eviction; an in-memory layer ( `moka` ) in front. Opening a cache with a newer schema than the app understands must not corrupt it (open read-only or ignore it and warn).

**Events to the UI** (over a channel): `JobQueued` , `JobStarted` , `Progress { done, total, stage }` , `ChunkReady` , `JobFinished` , `JobFailed { error, partial }` , `JobCancelled` . The UI never blocks on a job; it renders the latest tier available.
