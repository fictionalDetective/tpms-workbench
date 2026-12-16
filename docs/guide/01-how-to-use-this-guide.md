## 1. How to use this guide

The guide is ordered so that every step ends with something you can run and check. Do not skip ahead: the order is designed to prove the delivery chain first (Phase 0), then retire the biggest technical risk (geometry correctness, Phase 1) before plugins and remote compute.

**How the guide is organised.** Read Part 1 first, then work through Parts 2 to 4 in order. Read Parts 5 to 7 as you reach those phases; Part 8 applies throughout. Section numbers run continuously from start to finish, and cross-references use them.

|Part|Covers|Read it|
|---|---|---|
|1 Orientation and Plan|How to use the guide, first ten<br>days, effort and calendar, risks,<br>open decisions, task-table<br>conventions|First, and again at every<br>phase boundary|
|2 Project Setup and<br>Working Agreements|Tools, Rust version policy,<br>repository and license,<br>workspace, CI, team process|Before writing feature<br>code|
|3 Phase 0|Empty app, installer, release<br>pipeline|While building the shell|
|4 Phase 1|The geometry spike: field, trace,<br>fit, B-rep, STEP|Before and during the<br>spike|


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
