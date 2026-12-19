# TPMS Workbench: Step-by-Step Development Guide 

_Windows-first, Rust-based, Apache-2.0, plugin-extensible. Crate names, versions and tool behaviour are from memory: verify each against its current docs before you commit to it._ 

# Part 1: Orientation and Plan 

_Read this part first: how the guide is organised, what to do in the first ten days, how long the work takes, what could go wrong, which decisions are still open, and how the task tables are written._ 

## 1. How to use this guide 

The guide is ordered so that every step ends with something you can run and check. Do not skip ahead: the order is designed to prove the delivery chain first (Phase 0), then retire the biggest technical risk (geometry correctness, Phase 1) before plugins and remote compute. 

**How the guide is organised.** Read Part 1 first, then work through Parts 2 to 4 in order. Read Parts 5 to 7 as you reach those phases; Part 8 applies throughout. Section numbers run continuously from start to finish, and cross-references use them. 

|Part|Covers|Read it|
|---|---|---|
|1 Orientation and Plan|How to use the guide, first ten<br>days, effort and calendar, risks,<br>open decisions, task-table<br>conventions|First, and again at every<br>phase boundary|
|2 Project Setup and<br>Working Agreements|Tools, Rust version policy,<br>repository and license,<br>workspace, CI, team process|Before writing feature<br>code|
|3 Phase 0|Empty app, installer, release<br>pipeline|While building the shell|
|4 Phase 1|The geometry spike: field, trace,<br>fit, B-rep, STEP|Before and during the<br>spike|



1 / 63 

|Part|Covers|Read it|
|---|---|---|
|5 Phase 2 specifications|Workbench MVP overview,<br>crate APIs, engine, GPU,<br>compute modes, performance<br>budgets|At the start of Phase 2|
|6 Phase 2 UI and UX|Layout, panels, interaction,<br>visual system, task breakdown|Before building the UI<br>(mock-ups first)|
|7 Phases 3 to 6|Plugins and protocol, remote<br>compute, WASM and scripting,<br>simulation|As each phase<br>approaches|
|8 Testing, Release,<br>Reference|Testing strategy, quality gates,<br>glossary|Throughout|



**Assumptions:** Windows 10/11 x64, a small team (1 to 4 people), GitHub for hosting, and a GPU that supports DX12 or Vulkan for development (a CPU-only path is still built and tested). 

#### **Golden rules** 

1. Rust unless there is a written reason (an ADR) to use something else. 

2. Never go mesh to NURBS. Trace patches directly from the implicit field. 

3. Every stage has a CPU reference implementation; GPU kernels must match it within tolerance. 

4. Every PR passes format, lint, tests, and the license gate. 

5. Keep the plugin protocol small, versioned, and frozen early. 

## 2. Your first 10 days, as a checklist 

1. Install the toolchain (Section 7). 

2. Create the public repo with license files (Section 9). 

3. Write ADR-001 to ADR-003. 

4. Scaffold the workspace and `xtask` (Section 10). 

5. Get CI green on an empty workspace (Section 11). 

6. Build the egui shell with a dock layout and diagnostics panel. 

7. Add the manifest, static CRT, and logging. 

2 / 63 

8. Produce the first unsigned MSI and test install, upgrade, uninstall. 

9. Start `tpms-field` : AST, parser, gyroid, gradient tests. 

10. Write the first raymarch shader and see a gyroid on screen. 

After day 10, move straight into Section 17. Everything before it exists so that the geometry work lands in a project that already builds, tests, and installs. 

## 3. Effort and calendar

Phases 0 and 1 are estimated task by task (Sections 15 and 18). Phases 2 to 5 are **rough, plus or minus 50 percent** ; replace each with a task table like the ones in Sections 15 and 18 when the previous phase is about 70 percent done, because by then you will know much more.

|Phase|Effort<br>(dev-days)|One developer (with<br>1.5x buffer)|Three developers (about 80<br>percent efficiency, 1.5x buffer)|
|---|---|---|---|
|0 Foundation|22|about 7 weeks|about 3 weeks|
|1 Geometry spike|61|about 18 weeks|about 8 weeks|
|2 Workbench MVP<br>(v0.1)|140-160 (provisional,<br>pending P2-00)|about 42-48 weeks|about 18-20 weeks|
|3 Plugin platform<br>(v0.2)|70|about 21 weeks|about 9 weeks|
|4 Remote compute<br>(v0.3)|60|about 18 weeks|about 8 weeks|
|5 WASM and<br>scripting (v0.4)|50|about 15 weeks|about 6 weeks|
|**Total to v0.4**|**403-423**|**about 121-127<br>weeks**|**about 50-53 weeks**|


The Phase 2 range (up from 90 developer-days) covers the purpose scope recorded in Section 19: three modelling modes, target relative density with calibration, true uniform thickness gated by P2-00, multi-body compound assembly, and STEP/STL/CSV/project exports. The P2-00 spike has a 5-10 day time-box; if it fails and a fallback is selected, replace the Phase 2 figure again before writing the task table.

The three-developer figure is close to the 50-week roadmap in the first draft of this guide, which assumed a small full-time team. **A solo developer should expect roughly two and a half years to v0.4 working full time, and about three times longer part time (10 to 15 hours a week).** If that is too long, the options are to narrow scope (ship v0.1 and the plugin platform, defer remote compute and WASM), or to cut Phase 1 ambition (fallback (c) in Section 18.1) so a useful release appears sooner.


#### **Milestones (use these as the public-facing checkpoints):**

|Milestone|When|Meaning|
|---|---|---|
|M0|End of Phase 0|Installer works; CI and licensing in<br>place|
|M1|Layout gate, about 3 weeks into<br>Phase 1 for a team|Decision D-001 made; the project<br>knows its patch strategy|
|M2|End of Phase 1|First valid STEP solid, validated in<br>FreeCAD and a commercial CAD tool|
|M3|v0.1, date set after P2-00|Usable workbench: design and<br>validate uniform, gradient and<br>heterogeneous specimens with<br>target thickness/density; export<br>STEP, STL, CSV and `.tpms`|
|M4|v0.2|Third-party plugins possible|
|M5|v0.3|Remote compute works and survives<br>failures|
|M6|v0.4|Sandboxed WASM plugins and<br>scripting|


**Do not announce the project publicly before M2.** Before then you cannot honestly claim the core idea works, and the first impression matters for an open-source project. A public repo and a readme that says "early development" is fine.

## 4. Risk register

Likelihood (L) and impact (I) use Low, Medium, High. Review this table at the end of every phase and whenever an early signal appears.

|ID|Risk|L|I|Early signal|Mitigation or fallback|
|---|---|---|---|---|---|
|R1|Patch layout strategy<br>does not work (Section<br>18.1)|M|H|P1-00 report inconclusive;<br>non-disc regions|Fallbacks (a), (b), (c) with<br>pre-agreed triggers|
|R2|Clipped-cell assembly<br>leaves gaps or<br>inconsistent orientation|M|H|Edge-use check fails;<br>FreeCAD reports an open<br>shell|Synthetic solids first;<br>strict topology validator;<br>check curve sharing<br>before fitting|


|ID|Risk|L|I|Early signal|Mitigation or fallback|
|---|---|---|---|---|---|
|R3|STEP accepted by one<br>CAD tool and rejected by<br>another|M|H|Interop matrix shows red<br>cells|Test both schemas (D-<br>006); compare with files<br>from FreeCAD export;<br>reduce the entity subset|
|R4|Fit control-point counts<br>explode for complex<br>fields|M|M|Budget hit on many<br>patches|Better layout (fewer<br>distorted quads), adaptive<br>resolution (D-005),<br>tolerance guidance in the<br>UI|
|R5|GPU and CPU results drift|M|M|Conformance test margins<br>shrink|f64 polish stage; cell-local<br>coordinates; keep the<br>CPU reference<br>authoritative|
|R6|wgpu, egui, and eframe<br>version skew blocks<br>builds|H|L|Upgrade PRs fail to<br>compile|Pin exact versions;<br>upgrade them together in<br>a dedicated PR; read each<br>crate's release notes first|
|R7|Team is new to Rust,<br>wgpu, or NURBS;<br>knowledge held by one<br>person|M|M|Reviews pile up on one<br>person; slow PRs|Pair on the geometry core;<br>write ADRs; rotate<br>reviewers; spend week 1<br>on learning spikes|
|R8|SmartScreen or antivirus<br>flags the installer|H|M|Warnings on first<br>downloads|Code signing from the<br>first public release; build<br>attestations; submit false-<br>positive reports|
|R9|Plugin API churn breaks<br>authors|M|H|Frequent protocol<br>changes in Phase 3|Freeze<br>`tpms-proto`v1<br>early; conformance kit;<br>test with a real outside<br>author|
|R10|A dependency introduces<br>an incompatible license|L|H|`cargo deny`failure|Gate is mandatory; legal<br>review before any LGPL or<br>custom license|
|R11|Scope creep into building<br>FEA or CFD inside the<br>core|H|M|Feature requests for<br>solvers in core issues|Keep simulation strictly in<br>plugins; publish a scope<br>statement in the README|
|R12|Remote provider terms or<br>costs change|M|M|Adapter breaks; pricing<br>changes|Providers are adapters,<br>not core; support bring-<br>your-own-server first|
|R13|A key dependency (for<br>example CubeCL) is too<br>immature|M|M|D-002 experiment shows<br>poor ergonomics or bugs|Hand-written WGSL plus<br>a CPU twin is the planned<br>fallback|


|ID|Risk|L|I|Early signal|Mitigation or fallback|
|---|---|---|---|---|---|
|R14|Preview is too slow on<br>integrated GPUs|M|M|Frame times above budget<br>on low-end hardware|Resolution scaling while<br>interacting; reduced step<br>counts; CPU-assisted<br>preview tier|
|R15|Maintainer burnout or<br>funding gap|M|H|Declining commit rate;<br>unanswered issues|Narrow scope; document<br>governance; recruit co-<br>maintainers early; decide<br>on an open-core boundary<br>only if revenue is needed|
|R16|True uniform thickness<br>self-intersects or misses<br>tolerance near high<br>curvature|M|H|P2-00 thickness error or<br>self-intersection check<br>fails; thin walls collapse|P2-00 spike with criteria<br>written first; curvature<br>warnings and feasible range;<br>fallback to nominal field<br>offset or STL-only true<br>thickness, recorded in D-011|
|R17|Relative-density<br>calibration fails or is too<br>slow|M|M|Target not reached within<br>iteration budget; density<br>sweep times out|Bounded iterations and typed<br>infeasible-target error with<br>suggested range; per-cell<br>cache; pre-check against<br>thickness limits|
|R18|Gradient or<br>heterogeneous compound<br>is invalid at interfaces|M|H|Per-body closure passes<br>but FreeCAD rejects the<br>assembly; interface gaps<br>or duplicate faces|Validate every body and the<br>whole compound; retain<br>interface caps; test a<br>compound in FreeCAD early;<br>report failing region IDs|
|R19|STL/CSV output invites<br>the wrong expectation|M|M|Preview mesh exported as<br>STL; non-watertight shell;<br>CSV columns drift|STL only from validated<br>B-rep with chordal tolerance<br>and shell checks; versioned<br>CSV with golden files; tier<br>warnings in the export dialog|
|R20|Purpose scope makes<br>Phase 2 miss its estimate<br>or date|H|H|P2-00 overruns 10 days;<br>UI total grows past 116<br>days; purpose gates not<br>covered|Re-baseline after P2-00;<br>time-box the spike; cut<br>optional U-08, U-16 and<br>third usability round; never<br>cut the purpose acceptance<br>gates|

## 5. Decision log

#### **Template (copy into** **`docs/decisions/D-NNN.md` for each decision):**

```
ID: D-NNN
Date opened / decided:
Question:
Options considered:
Evidence or experiment (with a time-box):
Criteria (written BEFORE running the experiment):
Decision:
Consequences and what would make us revisit:
Status: open / decided / superseded by D-MMM
```

The discipline that matters: **write the criteria before the experiment** , so the result cannot be bent to fit a preference.

#### **Decisions already known to be needed:**

|ID|Question|How to decide|Decide by|
|---|---|---|---|
|D-|Patch layout strategy|Task P1-00 report|Week 3 of|
|001|||Phase 1|
|D-|CubeCL versus hand-written|Implement the Newton|Start of Phase 2|
|002|WGSL plus CPU twin|projection kernel both ways;<br>compare lines of code, speed<br>on two GPUs, debuggability,<br>build time (time-box 3 days)||


