## 44. Phase 6: simulation depth (v0.5 and beyond)

1. **Homogenization:** compute effective stiffness and conductivity of a unit cell (periodic boundary conditions) as a solver plugin.


2. **FEA and thermal/flow wrappers** for external open-source solvers, always as separate processes. Do not link GPL code into the Apache-2.0 core, and review redistribution terms before bundling any solver in the installer.

3. **Results visualisation:** scalar and vector field overlays, sections, and probes in the viewport.

4. **Parameter sweeps and optimisation loops** driven from Rhai or a plugin.

5. **Benchmarks:** reproduce published reference values for a known TPMS (for example effective modulus versus relative density) and publish the comparison.

6. **Optional:** ARM64 build, and the `kernel-occt` feature for arbitrary trimming and booleans (dynamically linked because of its LGPL license).


_Practices that apply to every phase, plus the glossary._
