## 45. Testing strategy (applies to every phase)

|Layer|Tool|What it protects|
|---|---|---|
|Unit and<br>property|`cargo nextest`,<br>`proptest`|Gradients, basis functions, fit invariants|
|Golden|`insta`|STEP output stability|
|CPU vs GPU|custom harness|Kernel agreement|
|Performance|`criterion`|Regressions on trace and fit|
|Interop|scripted FreeCAD import|STEP validity|
|Plugins|conformance kit|Protocol compliance|
|Installer|Windows Sandbox script|Install, upgrade, uninstall|
|Fuzzing|`cargo-fuzz`|Formula parser, project loader, STEP writer<br>inputs|


Track profiling from the start with `puffin` or `tracy-client` , and keep a performance budget doc (target frame time for preview, target seconds per cell for fit).