|ID|Question|How to decide|Decide by|
|---|---|---|---|
|D-<br>003|Custom B-spline core versus<br>`curvo`or<br>`truck-geometry`|Fit one patch both ways;<br>compare control over knots<br>and banded solves, license,<br>maintenance activity|Early Phase 1<br>(before P1-11)|
|D-<br>004|Implicit multiplication in<br>formulas|Recommended: not in the spike|Before P1-03|
|D-<br>005|Adaptive per-patch resolution|Needs a design for knot or<br>degree reconciliation on shared<br>edges|After the spike|
|D-<br>006|STEP schema: AP242 versus<br>AP214|Interop matrix results|End of Phase 1|
|D-<br>007|Auto-update: Velopack versus<br>`self_update`|Evaluate signature verification,<br>delta updates, rollback<br>behaviour|Before v0.1|
|D-<br>008|Code-signing provider|Check current eligibility for<br>SignPath Foundation,<br>certificate costs, Azure options|Before first<br>public release|
|D-<br>009|Process-plugin transport:<br>named pipes versus localhost<br>TCP|Security (local port exposure),<br>tooling support, Windows<br>behaviour|Start of Phase 3|
|D-<br>010|Scripting language: Rhai<br>versus Lua|Sandboxing, ergonomics for<br>users, host API size|Start of Phase 5|
|D-011|Relative density: target input or reported metric|Target in all modes with calibration and achieved-value reporting (decided; repository D-006)|Before Phase 2 task table|
|D-012|Modelling environments|Explicit Uniform, Gradient and Heterogeneous project modes (decided; repository D-007)|Before Phase 2 task table|
|D-013|Gradient and heterogeneous STEP assembly|Multi-body compound with interface caps; no Boolean union in v0.1 (decided; repository D-008)|Before Phase 2 task table|
|D-014|STL, CSV and project archive|STL from validated B-rep, versioned CSV, `.tpms` v1 with migrations (decided; repository D-009)|Before Phase 2 task table|
|D-015|Gradient parameter set|Thickness, level and target density per cell/region; cell-size grading deferred (decided; repository D-010)|Before Phase 2 task table|
|D-016|True uniform thickness construction|P2-00 spike with pre-recorded criteria; fallback nominal field offset or STL-only true thickness (decided; repository D-011)|P2-00, before Phase 2 task table|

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

## 7. First day: machine setup 

1. Install **Visual Studio Build Tools 2022** with the _Desktop development with C++_ workload (MSVC linker and Windows SDK). 

2. Install Rust with `rustup` , choosing the `x86_64-pc-windows-msvc` toolchain. 

3. Install Git, VS Code (with rust-analyzer), and optionally Windows Terminal. 

4. Install cargo tools: 

```
cargo install cargo-nextest cargo-deny cargo-about cargo-cyclonedx cargo-wix
cargo-generate sccache
```

8 / 63 

5. Install WiX Toolset v4 (the .NET tool) for the MSI installer. 

6. Install **FreeCAD** (to validate STEP output) and **RenderDoc** (GPU debugging). 

7. Set `RUSTC_WRAPPER=sccache` to speed up the heavy wgpu/egui builds. 

**Checkpoint:** `rustc --version` , `cargo --version` , and `cargo nextest --version` all work in a fresh terminal. 

## 8. Rust version and dependency policy 

**Current state (as of December 13, 2026):** the latest stable release is **Rust 1.100.0** (November 12, 2026), with the patch release **1.100.1** on November 27. Rust ships a new stable version every six weeks and only the latest stable gets fixes, so one source expects 1.101 around December 24, 2026. Check the Rust release blog on the day you start, and use whatever is current then. 

#### **Policy for this project** 

1. **Start on the latest stable and pin it exactly** in `rust-toolchain.toml` (for example `channel = "1.100.1"` ), so contributors and CI build with the same compiler. The 

snippets in Sections 9 and 10 are updated to this. 

2. **Use the 2024 edition** ( `edition = "2024"` in the workspace). Verify that your key dependencies build cleanly on it; dependencies compile under their own editions, so this rarely causes trouble. 

3. **Set** **`rust-version` to the pinned version** while the project has no downstream library users. Once `tpms-plugin-sdk` and `tpms-proto` are published for plugin authors, give those two crates a looser, documented minimum version (for example the latest stable minus two) so authors are not forced to upgrade immediately. Decide this with an ADR before the SDK's first release. 

4. **Upgrade on a schedule, not ad hoc.** Within about a week of each six-week release, open one dedicated PR that bumps the pinned toolchain, fixes new clippy lints, and reads the release notes' compatibility section. Rust 1.100 itself changed how the never type behaves in some code, and compiled projects can break on such changes, which is why upgrades get their own PR. 

5. **Add a non-blocking CI job on the beta channel** so breakage from the next release appears weeks before it becomes stable. 

**Dependencies:** pick the current release of each crate when you add it (check crates.io, since versions in this guide are placeholders), and commit `Cargo.lock` . Rust 1.100 stabilized Cargo's publish-age-aware resolution, which lets you tell Cargo to skip crate 

9 / 63 

versions published within a minimum number of days. Turn it on with a cooldown of a few days as a cheap supply-chain safeguard; read the Cargo documentation for the exact setting name. Run a weekly automated dependency-update PR (Dependabot or Renovate) that goes through the same CI and `cargo deny` gate as any other change. Rust 1.100 also adds a Cargo warning for unused dependencies, which you should treat as a CI failure. 

**Version skew rule:** `wgpu` , `egui` , `eframe` , and `egui-wgpu` must be upgraded together in one PR, because they depend on each other's exact versions (risk R6). 

## 9. Repository and legal foundation 

1. Create the GitHub repo (public from the start). Name it, then add: 

   - `LICENSE` (Apache-2.0 full text) and `NOTICE` 

   - `README.md` , `CONTRIBUTING.md` (with DCO sign-off rules), `CODE_OF_CONDUCT.md` , `SECURITY.md` , `GOVERNANCE.md` 

`.github/` issue and PR templates 

2. Add the SPDX header to every source file: 

```
// SPDX-License-Identifier: Apache-2.0
```

3. Create `rust-toolchain.toml` : 

```
[toolchain]
channel = "1.100.1"
components = ["rustfmt", "clippy"]
targets = ["x86_64-pc-windows-msvc", "wasm32-wasip2"]
```

4. Create `deny.toml` (run `cargo deny init` , then edit). Allow: Apache-2.0, MIT, BSD-2Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, MPL-2.0. Deny GPL and AGPL. Review LGPL case by case. 

5. Create `docs/adr/` and write the first three ADRs: 

   - **ADR-001:** Rust-first language policy. 

**ADR-002:** License and dependency policy. 

**ADR-003:** Direct-from-field patch tracing (no mesh-to-NURBS). 

**Checkpoint:** the repo is public, CI is not yet set up, but `cargo deny check` passes on an empty workspace. 

10 / 63 

## 10. Workspace scaffolding 

Create the workspace root `Cargo.toml` : 

```
[workspace]
resolver = "2"
members = ["crates/*", "xtask", "sdk/tpms-plugin-sdk"]
[workspace.package]
edition = "2024"
license = "Apache-2.0"
rust-version = "1.100"
[workspace.dependencies]
glam = "*"
nalgebra = "*"
faer = "*"
serde = { version = "1", features = ["derive"] }
thiserror = "1"
tracing = "0.1"
```

Pin real versions once you pick them; `*` is a placeholder only. 

Create these crates (all `cargo new --lib` except where noted): 

|Crate|Responsibility|
|---|---|
|`tpms-field`|Field AST, parser, symmetries, evaluation, gradients|
|`tpms-trace`|Newton projection of parametric grids onto the<br>level set|
|`tpms-fit`|B-spline fitting and error estimation|
|`tpms-brep`|Topology, instancing, sewing by shared boundaries|
|`tpms-step`|STEP AP242 writer|
|`tpms-proto`|Wire types and protobuf definitions|
|`tpms-backend`|`ComputeBackend`trait plus CPU and GPU<br>implementations|
|`tpms-engine`|Job DAG, cache, scheduler|



11 / 63 

|Crate|Responsibility|
|---|---|
|`tpms-render`|wgpu viewport|
|`tpms-app`(bin)|egui application|
|`tpms-worker`(bin)|Remote worker|
|`xtask`(bin)|Build automation|



Dependency direction must stay one-way: `field` has no dependencies on other TPMS crates; `trace` depends on `field` ; `fit` on `trace` ; `brep` on `fit` ; `step` on `brep` ; `engine` on all of those; `app` on `engine` and `render` . Enforce this with a CI check (for example `cargo-depgraph` or a simple test over `cargo metadata` ). 

Add `xtask` commands as you need them: `cargo xtask ci` , `cargo xtask dist` , `cargo xtask licenses` , `cargo xtask sbom` . 

**Checkpoint:** `cargo build --workspace` and `cargo nextest run` pass on empty crates. 

## 11. Continuous integration 

Create `.github/workflows/ci.yml` on `windows-latest` : 

1. Checkout, install Rust (uses `rust-toolchain.toml` ), restore cargo and sccache caches. 

2. `cargo fmt --check` 

3. `cargo clippy --workspace --all-targets -- -D warnings` 

4. `cargo nextest run --workspace` 

5. `cargo deny check` 

6. An SPDX header check (a small script or xtask command that fails if a `.rs` file lacks the header). 

7. `cargo doc --workspace --no-deps` 

Add a second workflow `release.yml` (tag-triggered) later, in Section 16. 

**Checkpoint:** a PR with a deliberate clippy warning fails; a clean PR passes in under about ten minutes with warm caches. 

12 / 63 

## 12. Working agreements 

- **Branching:** trunk-based with short-lived branches; PRs need one review and green CI. **Commits:** Conventional Commits, DCO sign-off ( `git commit -s` ). 

- **ADRs/RFCs:** required for any change to the plugin API, `tpms-proto` , or the project file format. 

- **Releases:** minor every 6 to 8 weeks, nightly on a separate channel, SemVer for the SDK and WIT packages (versioned independently of the app). 

- **Docs:** an mdBook site with user guide, plugin guide, protocol reference, and architecture. Treat docs as a deliverable of each phase, not a final task. 

## 13. Working process and onboarding 

**Rhythm:** a weekly 30-minute planning and review meeting (or a written update if you work solo), a demo at the end of every phase, and a fortnightly review of the decision log and risk register. 

**New contributor on day one:** clone, run `cargo xtask ci` , read ADR-001 to ADR-004 and the architecture page, pick a task labelled `good first issue` . Keep labels simple: `area/field` , `area/fit` , `area/ui` , `area/installer` , `area/plugins` , `kind/bug` , `kind/feature` , `good first issue` , `needs-decision` . 

**Reviewer checklist:** Does it have a test? Does it change an API or file format (then it needs an ADR)? Does it add a dependency (license and maintenance checked)? Can a numeric failure panic? Is output deterministic? 

### Working effectively with an AI coding assistant on this project 

Since this project is likely to be built partly with Claude Code, set it up so the assistant helps rather than drifts: 

1. **Keep a** **`CLAUDE.md` at the repo root** with the build and test commands ( `cargo xtask ci` ), the crate dependency direction, the engineering policies of Section 20, and the rule that new dependencies need a license check. 

2. **Give it one task ID at a time** (for example "implement P1-06 as specified in the guide") and require tests first. 

3. **Review every diff** , especially numerics and `unsafe` blocks, and never accept a change that has not passed `cargo xtask ci` . 

13 / 63 

4. **Do not let it make design decisions silently.** For anything in the decision log, ask for options and trade-offs, run the experiment yourself, and record the result. 

5. **Validate geometry independently.** Anything that touches STEP validity or fit error should be checked against FreeCAD and the numerical volume, not just against the assistant's own tests. 

6. **Keep sessions focused:** one crate or one task per session, with the relevant sections of this guide pasted in or referenced from the repo. 

# Part 3: Phase 0, Foundation and Installer 

_Prove the whole delivery chain (build, test, install, upgrade, uninstall, release) with an empty application before writing real geometry code._ 

## 14. Phase 0 overview: the empty shell and installer 

Goal: prove the whole delivery chain before writing any real geometry. 

1. **egui shell.** In `tpms-app` , use `eframe` with the wgpu backend. Show a window with a menu bar, a dock area ( `egui_dock` ), and an empty 3D viewport panel. Add a dark/light theme that follows the system setting. 

2. **Windows manifest.** Embed an application manifest (via `build.rs` and `embedresource` or `winres` ) declaring per-monitor-v2 DPI awareness and a proper icon. 

3. **Static CRT.** In `.cargo/config.toml` : 

