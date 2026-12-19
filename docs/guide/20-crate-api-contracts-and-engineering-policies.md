## 20. Crate API contracts and engineering policies

##### **`tpms-field`**

```
pub struct Field { /* arena, root, gradient roots, parameter table */ }
impl Field {
    pub fn parse(src: &str) -> Result<Field, ParseError>;
    pub fn preset(p: Preset, params: &Params) -> Field;
    pub fn eval(&self, p: [f64; 3]) -> f64;
    pub fn grad(&self, p: [f64; 3]) -> [f64; 3];
    pub fn to_wgsl(&self) -> WgslModule;      // field() and field_grad()
functions
```

```
    pub fn content_hash(&self) -> ContentId;  // blake3 of the canonical form
}
```

##### **`tpms-trace`**


```
pub struct SurfaceSpec<'a> { pub field: &'a Field, pub level: f64, pub tol:
f64 }
```

```
pub fn project(s: &SurfaceSpec, p: [f64; 3], o: &ProjectOpts) ->
Result<Projected, ProjectError>;
pub fn trace_section(s: &SurfaceSpec, plane: Plane, rect: Rect2, o:
&TraceOpts) -> Result<Vec<Polyline>, TraceError>;
pub fn build_layout(s: &SurfaceSpec, cell: Cell, o: &LayoutOpts) ->
Result<Layout, LayoutError>;
```

```
pub fn sample_patch(s: &SurfaceSpec, q: &QuadFace, res: (usize, usize)) ->
Result<SampleGrid, PatchError>;
```

##### **`tpms-fit`**

```
pub struct BSplineCurve   { pub degree: usize, pub knots: Vec<f64>, pub ctrl:
Vec<[f64; 3]> }
```

```
pub struct BSplineSurface { pub deg_u: usize, pub deg_v: usize, pub knots_u:
Vec<f64>, pub knots_v: Vec<f64>, pub ctrl: Grid<[f64; 3]> }
```

```
pub fn fit_curve(pts: &Polyline, o: &FitOpts) -> Result<(BSplineCurve,
FitReport), FitError>;
```

```
pub fn fit_patch(g: &SampleGrid, edges: &PatchEdges, s: &SurfaceSpec, o:
&FitOpts) -> Result<(BSplineSurface, FitReport), FitError>;
```

`FitReport` always carries: achieved maximum error, mean error, control-point count, iterations used, and the parameter location of the worst error. The UI error heatmap and the CI regression checks both read it.

##### **`tpms-step`**

```
pub fn write_step(b: &Brep, o: &StepOptions) -> Result<String, StepError>;
// pure and deterministic
```

##### **v0.1 product-scope contracts**

These extend the sketches above; names are proposals until the first implementation.

```
pub enum ModelMode { Uniform, Gradient, Heterogeneous }
pub enum ThicknessMode { TrueUniform, NominalFieldOffset }
pub enum Distribution {
    Linear { start: f64, end: f64 },
    Radial { centre: f64, radius: f64, inner: f64, outer: f64 },
    Smoothstep { start: f64, end: f64, inner: f64, outer: f64 },
    Formula { expr: ExprId },
}

pub struct ThicknessSpec {
    pub target_mm: f64,
    pub tolerance_mm: f64,
    pub mode: ThicknessMode,
}
pub struct DensityTarget { pub relative: f64, pub tolerance: f64 }
pub struct DistributionMap {
    pub parameter: GradedParameter, // Thickness, Level, TargetDensity
    pub distribution: Distribution,
    pub per_region: bool,
}
pub struct Region {
    pub family: Preset,
    pub bounds: RegionGrid,
    pub parameters: Params,
    pub target_density: Option<DensityTarget>,
    pub thickness: ThicknessSpec,
}
pub struct Specimen {
    pub shape: DomainShape,
    pub size_mm: [f64; 3],
    pub cells: [u32; 3],
    pub family: Preset,
    pub mode: ModelMode,
    pub density: Option<DensityTarget>,
    pub thickness: ThicknessSpec,
    pub maps: Vec<DistributionMap>,
    pub regions: Vec<Region>,
    pub fit_tol: FitTolerance,
}

// tpms-engine / tpms-brep
pub fn calibrate_density(s: &Specimen, o: &CalibrateOpts) -> Result<Calibration, DensityError>;
pub fn build_shell(s: &Specimen, o: &ShellOpts) -> Result<Shell, ShellError>;
pub fn validate_shell(sh: &Shell) -> ValidationReport;
pub fn assemble_compound(solids: &[Solid]) -> Result<Compound, AssemblyError>;

// tpms-step / export
pub fn write_stl(c: &Compound, o: &StlOptions) -> Result<Vec<u8>, StlError>;
pub fn write_csv(r: &Report, o: &CsvOptions) -> Result<String, CsvError>;
// project file: .tpms RON v1, parse/write/migrate with golden files
```

`Shell` carries the true or nominal thickness mode, target/achieved
`ThicknessReport` (minimum, mean, maximum, worst error), and validation results.
`write_stl` tessellates the validated B-rep and returns watertight shells in millimetres.

#### **Engineering policies (enforce in CI where possible):**

1. **Typed errors in libraries** ( `thiserror` ), `anyhow` only in binaries. No `unwrap` or `expect` on data-dependent paths; use `clippy::unwrap_used` as a warning in the

geometry crates.

2. **Numerical failures are values, not panics.** Layout, tracing, and fitting run on usersupplied formulas, so any input can produce singular gradients or degenerate regions.

3. **`#![forbid(unsafe_code)]`** in every crate except the GPU and render crates, where each `unsafe` block carries a safety comment and is reviewed.


4. **Determinism:** no iteration over `HashMap` where order affects output (use `BTreeMap` or `IndexMap` ), seeded random generators only, and a fixed floating-point summation order in anything that is hashed or snapshotted. Parallel reductions ( `rayon` ) must not change the numeric result: reduce per patch, then combine in index order.

5. **No global mutable state.** Everything is passed in, which keeps tests independent and makes remote execution identical to local execution.

6. **Semantic versioning inside the workspace** from the start, with a changelog per published crate ( `tpms-plugin-sdk` and `tpms-proto` first).
