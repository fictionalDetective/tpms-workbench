## 23. Compute mode selection: CPU only, local GPU, or cloud

Yes, this is planned, and the plan is that the **user always chooses where work runs.** The `--` pieces are spread through other sections of this guide (the `ComputeBackend` trait, the `cpu-only` flag in P0-16, the provider manager in Phase 4); this section pulls them into one specification.

### 23.1 Modes the user can pick

|Mode|What runs where|Available from|
|---|---|---|
|**CPU only**|Everything on the CPU (<br>`rayon`plus SIMD).<br>No GPU initialised for compute. The<br>raymarch preview still needs a graphics<br>adapter unless the software adapter is<br>used.|Phase 0 (flag), Phase 2 (full<br>UI)|
|**Local GPU**|Sampling, Newton projection, and preview<br>on a chosen local adapter; final f64 polish<br>and fitting on the CPU.|Phase 2|
|**Remote**|Jobs run on a worker the user configured: a<br>rented cloud GPU or CPU, an SSH machine, a<br>Docker host, or their own server.|Phase 4|
|**Auto**<br>**(default)**|The engine picks the cheapest capable<br>option per job, using the rules below.|Phase 2 (local), Phase 4<br>(remote)|


The choice applies **per job class** , so users can, for example, keep interactive preview on the local GPU and send heavy export jobs to a remote machine. Each class has its own preferred backend and fallback chain.


### 23.2 The Compute settings panel

- **Devices:** the CPU (with a thread-count control), each local GPU adapter (name, backend, memory, driver), and each configured remote provider, with a status indicator.

- **Benchmark button:** runs a fixed micro-job on each device and shows time per sample batch, so users pick based on measurement.

- **Policy table:** one row per job class (preview, refine, export) with a preferred device and an ordered fallback list.

- **Privacy lock:** a single switch, "never send data off this machine", that disables every remote provider. Nothing leaves the computer while it is on.

- **Strict mode:** when on, a job fails with a clear message instead of silently falling back to another device, for users who need reproducible hardware use.

- **Remote consent:** the first time a provider is used, show exactly what will be sent (the formula and parameters, not geometry the user has not asked to send) and require approval; show an estimated time and cost where the provider reports prices.

`--` Command-line and environment equivalents: `--cpu-only` , `--gpu <index or name>` , `backend remote:<provider name>` , and `TPMS_COMPUTE_MODE` . They override the saved settings for that run.

### 23.3 Auto-selection rules (initial design)

1. If privacy lock is on, only local devices are eligible.

2. If no usable GPU adapter exists, use the CPU and show a one-time notice.

3. Interactive jobs always stay local, because network latency would make them feel broken.

4. A job whose estimated work exceeds a threshold, when a healthy remote provider is enabled and allowed, goes remote; otherwise it runs locally.

5. If a device fails (GPU device loss, worker disconnect), the engine moves the unfinished chunks to the next device in the fallback chain, unless strict mode is on, and the user sees which device finished the job.

#### **Data model sketch:**


```
pub struct ComputePolicy {
    pub mode: Mode,                       // Auto, CpuOnly,
LocalGpu(AdapterId), Remote(ProviderId)
    pub per_class: BTreeMap<JobClass, Vec<BackendId>>,  // ordered preference
per class
    pub remote_allowed: bool,             // the privacy lock, inverted
    pub strict: bool,
}
```

### 23.4 Design decision: results across backends

The GPU works in f32 and the CPU polish in f64, so outputs from different backends agree **within tolerance but are not guaranteed to be bit-identical.** Decision D-011: the cache key does **not** include the backend (a patch computed on any device is valid for all), but byte-exact STEP determinism is only promised for a fixed backend. The snapshot tests therefore run on the CPU backend, and the conformance tests assert agreement within tolerance across backends.

### 23.5 Tasks and tests

|ID|Task|Days|Phase|
|---|---|---|---|
|C-01|Backend registry and device enumeration (CPU,<br>each GPU adapter)|3|2|
|C-02|Compute settings panel with benchmark button|4|2|
|C-03|Policy engine with per-class preferences and<br>fallback chain|3|2|
|C-04|GPU device-loss handling: recreate the device or<br>fall back, resume from cached chunks|2|2|
|C-05|CLI flags and environment overrides|1|2|
|C-06|Provider manager: add, test, benchmark, order<br>remote providers|5|4|
|C-07|Remote consent dialog and privacy lock|1.5|4|
|C-08|Time and cost estimates per provider|2|4|


These are a breakdown of work that belongs inside the rough Phase 2 and Phase 4 estimates in Section 3. When you write those phases' task tables, check whether they were counted, and add about 13 and 8.5 developer-days respectively if not.

**Tests:** the CPU-only mode runs on hosted CI for every PR; the local GPU mode runs nightly on a real-GPU machine; remote mode is tested against a worker process on the loopback interface, including a test that kills the worker mid-job and expects the job to finish elsewhere; and a privacy-lock test asserts that no network connection is opened while the lock is on.