```
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

4. **GPU fallback.** At startup, request a wgpu adapter. If none is found, or the user passes `--cpu-only` , fall back to the software adapter and show a clear banner. Log adapter 

name, backend, and limits to a diagnostics panel. 

5. **Logging and crashes.** Initialise `tracing` with a rolling log file in `%LOCALAPPDATA%\TPMSWorkbench\logs` . Add a panic hook that writes a minidump 

( `crash-handler` or `minidumper` ). No telemetry. 

6. **Installer.** Write the WiX source in `installer/` : 

   - Per-machine install to `%ProgramFiles%\TPMS Workbench` . Start Menu shortcut and `.tpms` file association. 

14 / 63 

   - A stable `UpgradeCode` GUID that never changes, so upgrades work. Uninstall removes binaries and asks about user data. 

   - Add `cargo xtask dist` to build the release binary, stage files, run WiX, and also produce a portable ZIP. 

7. **Test the lifecycle** in Windows Sandbox or a clean VM: install, launch, upgrade from an older build, uninstall. Script this so CI can run it later. 

**Checkpoint (exit criteria for Phase 0):** an unsigned MSI installs, the app opens with a docked layout and diagnostics panel, upgrades in place, and uninstalls cleanly on Windows 10 and 11. 

## 15. Phase 0 in detail: foundation (about 22 developer-days) 

### 15.1 Task table 

|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P0-01|Install toolchain (MSVC build tools,<br>Rust, nextest, deny, about, wix,<br>FreeCAD, RenderDoc)|INF|0.5|none|`cargo nextest --version`and<br>`wix --version`work in a clean<br>terminal|
|P0-<br>02|Create public repo; add LICENSE,<br>NOTICE, README, CONTRIBUTING<br>(DCO), CODE_OF_CONDUCT,<br>SECURITY, GOVERNANCE,<br>templates|ARCH|0.5|none|Repo renders all files; templates<br>appear when opening an issue<br>or PR|
|P0-<br>03|Add<br>`rust-toolchain.toml`,<br>`rustfmt.toml`,<br>`clippy.toml`,<br>`.editorconfig`,<br>`.gitattributes`<br>(LF line endings for source)|INF|0.25|P0-02|`cargo fmt --check`passes on<br>an empty workspace|
|P0-<br>04|Configure<br>`deny.toml`license<br>allowlist, advisory and source<br>checks|INF|0.5|P0-03|`cargo deny check`passes;<br>adding a GPL dependency in a<br>test branch fails it|
|P0-<br>05|Write ADR-001 (Rust-first), ADR-<br>002 (license policy), ADR-003<br>(direct field tracing)|ARCH|1|P0-02|Three ADRs merged using a<br>shared template|
|P0-<br>06|Scaffold the 12-crate workspace<br>with placeholder<br>`lib.rs`/<br>`main.rs`<br>and SPDX headers|ARCH|0.5|P0-03|`cargo build --workspace`<br>passes|



15 / 63 

|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P0-07|`xtask`skeleton with<br>`ci`,<br>`fmt`,<br>`lint`,<br>`test`subcommands|INF|1|P0-06|`cargo xtask ci`runs the full<br>local check|
|P0-<br>08|GitHub Actions CI on<br>`windows-`<br>`latest`with sccache and cargo<br>caching|INF|1|P0-07|A deliberate clippy warning fails<br>a PR; a clean PR passes in under<br>10 minutes warm|
|P0-<br>09|SPDX header checker (xtask<br>command)|INF|0.5|P0-07|A file without a header fails CI|
|P0-10|Dependency-direction test over<br>`cargo metadata`|ARCH|0.5|P0-06|Adding<br>`field`depending on<br>`engine`fails the test|
|P0-11|`tpms-app`: eframe window with<br>menu bar and status bar|UI|1|P0-06|Window opens, resizes, and<br>closes cleanly|
|P0-12|Dock layout (<br>`egui_dock`): viewport,<br>parameters, jobs, log panels; save<br>and restore layout|UI|1|P0-11|Layout survives restart|
|P0-13|Theme: design tokens (colors,<br>spacing, radii), bundled font,<br>light/dark following the OS|UI|1|P0-11|Both themes render all panels<br>legibly; tokens live in one<br>module|
|P0-14|Windows manifest (per-monitor-v2<br>DPI, long paths, UTF-8 code page),<br>icon, version resource|INF|0.5|P0-11|Text is crisp at 100%, 150%,<br>200% scaling on two monitors|
|P0-15|Static CRT via<br>`.cargo/config.toml`|INF|0.25|P0-11|Release exe launches on a<br>machine without the VC++<br>redistributable|
|P0-16|wgpu adapter selection with<br>software fallback and<br>`--cpu-only`<br>flag|GFX|1.5|P0-11|App starts on a GPU machine,<br>on a VM with no GPU, and with<br>the flag|
|P0-17|Diagnostics panel (adapter,<br>backend, limits, OS, build id) with<br>copy-to-clipboard|UI|1|P0-16|Output pasted into an issue<br>contains everything needed to<br>triage a GPU bug|
|P0-18|Logging (<br>`tracing`, rolling files in<br>`%LOCALAPPDATA%`), panic hook,<br>minidump writer|INF|1.5|P0-11|A forced panic leaves a log<br>entry and a<br>`.dmp`file|
|P0-19|Settings persistence<br>(<br>`directories`,<br>`serde`, versioned<br>file)|ARCH|0.5|P0-11|Settings survive restart; an<br>unknown future version fails<br>gracefully|
|P0-<br>20|WiX v4 installer: files, shortcuts,<br>`.tpms`association, MajorUpgrade,<br>uninstall|INF|3|P0-15|MSI installs per-machine,<br>appears in Apps and Features,<br>uninstalls cleanly|



16 / 63 

|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P0-21|`cargo xtask dist`: release build,<br>stage files, build MSI and portable<br>ZIP, write checksums|INF|1.5|P0-20|One command produces both<br>artifacts with SHA-256 files|
|P0-<br>22|Windows Sandbox (or VM) lifecycle<br>script: install, launch smoke test,<br>uninstall|INF|1.5|P0-21|Script exits 0 on a clean<br>machine and reports each step|
|P0-23|Upgrade test: install build N, then<br>N+1, check settings preserved|INF|1|P0-22|Script passes; downgrade<br>attempt shows the expected<br>message|
|P0-|mdBook skeleton, deployed to|DOC|1|P0-05|Public docs site builds from|
|24|GitHub Pages; link ADRs||||`main`|



### 15.2 Notes on the non-obvious tasks 

**P0-16 adapter selection.** Create the wgpu instance with the DX12 and Vulkan backends enabled. Enumerate all adapters and log each one (name, backend, device type, driver). Request the high-performance adapter by default (on hybrid-GPU laptops this is the discrete card). If the only adapters are software ( `DeviceType::Cpu` ), or none exist, show a non-blocking banner and run the CPU path. Let the user override the choice in settings, and persist it. Test on at least: an NVIDIA machine, an AMD or Intel machine, and a VM without a GPU. 

**P0-18 crash handling.** The robust pattern is out-of-process: the app launches a tiny monitor process (itself, with a flag), and the crash handler in the app sends a minidump request to the monitor over a local channel, because writing a dump from inside a crashing process is unreliable. Evaluate the `crash-handler` and `minidumper` crates for this. Dumps stay on disk; any upload is opt-in and off by default. Also install a panic hook that logs the backtrace and the panic location before the process exits. 

**P0-20 installer structure.** Keep the first version small: 

- One feature, one component group containing the executable, license files, and `THIRD-PARTY-LICENSES.html` . 

- A fixed `UpgradeCode` GUID generated once and stored in `installer/README.md` . Changing it later breaks upgrades. 

- A `MajorUpgrade` element so a newer version replaces an older one, with a clear message if a user tries to install an older one. 

17 / 63 

- A ProgId for `.tpms` with the open command, a Start Menu shortcut, and an uninstall entry. 

- Install to Program Files (64-bit). A per-user variant can come later. 

- Never write to the install directory at runtime; all mutable data goes to `%LOCALAPPDATA%` and `%APPDATA%` . 

**P0-22 clean-machine testing.** Windows Sandbox needs Windows Pro or Enterprise with the feature enabled. A `.wsb` file maps a host folder into the sandbox and runs a PowerShell script at logon: install the MSI silently ( `msiexec /i ... /qn /l*v install.log` ), launch the app with a `--smoke-test` flag that opens the GPU context, renders one frame, and exits with code 0, then uninstall and check the install folder is gone. Add `--smoke-test` to the app in this task, because you will reuse it in every later phase. If Sandbox is not available, use a Hyper-V VM with a clean checkpoint you roll back to. 

### 15.3 Schedule 

**One developer, about 5 weeks:** week 1 (P0-01 to P0-10), week 2 (P0-11 to P0-17), week 3 (P0-18, P0-19, start P0-20), week 4 (finish P0-20, P0-21), week 5 (P0-22 to P0-24 plus slack). **Three developers, about 2.5 weeks:** INF takes the P0-01 to P0-10 chain and then the installer; UI takes P0-11 to P0-13 and P0-17; GFX takes P0-14 to P0-16 and P0-18, and helps with testing. 

### 15.4 Phase 0 exit checklist 

1. A signed or unsigned MSI built from a tagged commit installs on clean Windows 10 and Windows 11. 

2. The app opens with the dock layout and diagnostics panel, on a GPU machine and a no-GPU VM. 

3. The upgrade test and the uninstall test pass in the scripted sandbox run. 

4. CI enforces format, lint, tests, license gate, SPDX headers, and dependency direction. 

5. Three ADRs are merged and the docs site is live. 

6. A new contributor can clone the repo and run `cargo xtask ci` successfully by following the README alone (ask someone to try). 

18 / 63 

## 16. Releases, signing and distribution (set up early, refine later) 

1. **Release workflow:** on a version tag, build x64, run `cargo xtask dist` , generate `THIRD-PARTY-LICENSES.html` with `cargo-about` and an SBOM with `cargo-` 

`cyclonedx` , and attach everything to a GitHub Release. 

2. **Code signing:** unsigned installers trigger SmartScreen warnings. Options: a standard or EV certificate, Azure's trusted signing service, or SignPath Foundation (free signing for qualifying open-source projects; check current eligibility). Wire signing into `xtask` , with secrets held in GitHub Actions. 

3. **winget:** write a manifest template under `installer/winget/` and submit your first release to the winget-pkgs repository; automate later with a workflow. 

4. **Auto-update:** evaluate Velopack versus `self_update` against GitHub Releases. Whichever you choose, updates must verify signatures. Defer implementation until v0.1. 

5. **Provenance:** enable GitHub build attestations for release artifacts. 

# Part 4: Phase 1, Geometry Spike 

_The riskiest work in the project. The overview comes first, then the detailed design of each geometry crate, the task table, and the exit criteria._ 

## 17. Phase 1 overview: the geometry spike

This is the technical heart and the highest risk. Build it as library code with tests and a tiny CLI before involving the GUI. Target: one gyroid unit cell, traced, fitted, exported to STEP, opening cleanly in FreeCAD.

### 17.1 Field AST ( `tpms-field` )

1. Define an expression enum: constants, variables `x y z` , parameters, unary and binary operations, `sin` , `cos` , `exp` , `pow` , `min` , `max` , `abs` .

2. Write a CPU evaluator for `f(p)` and an analytic gradient. Start with symbolic differentiation on the AST (simple and exact); consider dual numbers later.

3. Parse text into the AST with `chumsky` . Start with the gyroid:

```
sin(x)*cos(y) + sin(y)*cos(z) + sin(z)*cos(x)
```


4. Add presets: Schwarz P, Schwarz D, Gyroid, Neovius, with a cell size parameter and a level constant `c` .

5. **Tests:** property tests that the gradient matches finite differences; known values at special points; periodicity of each preset.

### 17.2 Tracing ( `tpms-trace` )

To get a point on the surface `f(p) = c` from a nearby starting point:

```
p_next = p - (f(p) - c) * grad_f(p) / dot(grad_f(p), grad_f(p))
```

1. Choose a patch domain. Start simple: a coarse cell of the field cut into quad-like regions, each seeded from a plane grid and projected to the surface.

2. Iterate Newton until `|f - c| / |grad f|` is below tolerance (this ratio approximates the true distance to the surface). Reject patches where `|grad f|` is near zero or the projection folds.

3. Output: a grid of surface points and normals per patch, in f64.

4. **Tests:** every output point satisfies `|f - c|` within tolerance; patches do not selfintersect.

### 17.3 Fitting ( `tpms-fit` )

1. Implement B-spline basis evaluation (Cox-de Boor) for a tensor-product surface of chosen degree (cubic is the usual start).

2. Parameterise samples by their grid coordinates `(u, v)` ; set up the least-squares system for control points. Use banded or sparse solves ( `faer` ), not dense ones.

3. **Boundary first:** fit the patch boundary curves independently, and constrain neighbouring patches to share identical boundary control points. This is what makes the final solid watertight without a sewing step.

4. **Error control:** evaluate the fitted surface at a denser grid and compute `|f(S(u,v)) - c| / |grad f|` . If it exceeds tolerance, insert knots where the error is largest and refit. Stop at a maximum control-point budget and report the achieved error.

5. **Tests:** fit error under tolerance on all presets; shared boundaries match to machine precision.


### 17.4 Assembly and export ( `tpms-brep` , `tpms-step` )

1. Build a minimal B-rep: vertices, edges (B-spline curves), faces (B-spline surfaces), shells.

2. For a sheet TPMS, fit the `f = +t` and `f = -t` level sets separately and cap them at the cell boundary. No shelling or offsetting in Phase 1. This field-offset sheet is the baseline for the spike and the recorded fallback; true uniform thickness is the Phase 2 target, gated by P2-00 (Section 19; D-016).

3. Write a minimal **STEP AP242** exporter: `B_SPLINE_SURFACE_WITH_KNOTS` , advanced faces, closed shell, manifold solid brep. Study the format of `truck-stepio` and files exported from FreeCAD as references.

4. **Validation loop:** script FreeCAD (Python, dev only) to import the STEP, check the shape is valid and closed, and report the volume. Add this as an `insta` snapshot plus an integration test.

5. Also test import into a commercial CAD tool early, since STEP validity differs between kernels.

### 17.5 CLI and early preview

Build a small `tpms-cli` (or an xtask command) that runs field, trace, fit, and export, and prints timing and error statistics. In parallel, write the first raymarch shader in WGSL that renders the implicit field directly so you can look at what you are building.

**Checkpoint (exit criteria for Phase 1):** a gyroid sheet cell exports to STEP, opens in FreeCAD and one commercial CAD tool as a valid solid, with measured fit error below your tolerance, all reproducible from one command.

## 18. Phase 1 in detail: the geometry spike (about 61 developer-days)

### 18.1 Goal, scope, and the honest hard part

**Goal:** one gyroid sheet cell, from a formula to a valid STEP solid, with a measured error bound. **Out of scope for the spike:** GUI integration, GPU kernels (except the raymarch preview), lattices, grading, plugins.

**A correction to the shorthand in Section 17.2.** Section 17.2 says to generate patches by projecting a parametric grid onto the level set. That is fine _inside_ one patch, but it hides the real difficulty: **how the surface is divided into patches so that neighbouring patches share exactly the same boundary curve.** If two patches are projected independently from different grids, their edges will not coincide, and you would need the sewing step this design is trying to avoid. For example, a patch that is a height field over the xy plane


and its neighbour that is a height field over the yz plane have boundaries that cannot be made to match by construction. So the spike starts with a short, time-boxed layout experiment (task P1-00) before any fitting code is written.

#### **Leading hypothesis (to be validated, not assumed): section curves, n-gon splitting, Coons-Newton patches.**

1. Cut the unit cell with the coordinate planes at 0, 1/2, and 1 of the cell (and any other planes the symmetry suggests). The level set meets each plane in a _section curve_ ; these curves are computed once, shared by the two cells or sub-boxes on either side, and become the patch boundaries.

2. The surface inside each sub-box is a region bounded by section-curve segments. A region with n sides (n may be 3, 4, 6, and so on) is split into n quads by adding a centre point and a curve from the centre to the midpoint of each side. Those interior curves are produced by tracing and are shared only between sibling quads.

3. Each quad has four known boundary curves lying exactly on the surface. A **Coons patch** blends them into a surface guess, and every sample is then projected onto `f = c` by Newton. Because the boundary samples already satisfy `f = c` , projection leaves them in place, so the boundary of the patch equals the shared curve.

4. Surface fitting then approximates the projected samples with boundary control points held fixed.

**Why this should work:** all shared geometry is a curve fitted once and reused, so watertightness comes from construction, and the section curves on the cell faces are exactly what the cap faces of a sheet solid need (Section 18.6). **Where it might fail:** section curves can be tangent to planes at special points, regions can be non-disc-shaped (with holes or touching themselves) for some sub-box choices, and quads from n-gon splitting can be badly shaped. The layout experiment is there to find out.

**Fallbacks if the experiment fails** (decision gate D-001, Section 5): (a) trimmed heightfield patches, which need parameter-space trim curves and a more complex STEP writer; (b) derive the quad layout from a coarse isosurface mesh but keep the geometry exact (mesh gives topology only, every vertex and edge is Newton-projected onto the field); (c) as a last resort, ship v0.1 with dense mesh export (STL or 3MF) and treat B-spline export as a follow-up release. Option (c) must be named in the roadmap now so a failed spike changes the schedule rather than the whole project.


18.2 Units and tolerances (decide before writing code)

|Quantity|Default|Notes|
|---|---|---|
|Cell size<br>`L`|user parameter, in millimetres|Internally the field uses phase<br>coordinates<br>`X = 2*pi*x/L`|
|Geometric<br>tolerance<br>`eps`|`1e-3 * L`|Maximum allowed distance<br>between the fitted surface and<br>the true level set|
|Newton|`abs(f - c) / abs(grad f) <`|Measured as an estimated|
|convergence|`1e-10 * L`in f64|distance, not as raw<br>`f - c`|
|Minimum gradient|`abs(grad f) > 1e-6`(phase<br>units)|Below this a point is treated as<br>singular and the layout step must<br>avoid it|
|Spline degree|cubic in both directions|Fixed for the spike|
|Thickness|field offset<br>`t`(the sheet is<br>`abs(f - c) <= t`)|Approximate wall thickness is<br>`2t`<br>`/ abs(grad f)`, which varies over<br>the surface; report the true min,<br>mean, and max measured<br>numerically|


A subtle point: `f = c + t` and `f = c - t` are not equidistant offsets of `f = c` , because `abs(grad f)` varies. The _thickness is therefore not uniform_ in field-offset mode. This field-offset cell is the **Phase 1 baseline, not the final thickness model**: Phase 2 targets true uniform physical thickness in all three modelling modes, gated by the P2-00 spike with a recorded fallback to nominal field offset if the spike fails (Section 19; D-016). Make the true/nominal distinction visible in the UI and the docs so users do not assume otherwise.

### 18.3 `tpms-field` design

#### **Expression arena with hash-consing:**


```
pub struct ExprId(u32);
```

```
pub enum Node {
    Const(u64),          // f64 bits, so nodes can be hashed
    Var(Axis),           // X, Y, Z
    Param(ParamId),      // named user parameter
    Add(ExprId, ExprId),
    Mul(ExprId, ExprId),
    Neg(ExprId),
    Powi(ExprId, i32),   // integer power only in the spike
    Sin(ExprId), Cos(ExprId), Exp(ExprId),
    Abs(ExprId), Min(ExprId, ExprId), Max(ExprId, ExprId),
}
```

```
pub struct Arena { nodes: Vec<Node>, intern: HashMap<Node, ExprId> }
```

Hash-consing means building `sin(X)` twice gives the same `ExprId` , which makes common-subexpression elimination, caching, and the content-addressed job keys (Section 19) cheap and reliable.

**Evaluation:** a scalar evaluator over the arena in topological order (nodes are created after their children, so index order is already topological), plus a batched evaluator that processes arrays for the CPU backend. **Gradient:** symbolic differentiation into three new expression roots, with constant folding and the rules `0 + a = a` , `1 * a = a` , `0 * a = 0` . Differentiation rules: `d(a+b) = da + db` , `d(a*b) = da*b + a*db` , `d(sin a) = cos(a)*da` , `d(cos a) = -sin(a)*da` , `d(exp a) = exp(a)*da` , `d(a^n) = n*a^(n-1)*da` . Abs, min, and max use a sub-gradient (document the behaviour at kinks). Hessians are not needed for the spike.

**Presets** (phase coordinates `X, Y, Z` , level `c` ):


|Name|Field||||
|---|---|---|---|---|
|Gyroid|`sin`|`X cos Y`|`+ sin Y`|`cos Z + sin Z cos X`|
|Schwarz P|`cos`|`X + cos`|`Y + cos`|`Z`|
|Schwarz D|`sin`|`X sin Y`|`sin Z +`|`sin X cos Y cos Z + cos`|
||`X si`|`n Y cos`|`Z + cos`|`X cos Y sin Z`|
|Neovius|`3 (`<br>`cos`|`cos X +`<br>`Z`|`cos Y +`|`cos Z) + 4 cos X cos Y`|


Check each against a trusted reference (a textbook or a published TPMS tool) in a test, since a transcription error here corrupts everything downstream.

**Parser grammar** (for `chumsky` ):

```
expr   = term { ('+' | '-') term }
term   = unary { ('*' | '/') unary }
unary  = '-' unary | power
power  = atom [ '^' unary ]
atom   = number | ident | ident '(' [ expr { ',' expr } ] ')' | '(' expr ')'
```

Decision D-004: whether to allow implicit multiplication such as `sin(x)cos(y)` . It is friendly for mathematicians but ambiguous ( `x(y)` could be a call). Recommended: **require explicit** **`*` in the spike** , and add a clearly specified implicit-multiplication rule later. Error messages must carry source spans so the UI can underline the exact token.

**Tests:** (1) the symbolic gradient matches central finite differences at 1000 random points for every preset; (2) each preset is periodic over `2*pi` in each axis; (3) round trip: print then parse gives the same hash-consed root; (4) parser fuzzing ( `cargo-fuzz` ) with no panics and no unbounded recursion on deeply nested input.

### 18.4 `tpms-trace` design

**Primitive 1: point projection.** Given a start point `p` near the surface, iterate

```
p <- p - (f(p) - c) * grad_f(p) / dot(grad_f(p), grad_f(p))
```

until `abs(f(p) - c) / abs(grad f(p))` is below the tolerance (maximum 30 iterations). Return failure if the gradient is below the minimum, if the step exceeds a fraction of the cell size (a runaway), or if the iteration count is exceeded. Failure must be a value


( `Result` ), never a panic, because the layout code needs to recover.

**Primitive 2: section curve tracing.** For the plane `x = x0` , define `g(y, z) = f(x0, y, z) - c` . Starting from a seed on the curve, use predictor-corrector steps: tangent `t = (- g_z, g_y)` normalised, predict `q = p + h*t` , correct by projecting `q` onto `g = 0` using the 2D gradient. Choose the step `h` from the local curvature (smaller where the curve bends) and stop when the curve closes on itself or exits the face rectangle. Find seeds by scanning the face on a coarse grid for sign changes of `g` and bisecting along the cell edges. Output an ordered polyline in f64 with the arc length of each point. Because the plane is fixed, every traced point lies exactly on the plane (to rounding), which is important later: a planar curve fitted with a B-spline stays in the plane automatically (the basis functions sum to one, so affine constraints are preserved).

**Primitive 3: interior curve.** To connect a centre point to an edge midpoint, build a straight segment between them in a local chart, sample it densely, and project each sample onto the surface with Primitive 1. Reject the curve if two consecutive samples are more than a few times the average spacing apart (a sign of jumping across sheets).

**Layout builder (output of the experiment, P1-00 to P1-04):** produces a _planar graph on the surface_ : vertices (points where section curves meet), edges (traced curves), and faces (n-gons). A validation pass checks Euler's formula for each closed shell and that every edge is used by exactly two faces (or one face plus a cell-boundary cap).

**Coons-Newton patch sampling:** for a quad with boundary curves `C0(u), C1(u)` (bottom and top) and `D0(v), D1(v)` (left and right), corners `P00, P10, P01, P11` :

```
S(u,v) = (1-v)*C0(u) + v*C1(u) + (1-u)*D0(v) + u*D1(v)
         - [ (1-u)(1-v)*P00 + u(1-v)*P10 + (1-u)v*P01 + u*v*P11 ]
