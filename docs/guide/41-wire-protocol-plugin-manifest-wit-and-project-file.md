## 41. Wire protocol, plugin manifest, WIT, and project file

41.1 Worker and process-plugin protocol (protobuf sketch)

```
syntax = "proto3";
package tpms.v1;
```

```
service Worker {
  rpc Hello(HelloRequest) returns (HelloReply);
  rpc Submit(JobRequest) returns (stream JobEvent);
  rpc Cancel(CancelRequest) returns (CancelReply);
}
```

```
message HelloRequest { uint32 protocol_major = 1; uint32 protocol_minor = 2;
string client_version = 3; }
message HelloReply   { uint32 protocol_major = 1; uint32 protocol_minor = 2;
Capabilities caps = 3; }
message Capabilities { bool f64 = 1; uint64 memory_bytes = 2; uint32
cpu_threads = 3; string gpu_name = 4; }
```

```
message JobRequest   { string job_id = 1; string stage = 2; bytes content_key
= 3; bytes inputs = 4; }
message JobEvent {
  string job_id = 1;
  oneof event {
    Progress progress = 2;
    Chunk chunk = 3;
    Failure failure = 4;
    Done done = 5;
  }
}
```


**Rules:** protocol versions follow semantic versioning (a major bump breaks, a minor bump only adds optional fields); the client and worker negotiate with `Hello` and refuse to proceed on a major mismatch; payloads over about 1 MB are passed as memory-mapped file paths (local plugins) or as chunked compressed streams (remote workers); every job is idempotent and carries its `content_key` , so retries are safe.

41.2 Plugin manifest ( `plugin.toml` )

```
id = "org.example.metrics"
name = "Porosity and thickness metrics"
version = "0.1.0"
api_version = "1"
kind = "wasm"                 # wasm, process, or script
entry = "metrics.wasm"
license = "Apache-2.0"
[extension_points]
evaluator = true
[capabilities]
filesystem = []               # no filesystem access
network = []                  # no network hosts
gpu = false
max_memory_mb = 512
max_cpu_seconds = 60
```

The host shows the requested capabilities at install time, stores the user's approval, and enforces them at run time. Changing capabilities in an update re-prompts the user. Record a hash of the plugin file in the approval so a swapped binary is detected.


### 41.3 WIT sketch for WASM plugins

```
package tpms:plugin@0.1.0;
interface types {
  record scalar-grid { nx: u32, ny: u32, nz: u32, spacing: f64, values:
list<f32> }
  record metric { name: string, value: f64, unit: string }
}
interface evaluator {
  use types.{scalar-grid, metric};
  evaluate: func(grid: scalar-grid) -> result<list<metric>, string>;
}
world metrics-plugin {
  export evaluator;
}
```

Keep the WIT package versioned separately from the app, and publish a compatibility table (host version against supported WIT versions) with each release.

### 41.4 Project file ( `.tpms` , RON)

```
(
    version: 1,
    mode: Gradient,
    specimen: (
        shape: Box,
        size_mm: (50.0, 50.0, 50.0),
        cells: (5, 5, 5),
        family: Gyroid,
        level: 0.0,
        thickness: (target_mm: 0.3, tolerance_mm: 0.02, mode: TrueUniform),
        density: Some((relative: 0.30, tolerance: 0.01)),
        fit: (tolerance_rel: 0.001, degree: 3),
    ),
    maps: [
        (
            parameter: TargetDensity,
            distribution: Linear(start: 0.25, end: 0.35),
            per_region: false,
        ),
    ],
    regions: [],
    export: (
        step_schema: AP242,
        stl_tolerance_mm: 0.01,
        csv_sections: [Parameters, Metrics, Validation],
    ),
    last_report: Some((
        fit_max_error_rel: 0.0004,
        thickness_ok: true,
        density_ok: true,
        compound_valid: true,
    )),
    backend: Auto,
)
```

The v1 fields are the design definition, not derived data:

- `mode` is `Uniform`, `Gradient` or `Heterogeneous`; it selects validation and assembly rules.
- `specimen` carries the domain shape and size, cell counts, family, level, target physical thickness and tolerance (with `TrueUniform` or `NominalFieldOffset`), optional target relative density and tolerance, and fit settings.
- `maps` stores gradient definitions (`Linear`, `Radial`, `Smoothstep` or `Formula`) bound to `Thickness`, `Level` or `TargetDensity`, per cell or region. Sampled values are recomputed, never stored.
- `regions` is empty in Uniform and Gradient modes; a Heterogeneous project lists each region's family, grid bounds, parameters, thickness target and optional density target.
- `export` records the STEP schema, STL chordal tolerance and CSV sections; `backend` records the execution preference.
- `last_report` is an optional informational summary of the last validation, recomputed on load and never trusted as proof of validity.

**Rules:** an explicit `version` from the first release; one `migrate_vN_to_vN+1` function per step, never deleted; a file from a _newer_ version opens read-only with a clear message instead of failing or being silently downgraded; unknown optional fields are preserved on save when possible; a golden-file test per released version guards against accidental format breaks. Phase 3 adds optional plugin state fields; it does not renumber v1 fields.
