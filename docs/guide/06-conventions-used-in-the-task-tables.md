## 6. Conventions used in the task tables

**Task IDs:** `P<phase>-<nn>` (for example `P0-08` ). Use the same ID in the branch name ( `p008-ci-workflow` ), the PR title, and the tracking issue so everything links up.

**Estimates** are in _ideal developer-days_ : one person, focused, no meetings. Multiply by 1.5 when planning a calendar. They are for a developer who already knows Rust; add 30 to 50 percent if the team is learning Rust, wgpu, or B-spline fitting as it goes.


**Roles** (one person can wear several): **ARCH** (design and ADRs), **GEO** (geometry and numerics), **GFX** (wgpu and shaders), **UI** (egui and UX), **INF** (build, CI, installer), **DOC** (documentation).

#### **Definition of Done for every task**

1. Code merged to `main` through a reviewed PR.

2. CI is green (format, clippy with warnings denied, tests, license gate, SPDX check).

3. At least one automated test covers the new behaviour (or a written reason why not). If the task delivers a user-visible purpose capability from `docs/purpose.md`, an end-to-end workflow test covers its configure, preview, validate and export path, or the reason it cannot yet be automated is recorded.

4. Public APIs have doc comments; user-visible changes appear in the changelog.

5. If a design decision was made, it is recorded in an ADR or the decision log (Section 5).

**PR hygiene:** aim for under 400 changed lines per PR; one concern per PR; every PR description says _what changed, how it was tested, and what is deliberately not done_ .

If you have a second person, start the P1-00 layout experiment in parallel with the first ten days, on paper and in a throwaway prototype. It carries the most risk in the whole plan: learning early that it needs a different strategy costs almost nothing, whereas learning it in week 12 costs a lot. Also open the decision log with D-001 to D-004 and write their criteria before running any experiment.


_Set these up once, before any feature work: tools, the toolchain policy, the repository and licenses, the workspace, continuous integration, and how the team works together._