```

Sample `S` on an `N x M` grid in `(u, v)` and project each interior sample with Primitive 1. Boundary samples come directly from the fitted boundary curves. Check the Jacobian sign of the sampled grid (the signed area of every grid cell) to detect folds, and reject the patch if any cell flips. Report the minimum cell quality so you can see which layouts are marginal.

### 18.5 `tpms-fit` design

**Curve fitting.** Parameterise the traced points by chord length, use a clamped cubic knot vector with `n` control points (uniform interior knots at first), and solve the least-squares problem with the end points interpolated. The normal equations of a B-spline are banded


with bandwidth 4 for cubic, so use a banded Cholesky solve (from `faer` , or a small handwritten solver). Output control points and the knot vector.

**Surface fitting with fixed boundaries.** Let the sample grid be `Q` (an `N x M` array of 3D points) and let `Bu` , `Bv` be the basis matrices at the sample parameters. The full tensorproduct model is `S = Bu * P * Bv^T` . Keep the boundary rows and columns of `P` fixed from the fitted boundary curves, and solve only for the interior control points. The key observation is that the interior problem is still separable: subtract the contribution of the fixed boundary control points from the samples to get a residual `R` , then

```
R = Bu_int * P_int * Bv_int^T
P_int = pinv(Bu_int) * R * pinv(Bv_int)^T
```

where `Bu_int` and `Bv_int` are the basis matrices restricted to the interior control indices. This is two small banded least-squares solves per coordinate, not one huge system. Patches meet with position continuity (C0), which is what STEP B-rep solids require; tangent continuity (G1) is not enforced and not needed for a valid solid.

#### **Error estimate and refinement loop.**

1. Evaluate the fitted surface on a grid four times denser than the sample grid.

2. For each evaluated point `S` , the geometric error estimate is `abs(f(S) - c) / abs(grad f(S))` .

3. If the maximum error is above `eps` , increase the number of control points ( `n` and `m` by 2) and refit.

4. Stop at a maximum control-point budget and report the achieved error, never silently accept a patch that misses tolerance.

For the spike, **use the same resolution** **`N` for every patch and every shared edge** in a cell (the loop above refines all of them together). That wastes control points but guarantees that neighbouring patches have identical boundary curves, with no knot or degree reconciliation. Adaptive per-patch resolution is a later optimisation (decision D-005) and needs either degree elevation or knot insertion on shared edges.

**Invariants to test with** **`proptest` :** shared boundary control points are bit-identical between neighbours; the fitted patch interpolates its four corners exactly; the error estimate is never lower than a brute-force nearest-point distance by more than a stated margin (validate the estimate itself against a slow reference on a few patches).


18.6 `tpms-brep` and `tpms-step` design

**Topology of a clipped sheet cell.** A sheet TPMS cell is the region `abs(f - c) <= t` inside the box `[0,L]^3` . Its boundary consists of three kinds of faces:

1. **Skin faces:** the B-spline patches of the `f = c + t` level set.

2. **Skin faces** of the `f = c - t` level set (opposite orientation, because the solid lies between the two).

3. **Cap faces:** planar faces on the six box faces, each bounded by the section curves of both skins on that plane, plus any straight segments along the box edges.

Edges are either section curves (shared by one skin patch and one cap face) or interior patch edges (shared by two skin patches), or box-edge segments (shared by two cap faces). Vertices are where curves meet. A closed, manifold shell requires that **every edge is used exactly twice, in opposite directions** , and the validator in P1-10 and P1-17 must check this before any STEP file is written. This clipped-cell assembly is the second hardest part of the spike after the layout, so it has its own tasks (P1-17, P1-18) and its own risk entry in Section 4.

**Lattice payoff (Phase 2):** section curves on opposite cell faces are translations of each other, and the cap faces between two adjacent cells are identical and oppositely oriented. When you fuse cells into one solid, those cap pairs cancel and are simply omitted, so **no Boolean operation is needed** to merge a lattice.

**STEP file structure (AP242 or AP214: decide in D-006).** Many importers read AP214 more reliably than AP242; implement the entity subset once and make the schema string a parameter, then test both in the FreeCAD and commercial-CAD checks. Header sketch (verify against the standard):

```
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('TPMS Workbench export'),'2;1');
FILE_NAME('cell.step','2026-12-13T00:00:00',('author'),('org'),'tpms-step
0.1','TPMS Workbench','');
FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));
ENDSEC;
DATA;
/* entities */
ENDSEC;
END-ISO-10303-21;
```


**Entity subset to implement:** `CARTESIAN_POINT` , `DIRECTION` , `AXIS2_PLACEMENT_3D` , `PLANE` (for caps), `VERTEX_POINT` , `B_SPLINE_CURVE_WITH_KNOTS` , `EDGE_CURVE` , `ORIENTED_EDGE` , `EDGE_LOOP` , `FACE_OUTER_BOUND` and `FACE_BOUND` , `ADVANCED_FACE` , `B_SPLINE_SURFACE_WITH_KNOTS` , `CLOSED_SHELL` , `MANIFOLD_SOLID_BREP` , `ADVANCED_BREP_SHAPE_REPRESENTATION` , the product definition chain ( `PRODUCT` , `PRODUCT_DEFINITION` , `SHAPE_DEFINITION_REPRESENTATION` and friends), and the geometric context with length units (millimetre), plane-angle units, and an uncertainty value (set it to about one tenth of `eps` ).

A bicubic patch entity looks like this (argument order from memory; check it against the schema):

```
#40=B_SPLINE_SURFACE_WITH_KNOTS('',3,3,((#1,#2,#3,#4),(#5,#6,#7,#8),
(#9,#10,#11,#12),(#13,#14,#15,#16)),.UNSPECIFIED.,.F.,.F.,.F.,(4,4),(4,4),
(0.,1.),(0.,1.),.UNSPECIFIED.);
```

The knot vector is written as _distinct values plus multiplicities_ , not as a flat list. Real numbers in STEP must contain a decimal point ( `1.` or `1.0E-3` , never `1` or `1e-3` ), so write one number formatter and test it.

**Writer design rules:** (1) a pure function from the in-memory B-rep and options to a `String` , with no global state; (2) **deterministic output** (stable entity ordering and numbering, fixed number format) so `insta` snapshots are meaningful; (3) entity IDs assigned by a single counter in one place; (4) every B-rep face stores `same_sense` explicitly, and the writer never flips orientation silently; (5) a built-in self-check pass that re-reads its own output with a tiny parser and verifies that every `#n` reference resolves. **Develop the writer in parallel with the geometry.** Start P1-19 and P1-20 with a synthetic solid (a box with one bicubic bulging face) so the STEP work does not wait for the layout experiment. Real geometry then plugs in later.

