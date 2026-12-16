## 24. Performance budgets

These are **provisional targets** . Replace them with measured baselines after P1-27, and then enforce them.

|Interaction|Provisional budget|
|---|---|
|Preview frame (tier 0) at 1080p, mid-range<br>discrete GPU|16 ms (60 fps)|
|Same, integrated GPU|33 ms (30 fps), with resolution scaling while<br>dragging|
|Slider movement to visible update|50 ms|
|UI thread blocked by any computation|never more than 100 ms|
|Cancellation of a running job|under 100 ms|
|Fit of one unit cell (CPU, 8 cores)|measure first; initial goal a few seconds|
|Startup to interactive window|under 2 seconds on an SSD|
|Idle memory|under 300 MB|
|Installer size|under about 60 MB|


**Regression policy:** `criterion` benchmarks run nightly on a fixed machine, and a drop of more than 10 percent against the stored baseline opens an issue automatically. Keep a `docs/performance.md` with the current numbers and the hardware they were measured on.


**Instancing and file size:** a lattice of identical cells should be exported as one STEP definition plus placed instances, not as copies of the geometry, or file sizes grow with cell count. Check how each target CAD system handles instanced assemblies (the mappeditem mechanism) in the interop matrix before relying on it.


_This part specifies the interface for the egui-based application. Layouts, shortcuts, and widget behaviour are proposals to validate with mock-ups and user tests (Section 38) before the build starts. Library capabilities named here (AccessKit support, UI testing crates, icon sets) are from memory: verify them first._