### 18.7 Validation harness

#### **Automated checks on every exported cell:**

1. **Pure-Rust topology check:** edge-use count, closedness, orientation consistency, no degenerate faces.

2. **FreeCAD import script** (run with the FreeCAD command-line executable, a dev-only Python dependency): read the file, then assert the shape is valid, has exactly one solid, and has a positive volume. Also run FreeCAD's shape check and fail on any reported error.


3. **Independent volume check:** compute the volume of the region `abs(f - c) <= t` by dense grid sampling (for example 300 samples per axis) or Monte Carlo with a fixed seed, and require that FreeCAD's volume agrees within 1 percent (tighten after you see real numbers). A wrong sign convention or a missing cap face shows up here immediately.

4. **Round trip stability:** export, import, re-export (when the importing tool allows it) and compare face and edge counts.

**Manual checks (record results in** **`docs/interop-matrix.md` ):** open the same file in at least one commercial CAD system and one other free viewer. For each, record: opens or not, solid or shell or surfaces only, any healing messages, and whether a Boolean cut with a simple block succeeds. This matrix is the real definition of STEP validity, so grow it every release.

### 18.8 Phase 1 task table (about 61 developer-days)

|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P1-00|Layout experiment on one gyroid<br>cell: section curves, n-gon split,<br>Coons-Newton; throwaway<br>prototype is fine (Python with<br>NumPy is acceptable, never<br>merged into the product)|GEO|5|P0-06|Written report: which strategy<br>works, with images; decision D-<br>001 recorded|
|P1-01|Expression arena, hash-consing,<br>scalar and batched evaluators|GEO|2|P0-06|Unit tests pass; building the same<br>expression twice returns the<br>same id|
|P1-02|Symbolic gradient and simplifier|GEO|2|P1-01|Gradient matches finite<br>differences at 1000 random<br>points per preset|
|P1-03|Parser with source spans and<br>readable errors|GEO|2.5|P1-01|Grammar tests plus a snapshot<br>test of error messages|
|P1-04|Presets, reference-value tests,<br>periodicity tests|GEO|1|P1-02|All four presets verified against a<br>trusted reference|
|P1-05|Fuzz targets for the parser and<br>the expression printer|GEO|0.5|P1-03|10 minutes of fuzzing with no<br>panic|
|P1-06|Newton point projection with<br>explicit failure modes|GEO|1.5|P1-02|10,000 random starts converge or<br>fail cleanly; none panic|


|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P1-07|Planar section curve tracer<br>(seeds, predictor-corrector,<br>closing, exit detection)|GEO|3|P1-06|Traced curves satisfy the<br>tolerance; closed loops close to<br>within<br>`eps`|
|P1-08|Layout builder: sub-box<br>classification, vertices, edges|GEO|4|P1-00, P1-<br>07|Planar graph produced for the<br>gyroid cell|
|P1-09|n-gon splitting and interior curves|GEO|3|P1-08|Every face of the graph is a quad|
|P1-10|Layout validator (edge-use, Euler<br>characteristic, orientation)|GEO|1.5|P1-09|Validator passes on gyroid, P, D;<br>fails on a deliberately broken<br>layout|
|P1-11|B-spline basis, knot vectors, curve<br>and surface evaluation|GEO|2|P0-06|Partition of unity and derivative<br>tests pass|
|P1-12|Curve fitting with banded solve|GEO|2|P1-11|Fits section curves under<br>`eps`;<br>planar curves stay planar|
|P1-13|Coons-Newton sampler with fold<br>detection|GEO|2|P1-06, P1-<br>09|No folds on the test cell;<br>boundary samples match curves<br>exactly|
|P1-14|Surface fit with fixed boundary<br>control points (separable solve)|GEO|3|P1-11, P1-13|Interpolates corners; boundary<br>control points bit-identical to the<br>curves|
|P1-15|Error estimator and refinement<br>loop with a control-point budget|GEO|2|P1-14|Reports achieved error; never<br>silently accepts a bad patch|
|P1-16|Slow reference error checker and<br>property tests|GEO|1.5|P1-15|Estimator agrees with brute force<br>within the stated margin|
|P1-17|B-rep data structures and skin<br>assembly with topology checks|GEO|3|P1-10, P1-<br>15|Skins form closed, consistently<br>oriented shells|
|P1-18|Cap faces from box-face section<br>curves and box-edge segments|GEO|3|P1-17|Full sheet cell is one closed<br>manifold shell|
|P1-19|STEP writer core: numbering,<br>number formatting, header, self-<br>check|GEO|3|P0-06|Synthetic box round-trips<br>through the self-check parser|
|P1-20|STEP geometry and topology<br>entities, product structure|GEO|2|P1-19|Synthetic curved-face solid<br>imports into FreeCAD as a valid<br>solid|
|P1-21|`insta`snapshots and a<br>determinism test|INF|1|P1-20|Two runs produce byte-identical<br>files|
|P1-22|FreeCAD validation script and CI<br>job|INF|2|P1-20|CI fails on an invalid solid|


|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P1-23|Numerical volume check|GEO|1.5|P1-18, P1-<br>22|FreeCAD volume within the<br>agreed percentage of the<br>numerical volume|
|P1-24|Commercial CAD import matrix|GEO|1|P1-23|Matrix committed with results<br>and screenshots|
|P1-25|`tpms-cli`: formula in, STEP and a<br>statistics report out|GEO|1|P1-23|One command reproduces the<br>exit-criteria cell|
|P1-26|Minimal wgpu window with<br>raymarched implicit preview|GFX|3|P0-16|Gyroid renders interactively;<br>changing<br>`c`updates in real time|
|P1-27|`criterion`benchmarks for<br>projection, tracing, fitting|INF|1|P1-15|Baseline numbers stored in the<br>repo|
|P1-28|Spike report, ADR-004 (patch<br>layout), decision log updates|ARCH|1|all|Report merged; Phase 2 scope<br>confirmed or adjusted|


**Critical path:** P1-00, P1-08, P1-09, P1-13, P1-14, P1-17, P1-18, P1-23, P1-25. Everything else (field crate, B-spline basics, STEP writer on synthetic geometry, raymarch preview) can run in parallel. With one developer, expect about 12 to 13 weeks of focused work, or about 18 with the 1.5x planning buffer; with three, about 5 weeks of focused work, or about 8 with the buffer. A 7-week Phase 1 is realistic only with about three developers working in parallel.

### 18.9 Phase 1 exit criteria and contingency triggers

#### **Exit criteria (all required):**

1. For a gyroid sheet cell ( `L = 10 mm` , `c = 0` , a chosen `t` ), the maximum estimated geometric error is at most `1e-3 * L` , and the report lists it.

2. The exported STEP imports as a single valid solid in FreeCAD, and in at least one commercial CAD system, with no healing needed.

3. FreeCAD's volume matches the independent numerical volume within the agreed percentage.

4. One command ( `tpms-cli` ) reproduces everything from the formula, and the export is byte-deterministic.

5. The same pipeline also works for Schwarz P and Schwarz D (it does not have to be pretty, but it must be valid).

6. The spike report, ADR-004, and the interop matrix are merged.


**Contingency triggers (decide the thresholds now so nobody argues later):**

|Trigger|Action|
|---|---|
|P1-00 report is inconclusive after 5 days|Take fallback (b), mesh-derived layout with<br>exact projection, and continue|
|P1-08 through P1-10 exceed 12 days in total|Stop, review with the whole team, consider<br>fallback (a) or (b)|
|The B-rep passes the Rust topology check<br>but FreeCAD reports an invalid shape|Isolate with the synthetic solid; compare<br>against a FreeCAD-exported file of a similar<br>shape before touching the geometry|
|STEP opens in FreeCAD but not in the<br>commercial CAD tool|Try the other schema string (D-006), then<br>check entity subset and unit declarations<br>before anything else|
|Fit error cannot reach<br>`eps`within the<br>control-point budget|Check layout quality (badly shaped quads)<br>before raising the budget|
|Total spike effort passes 1.5 times the<br>estimate|Invoke fallback (c): plan v0.1 around mesh<br>export, and move B-spline export to v0.2|

## 19. Phase 2 overview: the workbench MVP (v0.1)

1. **Engine** ( `tpms-engine` ): represent the project as a graph of jobs (field, trace, fit, assemble, export). Key every result with a `blake3` hash of its inputs; cache in memory ( `moka` ) and on disk ( `redb` ). Add cancellation and progress events.

2. **ComputeBackend trait** ( `tpms-backend` ): define capabilities (f32/f64, memory, max workgroup), submit and cancel jobs, and stream results. Implement the **CPU backend** first ( `rayon` ), then the **local GPU backend** ( `wgpu` compute for sampling and Newton in f32, with the CPU doing the f64 polish).

3. **Kernel conformance tests:** CPU and GPU outputs must agree within a stated tolerance on every preset. Run these on a GPU machine nightly.


4. **Preview tiers** ( `tpms-render` ): raymarched implicit view (instant), GPU mesh view (surface nets) for orbiting and sectioning, fitted-patch view with an error heatmap.

5. **UI:** formula editor with live error messages, a node graph ( `egui-snarl` ) for composing fields (blend, grade, thickness), parameter panels, a job monitor, plots ( `egui_plot` ), and a diagnostics panel. Spend real design time here: consistent spacing, a custom theme and font, keyboard shortcuts, undo/redo for every parameter edit, and responsive dragging (render the cheap tier while dragging, refine on release).

6. **Lattice instancing:** translate and reflect the fitted fundamental patches across the domain, share boundary data, and export an assembled STEP.

7. **Projects:** `.tpms` files (RON via `serde` ) with a schema version and migration functions from day one.

8. **Ship:** signed MSI, ZIP, winget entry, and the auto-updater.

### 19.1 v0.1 product scope

The purpose statement adds three modelling environments and a target-density,
uniform-thickness workflow to the MVP. The following is the v0.1 scope contract; the
Phase 2 task table is written from it after P2-00.

| Environment | v0.1 behaviour |
|---|---|
| **Uniform** | One family, constant cell size, target physical thickness and target relative density; fitted cells may share one definition and be instanced across the domain. |
| **Gradient** | One family, with distribution functions over target thickness, level and target density per cell/region. Linear, radial, smoothstep and formula-defined maps are supported. Cell-size grading is deferred. |
| **Heterogeneous** | A region grid with a family and parameters per region, hard interfaces, and a validated multi-body STEP compound/assembly. Blended transitions are deferred. |

The **Specimen** panel configures the domain shape and size, the surface family, the
cell distribution (counts per axis plus per-cell/region parameter maps), the target
physical wall thickness and tolerance, the target relative density, and the fit
tolerance.

**Thickness.** The v0.1 target is true physical wall thickness in all three modes,
including a spatially varying target `t(x)`. The guide's field-offset sheet
`abs(f - c) <= t` remains the Phase 1 baseline and the fallback. True thickness is gated
by **P2-00**, a 5-10 day experiment that compares a normalised-distance shell with
normal-projected offset sampling and B-spline fitting. It must meet a pre-recorded
thickness tolerance, avoid self-intersections, produce a closed shell, import as valid
STEP in FreeCAD and write watertight STL. If it fails, the fallback is nominal field-offset
thickness with explicit UI labelling, or STL-only true thickness with STEP nominal. No
fallback is applied silently.

**Relative density.** Target relative density is a first-class input in every mode. The
engine calibrates thickness or level per cell/region, then reports target, achieved value
and tolerance. A target that cannot be met is a typed failure with a suggested range.

**Assembly and export.** Uniform specimens use cell instancing. Gradient and
heterogeneous specimens export validated per-cell or per-region solids as a STEP
compound/assembly with interface caps; v0.1 does not require a Boolean union or a single
fused solid. STL is tessellated from the validated B-rep at a stated tolerance and is
watertight per shell. CSV exports versioned metrics, validation and parameter records.
`.tpms` project files are v1 in Phase 2, with migrations, autosave and recovery.

**Preview and inspection.** The Live, Mesh, Fitted and B-rep tiers remain. The Inspector
shows target and achieved density, thickness minimum/mean/maximum, fit error, topology
validation and model properties; it never shows only a nominal value.

### 19.2 Must, should and later

**Must ship in v0.1:** the three environments, the Specimen panel, target density,
true thickness (subject to P2-00), STEP/STL/CSV/project export, preview and validation.

**Should ship if the buffer allows:** blended heterogeneous transitions, cell-size
grading, and the optional node graph.

**Later:** material-property simulation and homogenisation (Phase 6), remote compute
(Phase 4), plugins (Phase 3), scripting (Phase 5), imported specimen shapes, and a
single fused solid for heterogeneous specimens.

**Checkpoint:** a user can design a uniform, gradient or heterogeneous specimen, set
target thickness and relative density, preview it, validate the fit and export STEP,
STL, CSV and a project archive without touching the command line.

_These are design contracts to build against, not final code. Treat every signature as a proposal to be tightened when the first implementation exposes problems, and record changes as ADRs once the API has outside users._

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

## 22. GPU design 

**Shared device.** The render and local-compute code use the same `wgpu::Device` and `Queue` , so field samples and patch control points stay in GPU buffers between compute and draw, with no copies across the CPU. 

**Shader generation.** Walk the expression arena in index order and emit one WGSL `let` per node, so common subexpressions are shared automatically. Parameters live in a uniform buffer. 

- **Parameter change** (slider drag): update the uniform only, with no recompilation. This is what makes sliders feel instant. 

- **Formula change:** regenerate WGSL, hash it, and look the pipeline up in a cache keyed by the AST hash; compile in the background (debounced by roughly 150 ms) and keep rendering the old pipeline until the new one is ready. 

**Periodicity and precision.** Compute phase from a cell-local coordinate ( `X = 2*pi*fract(x / L)` ), not from the raw world coordinate, so f32 precision does not degrade far from the origin in large lattices. 

**Raymarch (tier 0).** A TPMS field is not a distance field, so plain sphere tracing can step too far. Use `step = max(min_step, (abs(f - c) - t) / K)` where `K` is a conservative bound on `abs(grad f)` for the formula (derive it analytically for the presets, or estimate it by sampling and add a safety margin), with a relaxation factor around 0.7 to 0.9. Verify with visual tests: render known views and compare against a fine reference to catch missed thin walls. Normals come from the analytic gradient. A debug mode should colour pixels by step count to find slow regions. 

**Newton kernel (tier 2 support).** One thread per sample, workgroup size 64, a fixed iteration count (about 8), a per-sample `converged` flag, and output buffers for position and residual. The CPU then re-polishes unconverged samples and every boundary sample in f64. 

37 / 63 

**Conformance tests.** A fixed set of input points per preset runs through the CPU f64 evaluator and the GPU f32 kernel. The test asserts agreement within a stated tolerance relative to the cell size (start with `1e-4` ) and records the worst case. Run on a real-GPU machine nightly, and on a software adapter (WARP on Windows) in hosted CI so the pipeline is exercised on every PR. 

**Profiling.** Use wgpu timestamp queries around each pass and show them in the diagnostics panel; capture frames with RenderDoc when debugging. 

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

38 / 63 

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

39 / 63 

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



40 / 63 

These are a breakdown of work that belongs inside the rough Phase 2 and Phase 4 estimates in Section 3. When you write those phases' task tables, check whether they were counted, and add about 13 and 8.5 developer-days respectively if not. 

**Tests:** the CPU-only mode runs on hosted CI for every PR; the local GPU mode runs nightly on a real-GPU machine; remote mode is tested against a worker process on the loopback interface, including a test that kills the worker mid-job and expects the job to finish elsewhere; and a privacy-lock test asserts that no network connection is opened while the lock is on. 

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
|Density calibration per specimen (CPU, 8 cores)|measure; initial goal under 2 s uniform, under 10 s gradient/heterogeneous|
|Offset-shell construction and fit per cell|measure; initial goal a few seconds; P2-00 records the baseline|
|STL tessellation and write (1M triangles)|under 2 s|
|CSV export and `.tpms` project save|under 100 ms|
|Startup to interactive window|under 2 seconds on an SSD|
|Idle memory|under 300 MB|
|Installer size|under about 60 MB|


**Regression policy:** `criterion` benchmarks run nightly on a fixed machine, and a drop of more than 10 percent against the stored baseline opens an issue automatically. Keep a `docs/performance.md` with the current numbers and the hardware they were measured on.


**Instancing and file size:** a lattice of identical cells should be exported as one STEP definition plus placed instances, not as copies of the geometry, or file sizes grow with cell count. Check how each target CAD system handles instanced assemblies (the mappeditem mechanism) in the interop matrix before relying on it.

**Thickness and density accuracy:** true uniform thickness is accepted when the measured
maximum absolute error is within `max(0.02 mm, 2 % of target)` (refined by P2-00);
relative density is accepted when target and achieved differ by less than the user's
tolerance (default 1 % relative). Measure before enforcing; record the hardware and
baseline in `docs/performance.md`.


_This part specifies the interface for the egui-based application. Layouts, shortcuts, and widget behaviour are proposals to validate with mock-ups and user tests (Section 38) before the build starts. Library capabilities named here (AccessKit support, UI testing crates, icon sets) are from memory: verify them first._

## 25. Design goals and principles

The interface has one job: let someone go from an idea to a validated, exportable TPMS lattice quickly, while always showing how trustworthy the result is.

1. **Instant feedback.** Every control that changes the surface updates the viewport within one or two frames, using the cheapest preview tier while the user is dragging, and refining when they let go.

2. **Show the tier.** A visible badge says what the user is looking at: _Live_ (raymarched), _Mesh_ , _Fitted_ , or _B-rep_ . Nobody should mistake a preview for the exportable geometry.

3. **Honest numbers.** Fit error, wall thickness (minimum, mean, maximum, target and achieved relative density, and whether thickness is true uniform or nominal field offset) are always one glance away, with units.

4. **Never block.** All computation runs off the UI thread. A busy app still orbits, pans, and cancels.

5. **Always show where work runs.** A status chip names the device in use (GPU name, CPU, or remote provider), as specified in Section 23.

6. **Safe by default.** Undo and redo for every edit, autosave with crash recovery, and confirmation only for irreversible actions.

7. **Dense for experts, discoverable for beginners.** Sensible defaults, a command palette, tooltips that teach, and a sample gallery, without hiding power features.

8. **One way to do each thing** in the main UI; alternatives (scripts, plugins, command line) are for automation, not for duplicating buttons.

## 26. Users and core workflows

|User|Goal|What they need most|
|---|---|---|
|Design engineer|Produce a manufacturable lattice<br>and send it to CAD|Fast iteration, trustworthy STEP,<br>thickness and porosity numbers|
|Researcher|Compare formulas and parameters,<br>run simulations|Parameter sweeps, plugin solvers,<br>reproducible projects|
|Educator or<br>hobbyist|Explore and visualise TPMS shapes|Presets, beautiful live preview,<br>easy sharing|
|Plugin author|Extend the app|A clear panel API and a dev mode<br>with logs|


**Seven workflows the UI must make effortless** (each has a click or step budget used in usability tests):

1. **First model:** open the app, choose a preset, see it live, change a slider. _Budget: under 30 seconds, 3 actions._

2. **Design a lattice:** choose the model mode, set specimen dimensions, cell distribution, target wall thickness and target relative density; check the metrics. _Under 2 minutes._

3. **Validate and export:** run the fit, review the error heatmap and thickness/density report, export STEP, STL, CSV and the project archive. _Under 5 actions after design is done._

4. **Compare variants:** duplicate a design, change one parameter, view both side by side. _Under 1 minute._

5. **Run a heavy job elsewhere:** choose a remote provider, submit, come back later, resume. _Under 5 actions once the provider exists._

6. **Gradient design:** choose Gradient mode, bind distribution functions to target thickness, level or target density, preview the map and metrics, fit and export. _Under 3 minutes._

7. **Heterogeneous design:** choose Heterogeneous mode, assign families and parameters to regions, preview interfaces, validate each body, export the STEP compound. _Under 4 minutes._

## 27. Main window layout 

The default **Design** workspace uses four regions around a central viewport, built with `egui_dock` so every panel can be moved, tabbed, floated, or collapsed. 

43 / 63 

|`+---------------------------`<br>`------+`<br>`| File  Edit  View  Compute`<br>`[Ctrl+K]|`<br>`+------------------+--------`|`-------------------------------------------------`<br>`Plugins  Help   [Design|Analyze|Export|Jobs]`<br>`-----------------------------------+-------------`|
|---|---|
|`------+`<br>`| FIELD            |  [Live|`<br>`|`|`Mesh|Fitted|B-rep]  [Section] [Heat]|  INSPECTOR`|
|`|  Preset: Gyroid v|`<br>`[Fit]   |`<br>`|  Formula:        |`<br>`|`|`|  [Lattice]`<br>`|  [Metrics]`|
|`|  sin(x)*cos(y)...|`<br>`|`|`3D VIEWPORT                    |`|
|`|  Level c  [0.00] |`<br>`10 mm |`|`(orbit, pan, zoom, cube gizmo)     |  Cell size`|
|`|  Thickness [0.30]|`<br>`50x50x50  |`|`|  Domain`|
|`|  Cell size [10  ]|`<br>`stats  |`|`|  Thickness`|
|`|  Parameters      |`<br>`max   |`<br>`|                  |   tier`<br>`%    |`<br>`+------------------+--------`<br>`------+`<br>`| JOBS | LOG | CONSOLE | PLO`<br>`(collapsible)     |`<br>`| Fit cell 3/12 ######-----`<br>`|`<br>`+---------------------------`|`|  min  mean`<br>`badge: Fitted    error <= 0.008 mm |  Volume 31.4`<br>`-----------------------------------+-------------`<br>`TS`<br>`local GPU            [cancel]`<br>`-------------------------------------------------`|
|`------+`<br>`| [GPU: RTX ...] [Tol 0.001`<br>`1.2G]|`<br>`+---------------------------`<br>`------+`|`L] [mm] [Autosaved 12:03] [Job: fitting 52%] [Mem`<br>`-------------------------------------------------`|



**Region sizes (defaults, all resizable and remembered):** left dock 280 px, right dock 320 px, bottom dock 220 px and collapsed until a job runs or the user opens it, minimum window 1100 by 700 px. The viewport takes all remaining space and is the visual focus; docks use a quieter surface colour. 

44 / 63 

#### **Panel inventory** 

|Panel|Contents|Default dock|Phase|
|---|---|---|---|
|Field|Preset gallery, formula editor, level,<br>thickness, cell size, named<br>parameters|Left|2|
|Node graph|Compose fields (blend, grade,<br>threshold, thickness maps)|Tab beside Field, or<br>floating|2|
|Viewport|3D view, view-tier switcher,<br>section plane, overlays|Centre|1 (basic),<br>2|
|Inspector: Lattice|Domain shape and size, repetition,<br>symmetry|Right|2|
|Inspector: Fit and<br>Quality|Tolerance, degree, error heatmap<br>legend, per-patch statistics,<br>warnings|Right|2|
|Inspector: Metrics|Volume fraction, surface area,<br>thickness distribution, plugin<br>metrics|Right|2 and 3|
|Jobs|Queue, progress, device used,<br>cancel, retry|Bottom|2|
|Log and Console|Structured log with filters; later a<br>script console|Bottom|0 and 5|
|Plots|Error and thickness histograms,<br>sweep results|Bottom|2 and 6|
|Compute|Devices, policies, privacy lock,<br>benchmarks (Section 23)|Settings window|2 and 4|
|Plugin manager|Installed plugins, capability<br>approvals, logs|Settings window|3|
|Diagnostics|Adapter, limits, build info, copy to<br>clipboard|Help menu|0|



45 / 63 

## 28. Workspaces

A workspace is a saved layout plus a default viewport mode. Users can create their own; the built-ins are:

|Workspace|Purpose|Layout emphasis|
|---|---|---|
|**Design**|Shape the field and lattice|Field panel left, large viewport, Inspector right,<br>bottom dock hidden|
|**Analyze**|Check quality and metrics|Fitted view with error heatmap on, Fit and<br>Metrics tabs open, Plots visible|
|**Export**|Prepare the file|Export dialog docked right, B-rep view,<br>validation checklist|
|**Jobs**|Watch heavy or remote<br>work|Jobs and Log large, viewport small|
|**Plugins**|Develop or run plugins|Plugin panels and console in front|


Switching workspaces never loses state; it only rearranges panels. Switch with `Ctrl+1` to `Ctrl+5` .

**Model type is a project property, not a workspace.** A project is **Uniform**,
**Gradient** or **Heterogeneous** (D-012). The Design workspace shows a Model selector
and a Specimen panel; switching mode preserves compatible parameters and warns about
parameters that cannot be carried over. The node graph is an optional advanced view of
the same field, not the way to choose a mode.

## 29. Panel specifications

### 29.1 Viewport

- **View tiers:** Live, Mesh, Fitted, B-rep (switch with keys `1` to `4` ). The app shows the best tier available automatically and displays the badge; the user may pin a tier.

- **Navigation:** three presets (CAD-style, Blender-style, trackpad-friendly), chosen on first run and changeable in settings. Wheel or pinch zooms toward the cursor. Doubleclick on the surface frames that point. `F` frames the whole model.

- **Orientation:** a view-cube gizmo at the top right with click-to-snap views and a perspective or orthographic toggle.

- **Section plane:** a draggable plane along an axis with a cap shading mode, so users can see wall thickness inside the cell.

- **Overlays:** error heatmap (fit error per patch or per pixel), thickness map, patch outlines and control nets, cell boundary box, axes, and a measure tool.


- **Heads-up display** drawn with the egui overlay: tier badge, fit error bound, frame time, and a small “refining…” spinner when a better tier is on the way. Everything can be hidden with one key.

- **Picking:** click a patch to select it; the Inspector shows its control-point count, error, and boundary information.

- **Performance behaviour:** while dragging any control, render at reduced resolution (resolution scale between 0.5 and 1.0 chosen to hold the frame budget) and sharpen once idle.

### 29.2 Field panel

- **Preset gallery:** thumbnails of Gyroid, Schwarz P, Schwarz D, Neovius, and user presets; one click applies a preset and keeps current cell size and thickness.

- **Formula editor:** monospace text with syntax colouring, bracket matching, and **inline error underlines driven by the parser’s source spans** , with the message in a tooltip and in the Log. Autocomplete for functions and parameter names. A “simplify” button shows the optimised expression.

- **Parameters:** each named parameter appears as a slider with a numeric field, a unit, and a lock icon. Fields accept expressions (typing `10/3` works) and can be scrubbed by dragging the label.

- **Model type:** a Uniform / Gradient / Heterogeneous selector at the top of the Design workspace. It is a project property (D-012, repository D-007), not a workspace, and changing it warns about parameters that cannot be carried over.

- **Level and thickness:** the main controls sit at the top, always visible. **Target thickness** is the physical wall thickness in millimetres with a tolerance; the panel shows measured minimum, mean and maximum and a badge for **True uniform** or **Nominal field offset** (the P2-00 fallback). A caution explains non-uniformity when the fallback is active and warns when the target exceeds the local curvature limit.

- **Target relative density:** a first-class target in every mode with a tolerance and **Calibrate** action, plus a target-versus-achieved readout. An infeasible target shows the feasible range and does not pretend to succeed. Calibration reports the chosen driver (thickness or level) and the achieved thickness range.

- **Mode switch:** _Sheet_ (wall of thickness t) versus _Network solid_ (one side filled).

### 29.3 Node graph ( `egui-snarl` )

For composing fields: sources (presets, formulas), operators (add, blend, min, max, smooth blend), spatial maps (gradients along an axis, radial, image-based later), and outputs (field, thickness map). Rules: every node shows a tiny live preview of its output slice; invalid connections are refused with an explanation; the graph compiles to the same field AST as the formula editor, so both stay in sync, and there is a "show as formula" button. This panel is the first thing to cut if the schedule slips (Section 37).

### 29.3a Gradient editor

Shown in Gradient mode. A table of graded parameters (target thickness, level, target
density), each bound to a distribution: linear, radial, smoothstep or formula (using the
existing parser). Per-cell or per-region binding is explicit. Each row shows start/end
values and units, a small plot and a live viewport map; cell size is shown as constant in
v0.1. The panel validates units, ranges and gradient direction before a run.

### 29.3b Heterogeneous regions

Shown in Heterogeneous mode. A region grid over the specimen with a family and parameter
set per region, optional per-region target density and thickness, and a live interface
preview. The panel reports body count and expected patches, validates each region's fit
and orientation, and states that the STEP export is a compound/assembly (D-008), not a
single fused solid. Blended transitions are out of v0.1 scope.


### 29.4 Specimen inspector

Domain shape (box, cylinder, later imported shape), size per axis, surface family, cell
counts and distribution per axis, model type, target thickness and tolerance, target
density, fit tolerance, and a live count of cells and expected patches. A warning appears
when the estimated job size crosses a threshold, with a button to open Compute settings.
It reports whether the model is single-body instanced or a multi-body compound.

### 29.5 Fit and Quality inspector

Tolerance (relative to cell size and in millimetres), spline degree, resolution budget, and a **Run fit** button. After a run: achieved maximum error with a colour legend that matches the viewport heatmap, control-point count, patch count, worst-patch link (click to select), and a validation checklist (closed shell, orientation consistent, passes self-check, thickness within tolerance, density target achieved, every compound body valid). Warnings are specific and actionable ("3 patches missed tolerance; raise the budget or reduce thickness", "target thickness exceeds curvature limit; lower it or enable the nominal fallback").

### 29.6 Jobs panel

One row per job: stage, device used, progress bar, elapsed time, estimated remaining, and cancel or retry. Finished chunks show as ticks, so a resumed job visibly skips completed work. Completion of a job longer than about 10 seconds raises a toast and a Windows notification when the app is not focused.

### 29.7 Export dialog

```
+------------------ Export ---------------------------+
| Format:   STEP (B-spline solid / compound)  v      |
| Schema:   AP242  v     Units: mm  v                 |
| Scope:    ( ) One cell   (x) Full domain            |
| Instancing: [x] Share one cell definition           |
| STL tolerance: 0.01 mm  (chordal)                   |
| CSV:      [x] metrics  [x] validation  [x] params  |
| Thickness: True uniform  v   (fallback: nominal)    |
| Validate after export: [x] Rust topology check      |
|                        [ ] Open FreeCAD check       |
| [x] Save project archive (.tpms)                    |
| File: C:\\Projects\\lattice.step          [Browse]     |
|                          [Cancel]   [Export]        |
+-----------------------------------------------------+
```

Formats are STEP, STL, CSV and the `.tpms` project archive. STEP writes a solid for a
uniform specimen or a compound/assembly for gradient and heterogeneous specimens. STL is
tessellated from the validated B-rep at the stated chordal tolerance, in millimetres, and
must be watertight per shell; the preview mesh is never silently exported. CSV records are
versioned and deterministic. The dialog refuses to export a tier that is not a validated
B-rep or a STL tessellated from it; if a preview mesh is shown anywhere as an option it
must carry a clear "not for export" label. The summary afterwards reports size, validity,
achieved error, thickness/density result and time.

### 29.8 Project and autosave

Save, Save As and Open use the versioned `.tpms` format (Section 41). Autosave writes a
recovery file at a user-set interval; after a crash, the app offers the newest recovery
file and labels its project and mode. A newer-version file opens read-only with a clear
message. Recent projects show mode, specimen summary and last-saved time; missing or
invalid files are reported without discarding the current project.

## 30. Interaction design 

**Undo and redo:** every state change is a command object on a history stack, with transactions for drags (one undo step per drag, not per frame) and for multi-field edits. History persists with the project and is visible in a History list. Undo never cancels running jobs silently; it marks their results stale and offers a refit. 

#### **Keyboard shortcuts (defaults, all rebindable):** 

|Action|Shortcut|
|---|---|
|Command palette|`Ctrl+K`|
|Undo, redo|`Ctrl+Z`,<br>`Ctrl+Shift+Z`(also<br>`Ctrl+Y`)|
|New, open, save, save as|`Ctrl+N`,<br>`Ctrl+O`,<br>`Ctrl+S`,<br>`Ctrl+Shift+S`|
|Export|`Ctrl+E`|
|Run or refine fit|`Ctrl+R`|
|Cancel job, close dialog|`Esc`|
|Frame all, frame selection|`F`,<br>`Shift+F`|
|View tier 1 to 4|`1`,<br>`2`,<br>`3`,<br>`4`|
|Toggle section plane, heatmap|`X`,<br>`H`|
|Switch workspace|`Ctrl+1`to<br>`Ctrl+5`|
|Settings, help|`Ctrl+,`,<br>`F1`|



**Command palette:** fuzzy search across every command, preset, setting, and plugin action, showing shortcuts, available at all times. It is the safety net that keeps the menus small. 

**Other conventions:** numeric fields support scrubbing, arrow-key stepping (with `Shift` for coarse and `Alt` for fine), and unit suffixes ( `5mm` , `0.2in` ); right-click context menus on viewport objects and panel headers; drag and drop of `.tpms` and STEP files onto the window; every destructive action has an undo rather than a confirmation, except overwriting files. 

49 / 63 

## 31. Visual design system 

Define these as code (a single `theme` module in the UI kit crate) before any panel is built, so the look stays consistent. 

- **Colour roles, not colours:** background, surface, surface-raised, border, text-primary, text-secondary, accent, success, warning, danger, focus. Two complete sets (light and dark) that follow the system setting, with a manual override. Accent colour used sparingly, for the primary action and selection. 

- **Contrast:** text at least 4.5:1 against its background and key UI boundaries at least 3:1, checked by an automated test over the token pairs. 

- **Typography:** one bundled UI sans-serif and one monospace for formulas and logs, both under licenses compatible with redistribution (check each font’s license and add it to `NOTICE` ). A fixed scale (for example 11, 12, 13, 15, 18, and 24 px at 100 percent) with tabular figures for numbers so columns align. 

- **Spacing and shape:** a 4 px base grid (4, 8, 12, 16, 24, 32), consistent corner radii (for example 4 px for controls and 8 px for cards and popups), and thin 1 px borders over heavy shadows. 

- **Icons:** one consistent open-source icon set exported as SVG (check the license, for example MIT or ISC sets, and keep attribution in `NOTICE` ), rendered at 16 and 20 px, always paired with tooltips. 

- **Motion:** short transitions (120 to 200 ms, ease-out) for panel changes and tier crossfades; no motion that blocks input; a “reduce motion” setting that follows the OS preference. 

- **Viewport look:** a calm neutral gradient background, a matcap or soft three-light material for the surface so form reads clearly, subtle ground grid, and a **perceptually uniform, colour-blind-safe colour map** for error and thickness heatmaps (a viridisstyle map), with a legend always visible when a heatmap is on. 

- **Density modes:** Comfortable and Compact, which change padding and row heights but not font sizes. 

## 32. Accessibility, localisation, and display 

- **Keyboard:** every control reachable and operable by keyboard, a visible focus ring, logical tab order, and no keyboard traps in docks or dialogs. 

50 / 63 

- **Screen readers:** egui has an AccessKit integration through eframe, but its coverage is limited, especially for custom widgets and the 3D viewport. Enable it, test with Windows Narrator, document known gaps honestly, and give the viewport a text alternative (a summary panel of the model’s key numbers). 

- **Scaling:** UI scale from 75 to 200 percent independent of OS DPI, crisp on per-monitorv2 setups, tested at 100, 150, and 200 percent and when moving between monitors. 

- **Colour:** never use colour alone to convey meaning (add icons or text to status chips and heatmap legends); verify with a colour-blindness simulator. 

- **Localisation:** externalise every user-visible string from the first panel (the `fluent` crate is a good fit), keep numbers and units locale-aware, and ship English first. Do not concatenate sentences from fragments. Right-to-left layouts are out of scope initially. 

- **Units:** millimetres by default, with inches and micrometres selectable per project; the unit is always shown next to a value. 

## 33. States, feedback, and first-run experience 

- **Empty states** teach: an empty project shows the preset gallery and a one-line explanation of each workflow, not a blank viewport. 

- **Loading and progress:** determinate progress when the total is known (patches done of total), a spinner with elapsed time otherwise, never a frozen window. 

- **Errors** appear next to their cause (formula errors under the editor, fit warnings in the Inspector) and are also written to the Log. A toast is for events the user did not just trigger. Error text says what happened, why, and what to try. 

- **Autosave and recovery:** autosave to a recovery file every 30 to 60 seconds; after a crash, offer to restore on next launch and attach the minidump location to the crash dialog. 

- **First run:** pick a theme and a navigation style, then a three-step guided tour (change a preset, drag a slider, run a fit and export), plus a sample-project gallery with a documented example for each preset. 

- **Help:** tooltips with the reason, not just the name, for every technical term (“Thickness: half-width of the wall in field units, not millimetres”); a link from each panel to its manual page. 

51 / 63 

## 34. Plugin UI 

Plugins describe panels declaratively (a JSON schema or WIT record) and the host renders them with the same widgets as the core app, so plugin panels look native and cannot break the layout or the theme. 

|Widget|Notes|
|---|---|
|Label, heading, separator, markdown text|Read-only text with limited formatting|
|Number, slider, checkbox, dropdown, text<br>field|Bound to named plugin parameters, with units<br>and ranges|
|Button|Triggers a named plugin action|
|Table|Columns, rows, optional sort|
|Plot|Line, scatter, bar from provided data (rendered<br>by<br>`egui_plot`)|
|Progress and status|Determinate or indeterminate|
|File picker|Goes through the host dialog, subject to the<br>plugin’s approved filesystem scope|
|Viewport overlay request|Colour a field or draw simple primitives, rate-<br>limited by the host|



A plugin panel that errors or times out shows an inline error state with a restart button; it never freezes the host UI. Every plugin panel carries a small badge showing its name and the capabilities it holds. 

## 35. UI architecture in egui

- **State management:** one `AppState` owned by the UI thread, mutated only through commands (which gives undo and redo for free). The engine sends events over channels; the UI drains them at the start of each frame. No computation, file I/O, or blocking lock on the UI thread.

- **Repaint policy:** repaint on input or when an engine event arrives, not continuously, to save power; run continuously only while an animation or live preview is active.


- **UI kit crate (** **`tpms-ui-kit` ):** the theme module plus custom widgets (scrubbable number field, labelled slider with unit, section header with collapse, status chip, heatmap legend, tier badge, toast host). Application panels use only these widgets, so a visual change happens in one place.

- **Viewport:** an `egui_wgpu` paint callback that records into the shared device (Section 22); input handling is a small state machine mapping the chosen navigation preset to camera operations.

- **Layout persistence:** the dock state and workspaces serialise with `serde` into the settings file, with a version number and a reset-to-default command.

- **Testing:** unit tests for command and undo logic; screenshot (snapshot) tests of key panels in light and dark themes at two scales using egui’s testing support (verify the current crate, for example `egui_kittest` ); a contrast test over all token pairs; and a scripted "golden path" smoke test (open, choose mode, set specimen, target thickness and relative density, preview, fit, export STEP/STL/CSV, save and reopen the `.tpms` project) run in the sandbox lifecycle test.

## 36. Hi-fi mock-ups before building 

Before building the Phase 2 UI, produce high-fidelity mock-ups of the main window (light and dark), the Field panel with an error state, the Fit and Quality inspector after a run, the Jobs panel with a remote job, the Compute settings window, and the Export dialog. Use an open-source design tool (Penpot is one option; check its current license) or paper plus screenshots from egui prototypes. Keep the exported mock-ups in `docs/design/` and update them when the design changes. Mock-ups are cheap to change; coded panels are not. 

## 37. UI task breakdown

|ID|Task|Days|Depends<br>on|Phase|
|---|---|---|---|---|
|U-01|Design tokens and theme module (light, dark,<br>contrast test)|2|P0-13|2|
|U-02|UI kit widgets: scrub field, unit slider, section<br>header, status chip, tier badge, legend|5|U-01|2|
|U-03|Command objects, history stack, undo and redo<br>transactions|4|P0-11|2|


|ID|Task|Days|Depends<br>on|Phase|
|---|---|---|---|---|
|U-<br>04|Dock workspaces, presets, persistence, reset|3|P0-12|2|
|U-05|Viewport shell: navigation presets, view cube,<br>picking, section plane|6|P1-26|2|
|U-06|Formula editor with error spans, highlighting,<br>autocomplete, preset gallery|6|P1-03|2|
|U-07|Parameter panel with expression fields and<br>scrubbing|3|U-02|2|
|U-08|Node graph editor (<br>`egui-snarl`) with live slice<br>previews|8|U-06|2|
|U-09|Lattice and domain inspector|3|U-02|2|
|U-10|Fit and Quality inspector with heatmap legend<br>and statistics|4|P1-15|2|
|U-11|Jobs panel, toasts, Windows notifications|4|C-01|2|
|U-12|Export dialog and post-export summary|3|P1-25|2|
|U-13|Command palette and shortcut system with<br>rebinding|4|U-03|2|
|U-14|First-run flow, sample gallery, tooltips|4|U-06|2|
|U-15|Accessibility pass: AccessKit, keyboard audit,<br>contrast and colour-blind checks|4|U-02|2|
|U-16|Localisation infrastructure (<br>`fluent`), string<br>extraction|2|U-02|2|
|U-17|Plugin manager and declarative panel renderer|8|Phase 3|3|
|U-18|Hi-fi mock-ups (Section 36)|6|none|before<br>2|
|U-19|Three usability test rounds covering all three modes, export and project reopen|6|U-12|2|
|U-20|Screenshot tests for light and dark themes at two<br>scales|3|U-02|2|
|U-21|Model mode selector and Specimen panel: domain, cells, family, fit tolerance|4|U-09|2|
|U-22|Gradient distribution editor: parameter table, plots, live map|5|U-21|2|
|U-23|Heterogeneous region editor: region grid, per-region family and parameters, interface preview|6|U-21|2|
|U-24|Target density and calibration controls with target/achieved readout|3|U-21|2|
|U-25|Thickness tolerance, true/nominal badge and curvature warnings|3|U-21, P2-00|2|
|U-26|STL and CSV export options, tier warning and result summary|3|U-12|2|
|U-27|Project save, load, autosave and crash-recovery UI|4|P2-06, U-03|2|


These total about 116 developer-days: the original 88 plus 28 for the product-scope UI tasks. The Phase 2 provisional estimate in Section 3 is 140 to 160 days, to be re-baselined after P2-00; that figure covers the engine, backends, lattice assembly, exports and projects as well. If time is short, cut optional items in this order: node graph (U-08), localisation (U-16), shortcut rebinding (the rebinding half of U-13), then the third usability round. **Do not cut U-21 to U-27**: they carry the purpose-level acceptance gates for the three modes, target density/thickness, exports and project archive. Recheck the total when you write the Phase 2 task table.

## 38. Usability validation

- **Rounds:** test with five people per round: after the mock-ups (before U-04), after the Phase 2 beta, and before v0.1. Mix an experienced CAD user, a researcher, and a newcomer.

- **Tasks:** the seven workflows in Section 26, run without help, thinking aloud. The later rounds cover all three modelling modes, export and project reopen.

- **Metrics to record:** time to first model, time to first valid export, number of errors and wrong clicks, whether the person noticed the tier badge and the error bound, and a short satisfaction rating.

- **Targets for v0.1:** four of five participants complete workflows 1 to 3 without help; every participant completes at least one of the gradient or heterogeneous workflows (6 or 7) with at most one hint; first export within 10 minutes for a newcomer; every participant can say whether the geometry on screen is exportable.

- **Feedback loop:** record findings as labelled issues ( `ux` ), review them at the end of each round, and decide fixes against the principles in Section 25.

## 39. Open UI decisions

|ID|Question|How to decide|Decide by|
|---|---|---|---|
|D-017|Default navigation scheme|First-run choice plus test data from round one|Mock-up round|
|D-018|Formula-first or node-graph-first as the main way to build fields|Observe which route testers use for workflow 2|After round two|
|D-019|Icon set|License check, coverage of needed icons, visual fit at 16 px|Before U-02|
|D-020|UI font pair|License, hinting quality on Windows at small sizes, tabular figures|Before U-01|
|D-021|Accent colour and brand direction|Contrast tests in both themes, colour-blind check|Mock-up round|
|D-022|Floating panels inside the window only, or true multi-window support|Check what `egui_dock` and eframe windowing support reliably on Windows|Before U-04|

These IDs continue from Section 5, where D-011 to D-016 are decided product-scope decisions.

_Write a task-level breakdown for each of these (like Parts 3 and 4) when the previous phase is about 70 percent complete._

## 40. Phase 3: the plugin platform (v0.2) 

1. **Freeze** **`tpms-proto` v1.** Define versioned types: scalar grids, meshes, B-spline patch sets, result fields, job descriptions. Use protobuf for RPC and `postcard` for internal messages; pass blocks over 1 MB through memory-mapped files. 

2. **Write the plugin manifest spec** ( `plugin.toml` ): id, version, `api_version` , kind, entry point, and requested capabilities (filesystem scope, network hosts, GPU, memory and CPU limits). 

3. **Process-plugin host:** launch the plugin executable, connect over a named pipe or localhost gRPC, handshake on `api_version` , enforce timeouts, and kill on cancel. Use Windows job objects to cap memory and CPU. 

4. **Extension points:** define one trait and one proto service per kind: `FieldProvider` , `Evaluator` , `Solver` , `ComputeProvider` , `Importer` , `Exporter` , and declarative `Panel` . 

5. **Declarative panels:** plugins describe UI as JSON (sliders, dropdowns, tables, plots); the host renders it with egui. Plugins never touch host UI types. 

6. **Plugin manager UI:** install from a folder or a registry index, show requested capabilities, require user approval, enable and disable, show logs. 

7. **SDK and templates:** publish `tpms-plugin-sdk` (Rust) plus a `cargo generate` template and a Python example. Provide a conformance test kit. 

56 / 63 

8. **Reference plugins:** (a) a metrics plugin (volume fraction, surface area, wall thickness), and (b) a solver wrapper around an external tool run as a separate process. 

**Checkpoint:** someone outside the core team builds and installs a plugin using only the docs. 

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

## 42. Phase 4: remote compute (v0.3) 

1. **`tpms-worker` :** a static binary and a Docker image that runs the same pipeline behind the `ComputeBackend` protocol. Workers dial out to a relay or to the client, which avoids NAT and open-port problems. 

2. **Protocol:** `tonic` gRPC with `zstd` compression, over QUIC or WebSocket. Send field ASTs and parameters out; receive control-point arrays back (kilobytes, not meshes). 

3. **Provider adapters** as separate processes or plugins: SSH ( `russh` ), Docker ( `bollard` ), Kubernetes ( `kube` ), cloud GPU rental APIs ( `reqwest` ), and bring-yourown-server. Treat Colab and Kaggle as a community adapter only, because of session limits and terms of service. 

4. **Reliability:** idempotent, content-addressed jobs; chunk-level retry; heartbeat and reconnect; resume without recomputing finished chunks. 

5. **Security:** mutual TLS or token auth, no inbound ports on the user's machine, and an explicit consent prompt before any data leaves it. 

6. **UI:** a provider manager (add, test, benchmark, set priority), per-job placement (local, remote, auto), and cost and time estimates where the provider reports them. 

**Checkpoint:** kill a worker mid-job; the job resumes elsewhere and only unfinished chunks are recomputed. 

## 43. Phase 5: WASM and scripting (v0.4) 

1. Embed `wasmtime` with the Component Model. Write WIT interfaces for field presets, evaluators, and post-processors. 

2. Enforce capabilities: a plugin that tries to read an undeclared path or open an undeclared host must fail. Write tests that prove it. 

3. Embed Rhai for user scripting: parameter sweeps, batch export, and custom field formulas. Expose a small, documented host API. 

4. Add hot reload and log streaming for plugin authors. 

## 44. Phase 6: simulation depth (v0.5 and beyond) 

1. **Homogenization:** compute effective stiffness and conductivity of a unit cell (periodic boundary conditions) as a solver plugin. 

60 / 63 

2. **FEA and thermal/flow wrappers** for external open-source solvers, always as separate processes. Do not link GPL code into the Apache-2.0 core, and review redistribution terms before bundling any solver in the installer. 

3. **Results visualisation:** scalar and vector field overlays, sections, and probes in the viewport. 

4. **Parameter sweeps and optimisation loops** driven from Rhai or a plugin. 

5. **Benchmarks:** reproduce published reference values for a known TPMS (for example effective modulus versus relative density) and publish the comparison. 

6. **Optional:** ARM64 build, and the `kernel-occt` feature for arbitrary trimming and booleans (dynamically linked because of its LGPL license). 

# Part 8: Testing, Release, and Reference 

_Practices that apply to every phase, plus the glossary._ 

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

61 / 63 

## 46. Quality gates and release checklist 

**Every pull request:** format, clippy with warnings denied, unit and property tests, `cargo deny` , SPDX headers, dependency-direction test, docs build, and one reviewer. 

**Every nightly:** full test suite, CPU-versus-GPU conformance on a real GPU, benchmarks against baseline, fuzzing for a fixed time, and the FreeCAD validation job. 

#### **Every release:** 

1. Update the version, changelog, and `NOTICE` ; regenerate `THIRD-PARTYLICENSES.html` and the SBOM. 

2. Run the full nightly suite on the release commit. 

3. Update the interop matrix with results from the actual release artifacts. 

4. Build with `cargo xtask dist` in CI from the tag (never from a developer machine), then sign. 

5. Run the sandbox lifecycle test: fresh install, upgrade from the previous release, uninstall. 

6. Publish a release candidate and let it soak for about three days before the final tag. 

7. Publish release notes (including known issues and plugin API changes), the winget manifest update, and the update feed. 

8. **Hotfix path:** branch from the release tag, minimal fix, same checks, patch version bump. 

## 47. Glossary 

- **TPMS:** triply periodic minimal surface, a surface that repeats in three directions and has zero mean curvature (gyroid, Schwarz P and D, Neovius). 

- **Level set:** the set of points where a field equals a constant, `f(x, y, z) = c` . 

- **Sheet versus network TPMS:** a sheet is the thin wall `abs(f - c) <= t` around the surface; a network solid fills one side, `f <= c` . 

- **B-spline surface:** a piecewise polynomial surface defined by a grid of control points and two knot vectors. 

- **Knot vector and multiplicity:** the parameter values where polynomial pieces join; repeating a knot lowers the smoothness there. 

- **Coons patch:** a surface built by blending four boundary curves. 

- **Section curve:** the intersection of the surface with a plane. 

62 / 63 

- **B-rep:** boundary representation, a solid described by its faces, edges, and vertices. **STEP (ISO 10303):** the standard CAD exchange format; AP214 and AP242 are application protocols. 

- **ADR:** architecture decision record, a short document explaining one design decision. **Content-addressed cache:** results stored under a hash of their inputs, so identical work is never repeated. 

- **WARP:** Windows software GPU rasterizer used as a fallback. 

- **WIT:** the interface definition language of the WebAssembly Component Model. 

63 / 63 

