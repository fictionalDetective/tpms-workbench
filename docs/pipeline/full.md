# TPMS Workbench: Hybrid Development Pipeline with Claude Code 

_Companion to “TPMS Workbench: Step-by-Step Development Guide” (the guide). The guide defines_ **_what_** _to build and in_ **_what order_** _; this document defines_ **_how you and Claude Code build it together_** _, with every configuration file written out in full. Claude Code file locations and frontmatter fields were checked against the official docs (code.claude.com/docs/en/claude-directory) in December 2026. Hook and permission syntax, plus every crate or tool named, should be re-verified against current docs the first time you use them._ 

## 1. Purpose and operating principles 

**Precedence rule.** The guide always wins. If this document and the guide disagree, follow the guide and fix this document. Claude Code is told this in `CLAUDE.md` (Part B). 

The seven requirements you set map to concrete mechanisms: 

|#|Your requirement|Mechanism|Defined in|
|---|---|---|---|
|1|One file, segment, or part at a<br>time|Task-ID scoping, the<br>`/task`skill,<br>one session per task, one guide<br>section loaded at a time|Sections 5,<br>10, 13|
|2|Same results on my machine as<br>Claude shows|Claude Code runs commands on<br>_your_machine; pinned toolchain;<br>locked dependencies;<br>deterministic numeric tier;<br>environment block in every<br>report|Section 2,<br>Part C|
|3|Cheap error handling with<br>explanation|`cargo xtask report`, the<br>`/fix`<br>skill with a fixed answer format|Sections 6,<br>13, 15|
|4|Best programming practices|Path-scoped rules, lint<br>configuration,<br>`reviewer`<br>subagent, definition of done|Parts B and<br>C|
|5|Strictly follow the guide|Scope rule, guide split into per-<br>section files, ask-before-<br>deviating rule|Sections 4, 9|



1 / 59 

|#|Your requirement|Mechanism|Defined in|
|---|---|---|---|
|6|Fast, accurate B-spline<br>algorithms chosen before coding|Algorithm dossier gate and the<br>`/algo`skill|Part D|
|7|Maximum performance on any<br>hardware|Hardware profile detection,<br>performance plan, low-end and<br>high-end simulation, benchmarks|Part E|



**Purpose traceability.** `docs/purpose.md` is the v0.1 product contract. It maps each stated capability - Uniform, Gradient and Heterogeneous modelling; specimen parameters; target relative density; true uniform thickness; preview; inspection and validation; STEP, STL, CSV and `.tpms` export - to guide sections, planned tasks and acceptance evidence. At every phase gate, walk that matrix. A green build with no end-to-end evidence for a listed capability is not a pass. Task IDs in the matrix are provisional until the Phase 2 task table is written from it after P2-00.

## 2. Why the results will match: the reproducibility contract 

The mismatch you want to avoid usually comes from running code in one place (a chat sandbox) and trusting it in another (your PC). **Claude Code removes the problem at the root: it runs builds, tests, and benchmarks on your machine, in your repository, with your toolchain.** The chat window of claude.ai has its own Linux sandbox without your Rust toolchain, GPU, or Windows, so never accept results produced there for this project. 

**Where Claude Code runs matters.** A normal local session runs on your machine, which is what this contract needs. Claude Code sessions that run in the cloud or on a remote machine use their own Linux environment, so their build and test results are not evidence for your Windows build; use them only for work that needs no compilation, such as drafting documents. Code produced in the chat window is unverified until it has passed `cargo xtask check` on your machine through a local Claude Code session. 

The contract (each item is enforced by a file in this document): 

|#|Rule|How it is enforced|
|---|---|---|
|C1|Exact compiler version|`rust-toolchain.toml`pins a version, not<br>“stable”|
|C2|Exact dependency versions|`Cargo.lock`committed; every gate uses<br>`--locked`|
|C3|No machine-specific compiler flags in<br>default builds|No<br>`target-cpu=native`in committed<br>config; runtime CPU feature detection<br>instead (Part E)|
|C4|Deterministic numeric tier|CPU f64 results used for geometry and<br>export never depend on thread count,<br>SIMD width, or FMA; tests assert it|



2 / 59 

|#|Rule|How it is enforced|
|---|---|---|
|C5|Seeded randomness only|Rule in<br>`numerics.md`; property tests<br>print their seed on failure|
|C6|Every report starts with an environment<br>block|`cargo xtask env`prints compiler, OS,<br>CPU, threads, RAM, GPU, commit, lockfile<br>hash|
|C7|Evidence, not assertion|Claude must show the gate summary<br>lines; you re-run<br>`cargo xtask check`<br>before merging (about a minute)|



**Two numeric tiers.** _Deterministic tier:_ scalar or non-fused SIMD f64, fixed reduction order. Used for fitting, B-rep assembly, and STEP export, so the exported bytes are identical on a low-end laptop and a workstation. _Fast tier:_ FMA, wider SIMD, GPU f32. Used for previews and sampling. Results agree with the deterministic tier within the stated tolerance, not bit for bit (this is decision D-011 in the guide). 

## 3. Roles: how you and Claude Code work simultaneously 

|You own|Claude Code owns|
|---|---|
|Decisions in the decision log (D-001 and so<br>on) and ADR approval|Implementing exactly one guide task per<br>session|
|Anything needing your hardware or a GUI:<br>GPU checks, Windows Sandbox runs,<br>FreeCAD and commercial CAD imports,<br>installer tests, visual review of renders|Tests (unit, property, golden) written with<br>the code|
|Accounts and secrets: GitHub repo, code<br>signing, release publishing|Running the gate (<br>`cargo xtask check`) and<br>fixing what it reports|
|Adding dependencies and changing the<br>guide|Documentation comments, ADR drafts,<br>changelog lines|
|Final review of each diff and the merge|Diagnosing pasted errors with a root cause<br>and a verified fix|



3 / 59 

**Two lanes, one repository.** Claude Code works on a branch named after the task ( `task/P1-06-newton-projection` ) in your main working copy, one session at a time. You work on human-only tasks in a _separate_ clone or `git worktree` so you never edit the same files at the same moment. Sync points are merges to `main` and the one-line entries in `docs/PROGRESS.md` . 

#### **Lane plan for Phase 0 (guide Section 15):** 

|Claude Code lane|Your lane|
|---|---|
|P0-03 config files, P0-04<br>`deny.toml`, P0-06<br>workspace, P0-07 xtask, P0-08 CI workflow,<br>P0-09 SPDX check, P0-10 dependency-<br>direction test|P0-01 tool installation, P0-02 create the<br>GitHub repo (Claude drafts the legal file<br>contents), P0-05 ADR review|
|P0-11 to P0-13 egui shell, docking, theme<br>tokens|Check window, DPI, and themes visually on<br>your monitors|
|P0-14 manifest and icon, P0-15 static CRT, P0-<br>16 adapter selection, P0-17 diagnostics, P0-18<br>logging, P0-19 settings|Test the no-GPU path (VM) and confirm the<br>diagnostics output|
|P0-20 WiX source, P0-21<br>`xtask dist`, P0-22<br>and P0-23 sandbox scripts (written, not run)|Run the sandbox and upgrade tests, paste<br>results; decide code-signing provider (D-<br>008)|
|**ane plan for Phase 1 (guide Section 18):**<br>P0-24 docs skeleton|Enable GitHub Pages|
|Claude Code lane|Your lane|
|P1-01 to P1-06 field crate and Newton<br>projection, P1-11 to P1-16 B-spline and fitting,<br>P1-19 to P1-21 STEP writer and snapshots, P1-<br>25 CLI, P1-27 benchmarks|D-003 (custom versus existing B-spline<br>crate): read the evidence Claude produces,<br>decide|
|P1-00 layout experiment code and plots|P1-00: judge the plots, make decision D-001<br>(the single most important call in Phase 1)|
|P1-07 to P1-10 section tracing and layout<br>(with plots saved to<br>`target/plots/`)|Review the plots for folds, gaps, and bad<br>quads|



#### **Lane plan for Phase 1 (guide Section 18):** 

4 / 59 

|Claude Code lane|Your lane|
|---|---|
|P1-22 FreeCAD validation script, P1-23<br>volume check|Install FreeCAD, run the script, P1-24<br>commercial CAD import matrix|
|P1-26 raymarch preview shader|Confirm it looks right on your GPU and<br>report frame times|



#### **Lane plan for Phase 2 (guide Section 19; provisional until the task table is written from** **`docs/purpose.md`** **after P2-00):**

|Claude Code lane|Your lane|
|---|---|
|P2-00 uniform-thickness spike code, comparison plots, report and decision draft|Approve the written criteria before the run; judge thickness error, self-intersection, closure and STEP/STL validity; choose the construction or recorded fallback and update D-011|
|Specimen model, mode selector, cell distribution, target density calibration and density/thickness reporting|Check target-versus-achieved density and measured thickness on sample specimens; confirm infeasible targets show a range|
|Gradient maps (linear, radial, smoothstep, formula) and per-cell/region evaluation|Review distribution plots and viewport maps; confirm thickness, level and density binding; check cell size stays constant in v0.1|
|Heterogeneous regions, per-region family parameters, multi-body STEP compound and interface validation|Assign representative regions; import the compound into FreeCAD; check body count, interfaces and validation messages|
|STEP/STL/CSV/project export and UI tasks U-21 to U-27|Run the golden path in all three modes and reopen saved projects; review STL watertightness, CSV columns and usability|

Phases 3 to 6 get their lane plans when their task tables are written (guide Section 3, Sections 40 to 44).

## 4. Staging the development environment 

Stage the environment in five steps, each with an exit check. Do not start the next stage until the check passes. 

Stage S0: machine and tools (about half a day) 

1. Install the toolchain exactly as in guide Section 7 (MSVC build tools, Rust through `rustup` , Git, cargo tools, WiX, FreeCAD, RenderDoc). 

2. Develop on **native Windows** , not WSL2: your target is Windows, DX12 GPU access, and the installer, and results should come from the same environment your users run. Install Git for Windows (Claude Code’s shell tool on Windows depends on it; confirm in the current Claude Code setup docs). 

3. Install Claude Code from the official instructions (docs.claude.com, Claude Code overview) and sign in with your Claude subscription account. **Make sure the** **`ANTHROPIC_API_KEY` environment variable is not set** , otherwise usage is billed to the 

API instead of your subscription. 

4. Do not configure any MCP servers for this project. Each one adds tool definitions to every request, which costs tokens, and nothing in the guide needs one. 

**Exit check:** `rustc --version` , `cargo --version` , and `claude --version` all run in a fresh terminal, and `claude` opens a session in an empty folder. 

### Stage S1: repository skeleton and Claude configuration 

Create the repository (guide P0-02), then add the files from **Part B** of this document in one commit ( `chore: add Claude Code configuration` ). These are: `CLAUDE.md` , `.claude/settings.json` , `.claude/rules/*.md` , `.claude/skills/*/SKILL.md` , 

5 / 59 

`.claude/agents/*.md` , `.gitignore` additions, and the toolchain and lint files from **Part C** . 

**Exit check:** start `claude` in the repo, run `/memory` , and confirm `CLAUDE.md` is listed; run `/hooks` (it should be empty until the formatting hook is added after P0-06, Section 11), and run /permissions to confirm the allow, ask, and deny lists loaded; type `/` and confirm `task` , `fix` , `algo` , `review` , and `wrapup` appear. 

### Stage S2: the guide inside the repository 

Claude Code cannot read your Claude Doc, and loading the whole guide (tens of thousands of words) into every session would waste most of your token budget. So: 

1. In the guide’s document menu, export it as Markdown and save it as `docs/guide/full.md` (this file is _not_ read by sessions; it is the source for splitting). 

2. Ask Claude Code once: _“Split docs/guide/full.md into one file per H2 section, named NN-slug.md using the section number, keep heading text unchanged, then create docs/guide/INDEX.md from the template in docs/guide/INDEX.template.md.”_ The index template is in Section 9 of this document. 

3. Commit. From now on a session reads `INDEX.md` (one screen) and then only the single section file a task needs. 

**Exit check:** `docs/guide/` contains 47 numbered files plus `INDEX.md` , and section 18 (Phase 1 in detail) opens as its own file. 

### Stage S3: the verification harness (first two coding tasks) 

Before any feature work, have Claude Code implement guide tasks **P0-06 (workspace) and P0-07 (xtask)** with the output contract in Section 15. Everything later depends on one reliable command, `cargo xtask check` , that gives short, consistent output. This is also what keeps error tokens low. 

**Exit check:** `cargo xtask check` prints one PASS line per stage on a clean tree; a deliberate clippy warning makes it print FAIL with the first 40 lines of the problem and a path to the full log; `cargo xtask env` prints the environment block. 

### Stage S4: operating mode 

From here every unit of work follows the loop in Section 5. At every phase boundary run the phase-gate routine in Section 7. 

6 / 59 

## 5. The per-task loop (session protocol) 

One task, one branch, one session, one commit series. The loop is built so that Claude’s context stays small and your review stays quick. 

|Step|Who|Action|Token note|
|---|---|---|---|
|1|You|`git switch -c task/P1-06-newton-`<br>`projection`; open a fresh Claude<br>Code session (<br>`/clear`if reusing)|A fresh context is the biggest<br>saving|
|2|You|Type<br>`/task P1-06`|The skill loads only the guide<br>section for that task|
|3|Claude|Reads<br>`docs/PROGRESS.md`tail,<br>`INDEX.md`, the one section file, and<br>the files it will touch. Replies with a<br>**plan of at most 10 lines**: files, public<br>API, tests, algorithm dossier needed<br>(yes or no), risks|No code yet|
|4|You|Reply<br>`go`, or correct the plan in one<br>line|Cheapest place to catch a wrong<br>turn|
|5|Claude|If a B-spline or numeric algorithm is<br>involved, runs the<br>`/algo`gate first<br>(Part D). Then writes tests first, then<br>the code||
|6|Claude|Runs<br>`cargo xtask check`after each<br>meaningful edit; fixes failures itself,<br>using the<br>`/fix`format internally|Gate output is compact by<br>design|
|7|Claude|Self-review against the definition of<br>done, then reports: files changed,<br>gate summary lines, anything<br>deferred, any deviation from the guide<br>(should be none)|Short, evidence-based|
|8|You|Re-run<br>`cargo xtask check`yourself,<br>skim the diff, run the app or check<br>anything human-only|Condition C7|



7 / 59 

|Step|Who|Action|Token note|
|---|---|---|---|
|9|You|`/wrapup`(Claude commits, appends||
|||one line to<br>`docs/PROGRESS.md`) and<br>merge||
|10|You|`/clear`before the next task|Never carry one task’s context<br>into the next|



**Definition of done (identical to the guide, Section 6):** merged through a reviewed change, gate green, at least one automated test for the new behaviour, public items documented, user-visible change noted in the changelog, design decision recorded. If the task delivers a user-visible purpose capability from `docs/purpose.md`, an end-to-end workflow test covers its configure, preview, validate and export path, or the reason it cannot yet be automated is recorded.

**If a session goes wrong:** do not argue for many turns. Run `/clear` , switch back to the last green commit ( `git restore .` or `git switch` ), and restart the task with a tighter instruction. A fresh start costs less than a long corrective thread. 

**Segmenting large tasks (one file or segment at a time).** A task is split into segments when it is estimated at more than 2 ideal days, touches more than 3 files, or mixes concerns. A segment is one file or one cohesive group (for example `curve.rs` with its tests). The plan in step 3 lists the segments as S1 to Sn with file names; Claude then does **one segment per** **`go`** : tests, code, gate, a four-line summary, and stop. You review and say `next` . Commit per segment ( `feat(fit): curve solver (P1-12 S2/4)` ); run `/wrapup` once at the end of the task, or after each segment if you prefer. A segment must leave the gate green, so later segments never build on broken code. 

## 6. Error handling protocol (minimum tokens, maximum understanding) 

There are two channels, and they cost very different amounts. 

**Channel 1: errors Claude hits itself.** While running `cargo xtask check` , Claude sees failures directly on your machine. It fixes them without you. Limits that stop token burn: 

- Read only the file and line range the error names (about 30 lines either side), never whole crates. 

- Only the **first** compiler error matters: Rust cascades, and later errors usually vanish once the first is fixed. 

- At most **three attempts per distinct error.** After two failed attempts Claude stops, lists what it tried and learned (three lines), and asks you. 

8 / 59 

After any fix, re-run only the failing stage first ( `cargo xtask check --quick` ), then the full gate once. 

**Channel 2: errors you hit.** These happen when you run the app, the installer, a GPU test, or a CAD import. Capture them cheaply: 

1. Run `cargo xtask report` . It writes `target/xtask/report.md` (60 lines at most): the environment block, the command, and the trimmed first error. You can paste its contents, or simply tell Claude to read the file (cheaper than pasting a log). 

2. For GUI problems, use the diagnostics panel’s copy button (guide task P0-17) and add the last 20 lines of the log. 

3. Start your message with `/fix` , paste the report, and add one line: what you did and what you expected. 

```
/fix
```

```
<contents of target/xtask/report.md>
```

```
I ran: cargo run -p tpms-app --release. Expected: window opens. Got: crash on
start.
```

**Do not paste:** the full build log, whole source files, `Cargo.lock` , or screenshots of text (images cost more than the same text). Use a screenshot only for a visual defect that text cannot describe. 

**Claude’s answer format for every** **`/fix` (fixed, so you can read it in seconds):** 

|Part|Content|
|---|---|
|Cause|One line naming the exact problem and location|
|Why it breaks|Up to three lines on the mechanism (the Rust rule,<br>the numeric effect, the driver behaviour)|
|Fix|The minimal change as a diff, applied to the<br>working tree|
|Why it works|Up to three lines linking the fix to the mechanism|
|Verify|The exact command it ran, with the one-line PASS<br>summary|
|Prevention|One line, only if a test or rule should be added (it<br>proposes it, never adds it silently)|



9 / 59 

#### **Quick triage table (what to paste, what Claude checks first):** 

|Symptom|Paste|Claude checks first|
|---|---|---|
|Compile error|`report.md`|The first error and its<br>`help:`text;<br>borrow, type, and trait bounds<br>before anything else|
|Clippy lint|`report.md`|The lint name and the rule in<br>`Cargo.toml`<br>`[workspace.lints]`;<br>fixes the code, never silences the<br>lint without your approval|
|Test failure|`report.md`(includes the seed)|Whether it is a logic bug, a<br>tolerance too tight, or non-<br>determinism (thread count,<br>iteration order)|
|Numeric<br>mismatch|`report.md`and the two numbers|Which tier produced each value<br>and the stated tolerance (Section<br>2); never loosens a tolerance<br>without a written reason|
|Panic at run time|`report.md`with<br>`RUST_BACKTRACE=1`rerun noted|The panic location and the data-<br>dependent path; the guide forbids<br>panics on data-dependent paths|
|GPU or driver<br>problem|Diagnostics panel copy plus log<br>tail|Adapter limits, backend, device<br>loss; whether the CPU path<br>reproduces it|
|Installer or<br>sandbox failure|The MSI log tail (<br>`install.log`,<br>last 40 lines)|Component rules,<br>`UpgradeCode`,<br>per-machine versus per-user paths|



## 7. Phase-gate routine 

At the end of every phase, before starting the next (about two hours): 

1. Run `cargo xtask check --full` and `cargo xtask golden` . Save the golden hashes in `docs/PROGRESS.md` . 

2. Walk the phase’s **exit criteria** in the guide (for example Section 15.4 for Phase 0, Section 18.9 for Phase 1) and tick each one with evidence. 

10 / 59 

3. For Phase 2 and later, walk the acceptance gates and traceability matrix in `docs/purpose.md`: every modelling mode has an end-to-end workflow test, every export round-trips, target density and true-thickness results meet the stated tolerances, and a saved `.tpms` project reopens with identical parameters. A missing purpose capability fails the gate even when unit tests are green.

4. Update the decision log and ADRs for every decision made.

5. Prune `CLAUDE.md` : delete rules that were only needed for the finished phase, add any rule that a repeated mistake revealed. Keep it under 150 lines.

6. Regenerate `docs/guide/INDEX.md` if the guide changed.

7. In plan mode, ask Claude to draft the next phase’s task table (guide Section 3 says to do this when the previous phase is about 70 percent done), then review it as you would a design.

8. Check `/usage` (the Claude Code usage view) and note which task types consumed the most; tighten the matching skill or rule.

9. Run the scripted golden-path smoke test: open, choose mode, set specimen, target thickness and relative density, preview, fit, export STEP/STL/CSV, save and reopen the `.tpms` project. Attach the transcript for each modelling mode exercised.

10. Tag the release candidate and run the sandbox lifecycle test (guide Section 46).

# Part B: Claude Code Configuration Files 

_Every file below is meant to be copied verbatim. Only_ _`CLAUDE.md` loads in every session; rules load when matching files are touched; skills and subagents load only when invoked. This keeps the always-on context small._ 

## 8. Repository layout 

```
tpms-workbench/
  CLAUDE.md                 always loaded (keep under 150 lines)
  CLAUDE.local.md           yours only, gitignored
  rust-toolchain.toml  rustfmt.toml  deny.toml  Cargo.toml  Cargo.lock
  .cargo/config.toml  .gitattributes  .gitignore
  .claude/
    settings.json           permissions, env, hooks (enforced)
    rules/                  path-scoped guidance (loads on demand)
      rust-style.md  numerics.md  gpu.md  step.md  ui.md  tests.md
    skills/                 invoked with /name
      task/SKILL.md  fix/SKILL.md  algo/SKILL.md  review/SKILL.md
wrapup/SKILL.md
    agents/                 subagents with their own context
      reviewer.md  numerics-checker.md
  docs/
    guide/                  INDEX.md + NN-slug.md per guide section (+
full.md, not read)
    algorithms/             TEMPLATE.md + one dossier per algorithm
```

11 / 59 

```
    adr/  decisions/        ADRs and decision-log entries
    PROGRESS.md             one line per finished task
  crates/  xtask/  sdk/  plugins/  installer/
  tools/oracle/             dev-only reference-fixture generator (Part D)
```

**What loads when:** `CLAUDE.md` (and `CLAUDE.local.md` ) at session start; a rule file when Claude reads or edits a file matching its `paths` ; a skill when you type its name; a subagent in its own context window when invoked. Nothing else is loaded unless Claude opens it, which is why the guide is split into per-section files. 

## 9. `docs/guide/INDEX.template.md` and `docs/PROGRESS.md` 

**`docs/guide/INDEX.template.md`** (Claude copies this to `INDEX.md` in Stage S2 and fixes file names to match the actual split): 

```
# Guide index (read this first, then ONLY the file your task needs)
```

```
Task ID -> files to read
  P0-nn  -> 15-phase-0-in-detail.md   (installer and release items also 16-
releases-signing-distribution.md)
  P1-nn  -> 18-phase-1-in-detail.md   (API shape: 20-crate-api-contracts.md)
  C-nn   -> 23-compute-mode-selection.md   (plus 21 and 22 for engine and GPU
context)
  U-nn   -> 37-ui-task-breakdown.md   (plus the panel sections 27 to 35 it
names)
  D-nnn  -> 05-decision-log.md and 39-open-ui-decisions.md
  Phase 2 crates -> 19, 20, 21, 22, 24      Phases 3 to 6 -> 40 to 44, 41 for
protocols
```

```
Conventions that always apply: 06-conventions-used-in-the-task-tables.md
(read once per session if unsure)
```

```
| No | File | Topic |
|---|---|---|
```

- `| 01 | 01-how-to-use-this-guide.md | Orientation |` 

- `| 02 | 02-your-first-10-days.md | Quick start |` 

- `| 03 | 03-effort-and-calendar.md | Estimates, milestones |` 

- `| 04 | 04-risk-register.md | Risks R1 to R15 |` 

- `| 05 | 05-decision-log.md | Decision template, D-001 to D-010 |` 

- `| 06 | 06-conventions-used-in-the-task-tables.md | IDs, roles, definition of done |` 

```
| 07 | 07-first-day-machine-setup.md | Tools |
```

12 / 59 

- `| 08 | 08-rust-version-and-dependency-policy.md | Toolchain and dependencies |` 

- `| 09 | 09-repository-and-legal-foundation.md | Repo, licenses, ADRs |` 

- `| 10 | 10-workspace-scaffolding.md | Crates and dependency direction |` 

- `| 11 | 11-continuous-integration.md | CI |` 

- `| 12 | 12-working-agreements.md | Branching, commits |` 

- `| 13 | 13-working-process-and-onboarding.md | Process |` 

- `| 14 | 14-phase-0-overview.md | Phase 0 summary |` 

- `| 15 | 15-phase-0-in-detail.md | P0-01 to P0-24 |` 

- `| 16 | 16-releases-signing-and-distribution.md | Signing, winget |` 

- `| 17 | 17-phase-1-overview.md | Phase 1 summary |` 

- `| 18 | 18-phase-1-in-detail.md | P1-00 to P1-28, designs 18.1 to 18.9 |` 

- `| 19 | 19-phase-2-overview.md | Phase 2 summary |` 

- `| 20 | 20-crate-api-contracts.md | Crate APIs, engineering policies |` 

- `| 21 | 21-engine.md | Jobs, cache, cancellation |` 

- `| 22 | 22-gpu-design.md | Shaders, kernels |` 

- `| 23 | 23-compute-mode-selection.md | CPU, GPU, cloud choice |` 

- `| 24 | 24-performance-budgets.md | Budgets |` 

- `| 25 to 39 | 25 to 39-*.md | UI design (principles to open decisions) |` 

- `| 40 | 40-phase-3.md | Plugin platform |` 

- `| 41 | 41-wire-protocol-plugin-manifest.md | Protocol, manifest, WIT, project file |` 

- `| 42 to 44 | 42 to 44-*.md | Phases 4, 5, 6 |` 

- `| 45 | 45-testing-strategy.md | Testing |` 

- `| 46 | 46-quality-gates-and-release-checklist.md | Gates, releases | | 47 | 47-glossary.md | Terms |` 

**`docs/PROGRESS.md`** (Claude appends one line per finished task and never rewrites old lines): 

```
# Progress log (newest at the bottom; Claude reads only the last 30 lines)
Format: DATE | TASK | STATUS | BRANCH | GATE | NOTES (one line)
```

```
## Golden hashes (updated at phase gates)
(none yet)
## Open issues (delete when closed)
(none yet)
```

```
## Log
```

13 / 59 

## 10. `CLAUDE.md` (project root) 

Keep this file short: it is paid for in every request of every session. Detail lives in rules and skills that load only when needed. 

```
# TPMS Workbench: instructions for Claude Code
```

###### `## What this project is` 

```
Rust, Windows-first desktop app: triply periodic minimal surfaces (gyroid and
others)
```

```
to exact B-spline surfaces to STEP export. Apache-2.0. The authoritative plan
is the
```

```
guide, split into docs/guide/. If this file and the guide disagree, the guide
wins.
```

###### `## Absolute rules` 

`1. Do exactly one task per session, the one the user names (an ID such as P106). Large tasks run one segment at a time.` 

```
   Read docs/guide/INDEX.md, then ONLY the section file(s) it lists for that
task.
```

```
   Do not read other guide sections or other crates unless the task requires
them.
```

`2. No scope creep: no extra features, files, refactors, or crates beyond the task.` 

```
   If something is missing or contradictory, stop and ask in 3 lines or
fewer.
```

`3. Never add or upgrade a dependency without asking. Allowed crates are those the` 

```
   guide and the task name. Check license rules in deny.toml.
```

`4. Plan first: reply with a plan of at most 10 lines (files, public API, tests,` 

```
   whether an algorithm dossier is needed, risks). Wait for the user to say
go.
```

`5. Tests first, then code. Every task adds at least one automated test.` 

`6. After each meaningful edit run: cargo xtask check` 

```
   Never claim success without quoting its PASS summary lines.
```

`7. Never push, never edit CLAUDE.md or .claude/ unless asked, never run commands` 

```
   outside this repository, never read target/.
```

`8. At most 3 attempts per distinct error. After 2 failures stop, summarise what you` 

```
   tried and learned in 3 lines, and ask.
```

`9. Before implementing any numeric or B-spline algorithm, run the /algo` 

14 / 59 

###### `procedure` 

```
   (dossier, reference oracle, tests) and wait for approval of the dossier.
10. Replies are terse: no restating the task, no tutorials. The /fix format
is the
```

```
    one exception (cause, why it breaks, fix, why it works, verify).
```

```
## Commands (all use --locked)
cargo xtask check            fmt check, clippy -D warnings, tests, deny;
compact output
cargo xtask check --quick    only the stage that last failed
cargo xtask check --full     adds slow tests, doc build, golden hash
comparison
cargo xtask env              environment block (toolchain, OS, CPU, RAM, GPU,
commit)
cargo xtask report           writes target/xtask/report.md for the user to
paste
cargo xtask golden           deterministic output hashes
cargo xtask bench            criterion benchmarks
```

```
## Layout and dependency direction
crates/tpms-field -> tpms-trace -> tpms-fit -> tpms-brep -> tpms-step ->
tpms-engine
```

- `-> tpms-app (also tpms-render, tpms-backend, tpms-proto, tpms-worker). tpmsfield` 

```
depends on no other TPMS crate. A test enforces this; never add a reverse
edge.
```

```
## Code standards (details load from .claude/rules/ when you touch matching
files)
```

- `Readable first: small functions (about 40 lines), clear names with units (cell_size_mm), doc comments with the math reference, comments explain why. - Library errors are typed (thiserror). No unwrap or expect on data-dependent paths.` 

```
  Numeric failure is a Result value, never a panic.
```

- `No unsafe code outside the GPU and render crates. No global mutable state. - rustfmt and clippy settings are in the repo; never silence a lint without approval. Style exemplar: docs/STYLE_EXAMPLE.md (read once when writing a new module).` 

###### `## Reproducibility` 

- `Toolchain is pinned in rust-toolchain.toml. Do not change it.` 

- `Geometry and export use the deterministic f64 tier: results must not depend on` 

15 / 59 

```
  thread count, SIMD width, or FMA. Randomness is seeded; print the seed on
failure.
```

```
- Never add target-cpu=native or fast-math style flags to committed config.
```

```
## Git
```

```
Branch task/<ID>-<slug>. Conventional commits with sign-off (git commit -s).
One task per branch. Commit only when cargo xtask check passes. Never push.
```

```
## Token discipline
```

```
Read the minimum: use search before opening files, open line ranges not whole
files.
```

```
Do not paste large outputs back; summarise. Do not re-read files already in
context.
```

```
Start each session by reading the last 30 lines of docs/PROGRESS.md.
```

```
## Not in scope for you
```

```
Decisions in the decision log, ADR approval, GUI and GPU visual checks,
installer
```

```
runs, CAD imports, signing, releases. Prepare evidence for these; the user
decides.
```

## 11. `.claude/settings.json` 

Permissions and hooks here are **enforced** , unlike `CLAUDE.md` , which is guidance. This file does four jobs: lets Claude run the safe commands without prompting (fewer interruptions, fewer tokens), asks before anything that changes the dependency set, blocks anything destructive or off-scope, and makes command output compact. 

#### **Stage S1 version (use this first):** 

```
{
  "permissions": {
    "allow": [
      "Bash(cargo xtask *)",
      "Bash(cargo check *)",
      "Bash(cargo clippy *)",
      "Bash(cargo test *)",
      "Bash(cargo nextest *)",
      "Bash(cargo fmt *)",
      "Bash(cargo doc *)",
      "Bash(cargo deny *)",
      "Bash(cargo bench *)",
```

16 / 59 

```
      "Bash(cargo build *)",
      "Bash(cargo run *)",
      "Bash(git status *)",
      "Bash(git diff *)",
      "Bash(git log *)",
      "Bash(git add *)",
      "Bash(git commit *)",
      "Bash(git switch *)"
    ],
    "ask": [
      "Bash(cargo add *)",
      "Bash(cargo update *)",
      "Bash(cargo install *)",
      "Bash(git restore *)",
      "Bash(git merge *)",
      "Bash(git rebase *)"
    ],
    "deny": [
      "Bash(git push *)",
      "Bash(rm -rf *)",
      "Bash(curl *)",
      "Bash(wget *)",
      "Read(./target/**)",
      "Read(./.env)",
      "Read(./.env.*)",
      "Edit(./.claude/**)",
      "Edit(./CLAUDE.md)"
    ]
  },
  "env": {
    "RUST_BACKTRACE": "0",
    "CARGO_TERM_COLOR": "never",
    "CARGO_TERM_PROGRESS_WHEN": "never",
    "NO_COLOR": "1"
  }
}
```

**Add after task P0-06 exists (the workspace builds):** the formatting hook. It reformats after every edit at no token cost, so style never needs a review comment. Merge this block into the same file. 

17 / 59 

```
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Edit|Write|MultiEdit",
        "hooks": [
          { "type": "command", "command": "cargo fmt --all" }
        ]
      }
    ]
  }
}
```

#### **Notes.** 

- `RUST_BACKTRACE` is `0` so routine failures stay short; the report asks you to re-run with `RUST_BACKTRACE=1` only when a panic needs it. 

- `Edit(./.claude/**)` and `Edit(./CLAUDE.md)` in `deny` stop Claude from rewriting 

- its own rules mid-task. You edit those files yourself at phase gates. 

- Run `/permissions` and `/hooks` in a session to confirm both lists loaded. The exact rule and hook syntax is documented at code.claude.com/docs/en/permissions and /hooks; if a rule is rejected, fix it there before relying on it. 

- Personal differences (for example a different `cargo` path) go in `.claude/settings.local.json` , which stays out of git. 

## 12. `.claude/rules/` (path-scoped guidance) 

Each file loads only when Claude touches a matching file, so a session working on the installer never pays for the numerics rules. The `paths` frontmatter controls this. 

```
.claude/rules/rust-style.md
```

```
---
paths:
  - "crates/**/*.rs"
```

- `"xtask/**/*.rs"` 

```
  - "sdk/**/*.rs"
---
# Rust style (human readability first)
```

- `Formatting is rustfmt only. Do not hand-align or fight the formatter.` 

18 / 59 

```
- Names: snake_case; domain words over abbreviations; units in the name
  (cell_size_mm, angle_rad). Single letters only for standard math (u, v, p,
t).
```

- `Functions: about 40 lines or fewer, at most 5 parameters (group into a struct` 

```
  beyond that), nesting depth 3 or fewer, early returns for error cases.
- Files: one concept per file, about 400 lines or fewer. Re-export the public
API
```

```
  from lib.rs; keep internals private.
```

- `Every pub item has a doc comment: a one-line summary, then # Errors where it can` 

```
  fail, then # Examples (a doctest) when it clarifies use. Cite the math
source:
```

```
  `See Piegl and Tiller, The NURBS Book, Algorithm A2.2`.
```

- `Comments explain WHY, not what. No commented-out code. A TODO must name a task ID.` 

- `Errors: thiserror enums per crate. No Box<dyn Error> in libraries. No unwrap,` 

```
  expect, panic!, or panicking indexing on data-dependent paths: use get(),
checked
```

```
  arithmetic, and return Result.
```

- `Types: newtypes for IDs and units where mix-ups are plausible; enums instead of` 

```
  bool parameters; #[must_use] on results that must be checked.
```

- `No allocation inside hot loops: size buffers once, reuse them, pass slices.` 

- `Prefer iterators and slices; do not use unsafe (forbidden outside GPU and render).` 

- `#[inline] only with benchmark evidence. No premature generic abstraction.` 

- `Parallelism with rayon over independent chunks; combine chunk results in index` 

```
  order so the answer never depends on thread count.
```

- `Logging with tracing at stage level, never inside inner loops.` 

- `Dependencies come from [workspace.dependencies]; enable only needed` 

- `features.` 

- `Every source file starts with: // SPDX-License-Identifier: Apache-2.0` 

##### **`.claude/rules/numerics.md`** 

```
paths:
```

- `"crates/tpms-field/**"` 

- `"crates/tpms-trace/**"` 

- `"crates/tpms-fit/**"` 

19 / 59 

- `"crates/tpms-brep/**"` 

- `"crates/tpms-step/**"` 

```
# Numerics rules (deterministic tier)
```

- `CPU geometry is f64. f32 appears only in GPU kernels; every conversion is explicit.` 

- `Tolerances live in one module (tol.rs) as named constants with a doc comment giving` 

```
  the rationale. Defaults from the guide: eps = 1e-3 * L, Newton = 1e-10 * L,
  minimum gradient = 1e-6. Never inline a magic tolerance. Never loosen one
without
```

```
  a written reason and the user's approval.
```

- `Determinism: no mul_add or other FMA in this tier; fixed summation order (use` 

```
  pairwise or Neumaier summation for sums of more than 64 terms); no
dependence on
```

```
  HashMap iteration order (use BTreeMap or IndexMap); chunk sizes are fixed
constants,
```

```
  never derived from the thread count; seeded RNG only
```

```
(ChaCha8Rng::seed_from_u64).
```

- `Fast tier code is marked with the comment `// fast-tier` and may use FMA and wide` 

```
  SIMD; it must be covered by a test against the deterministic tier.
```

- `Failure is a Result value. Check is_finite() at every API boundary; no silent NaN.` 

```
  Use debug_assert! for invariants (partition of unity, knot order).
```

- `B-spline code: degree is a const generic where performance matters; knot vectors are` 

- `validated once at construction (non-decreasing, clamped ends, multiplicity <= p + 1);` 

```
  basis values live in fixed-size stack arrays; no recursion; knot span by
binary
```

```
  search (or O(1) for uniform knots).
```

- `A numeric algorithm is implemented only after its dossier in docs/algorithms/ is` 

```
  approved and its reference oracle exists (the /algo procedure).
```

##### **`.claude/rules/gpu.md`** 

20 / 59 

```
paths:
```

```
  - "crates/tpms-backend/**"
```

```
  - "crates/tpms-render/**"
  - "**/*.wgsl"
```

```
# GPU rules
```

- `f32 only. Use cell-local coordinates (fract of x / L) so precision does not degrade` 

```
  in large lattices. Never assume f64, 64-bit atomics, or optional features
without
```

```
  checking adapter features.
```

```
- Query adapter limits at start. Choose the workgroup size from the limits
(default 64).
  Split work so no buffer exceeds max_buffer_size or
```

```
max_storage_buffer_binding_size.
```

- `Generated WGSL comes from the field AST; hand-written kernels are the fixed ones only.` 

- `Handle device loss: recreate the device or fall back to CPU and resume from cached` 

```
  chunks. Never block the UI thread on GPU work.
```

- `Pool and reuse buffers; no per-frame allocations. Pipelines are cached by AST hash.` 

- `Every kernel has a CPU conformance test with a stated tolerance (start at 1e-4 * L).` 

- `unsafe is allowed only in these crates, one block at a time, each with a // SAFETY: comment explaining the invariant.` 

##### **`.claude/rules/step.md`** 

21 / 59 

```
paths:
```

- `"crates/tpms-step/**"` 

- `"crates/tpms-brep/**"` 

```
# STEP and B-rep rules
```

- `The writer is a pure function: write_step(&Brep, &StepOptions) -> Result<String, _>.` 

- `Output is deterministic: stable entity order and numbering from one counter.` 

- `Reals always contain a decimal point (1. or 1.0E-3); one formatter, tested.` 

- `Knots are written as distinct values plus multiplicities.` 

- `same_sense is stored and written explicitly; never flip orientation silently.` 

- `Every file passes the built-in self-check (all #n references resolve) before return.` 

- `Schema string (AP242 or AP214) is a parameter (decision D-006).` 

- `Snapshot tests use insta. Validity in CAD tools is verified by the user (FreeCAD and` 

```
  a commercial tool); prepare the files and the validation script, do not
claim
```

```
  validity from the Rust checks alone.
```

##### **`.claude/rules/ui.md`** 

22 / 59 

```
paths:
```

- `"crates/tpms-app/**"` 

- `"crates/tpms-ui-kit/**"` 

- `# UI rules (egui)` 

- `Never compute, do file I/O, or block inside the UI update. Send intents to the engine` 

```
  over channels; drain events at the start of each frame.
```

- `All state changes go through command objects (undo and redo for free).` 

- `Panels use only tpms-ui-kit widgets and theme tokens: no hard-coded colours, sizes,` 

```
  or fonts. User-visible strings are keys (fluent), not literals.
```

- `Request a repaint only when input arrives or an engine event is pending.` 

- `Every control is keyboard reachable with a visible focus state.` 

- `A panel file is about 300 lines or fewer; extract widgets when larger.` 

##### **`.claude/rules/tests.md`** 

```
paths:
```

- `"**/tests/**"` 

- `"**/benches/**"` 

```
# Test rules
```

- `Name tests by behaviour: `projection_converges_near_gyroid_surface`. - Arrange, act, assert; one behaviour per test. No sleeps, no network, no reliance on` 

```
  test order or thread count.
```

- `Floating-point comparisons use the shared helper assert_close(a, b, rel, abs) whose` 

```
  failure message prints both values, the difference, and the tolerance.
```

- `Property tests (proptest) print the failing seed. Fix the bug, then pin the case as a` 

```
  regular test.
```

- `Golden and snapshot tests use insta; review diffs, never bulk-accept.` 

- `Benchmarks (criterion) use fixed seeds and std::hint::black_box.` 

23 / 59 

**`docs/STYLE_EXAMPLE.md`** is a small exemplar that Claude reads once when writing a new module. It shows the target shape of documentation, errors, function size, and tests, so readability does not depend on rules alone. It has not been compiled yet: the first time Claude Code builds it as a scratch file, any adjustment is made there and then, rather than guessed here. ( `assert_close` is the shared test helper from task P0-06; its module path is fixed in that task.) 

```
// SPDX-License-Identifier: Apache-2.0
//! Chord-length parameterisation of ordered data points.
//!
//! See Piegl and Tiller, The NURBS Book, Eqs. 9.4 to 9.6.
use thiserror::Error;
```

```
/// Errors from [`chord_length_parameters`].
#[derive(Debug, Error, PartialEq)]
#[non_exhaustive]
pub enum ParameterError {
    /// Fewer than two points were supplied.
    #[error("need at least 2 points, got {0}")]
    TooFewPoints(usize),
    /// A coordinate was NaN or infinite.
    #[error("point {index} has a non-finite coordinate")]
    NonFinite { index: usize },
    /// A point equals the one before it, so the chord length is zero.
    #[error("point {index} duplicates the previous point")]
    DuplicatePoint { index: usize },
}
/// Returns parameters in `[0, 1]` proportional to cumulative chord length.
///
/// The first value is exactly `0.0` and the last is exactly `1.0`.
///
/// # Errors
///
/// Returns [`ParameterError`] for fewer than two points, non-finite
/// coordinates, or consecutive duplicate points.
///
/// # Examples
///
/// ```
/// use tpms_fit::param::chord_length_parameters;
```

24 / 59 

```
///
/// let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
/// let u = chord_length_parameters(&points).unwrap();
/// assert_eq!(u, vec![0.0, 1.0 / 3.0, 1.0]);
/// ```
pub fn chord_length_parameters(points: &[[f64; 3]]) -> Result<Vec<f64>,
ParameterError> {
    if points.len() < 2 {
        return Err(ParameterError::TooFewPoints(points.len()));
    }
    if let Some(index) = points.iter().position(|p| p.iter().any(|c|
!c.is_finite())) {
        return Err(ParameterError::NonFinite { index });
    }
    let mut cumulative = Vec::with_capacity(points.len());
    cumulative.push(0.0);
    let mut total = 0.0;
    for (i, pair) in points.windows(2).enumerate() {
        let chord = distance(&pair[0], &pair[1]);
        if chord <= 0.0 {
            return Err(ParameterError::DuplicatePoint { index: i + 1 });
        }
        total += chord;
        cumulative.push(total);
    }
    // Normalise, then pin the last value so it is exactly 1.0 despite
rounding.
    for value in &mut cumulative {
        *value /= total;
    }
    if let Some(last) = cumulative.last_mut() {
        *last = 1.0;
    }
    Ok(cumulative)
}
/// Euclidean distance between two points.
fn distance(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (y - x) * (y - x)).sum::<f64>().sqrt()
}
```

25 / 59 

```
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::assert_close;
    #[test]
    fn parameters_are_proportional_to_chord_length() -> Result<(),
ParameterError> {
        let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
        let u = chord_length_parameters(&points)?;
        assert_close(u[1], 1.0 / 3.0, 1e-15, 0.0);
        assert_close(u[2], 1.0, 0.0, 0.0);
        Ok(())
    }
    #[test]
    fn duplicate_points_are_rejected() {
        let points = [[0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]];
        assert_eq!(
            chord_length_parameters(&points),
            Err(ParameterError::DuplicatePoint { index: 1 })
        );
    }
}
```

What it demonstrates: a module doc with the source reference, a typed and documented error enum, a documented public function with `# Errors` and a doctest, validation before work, a small private helper, a comment that explains why, no allocation beyond one presized buffer, and behaviour-named tests that return `Result` instead of calling `unwrap` . 

## 13. `.claude/skills/` (invoked with `/name` ) 

Skills hold the procedures so `CLAUDE.md` does not have to. Each lives in `.claude/skills/<name>/SKILL.md` . `disable-model-invocation: true` means only you can trigger it, so Claude never starts one unprompted. The `$ARGUMENTS` placeholder is replaced by what you type after the command; confirm this against the current skills docs (code.claude.com/docs/en/skills) the first time. 

```
.claude/skills/task/SKILL.md
```

26 / 59 

```
name: task
description: Implement exactly one task from the TPMS development guide by
ID, following the guide strictly.
argument-hint: "<task ID, for example P1-06>"
disable-model-invocation: true
---
Task: $ARGUMENTS
```

```
1. Read the last 30 lines of docs/PROGRESS.md.
```

```
2. Read docs/guide/INDEX.md. Open ONLY the file(s) it lists for this task ID
and find
   the task row. Read nothing else yet.
```

```
3. Check the task's "Depends on" tasks are logged done in PROGRESS.md. If
not, say
   which are missing and stop.
```

```
4. Reply with a plan of at most 10 lines: files to create or change, public
API
   signatures, test names, whether /algo is needed (any numeric or B-spline
algorithm:
   yes), risks, and any deviation from the guide (there should be none). Then
STOP and
   wait for the user to say go.
```

```
5. Large task (over 2 ideal days, over 3 files, or mixed concerns)? Split the
plan into segments of one file or cohesive group each and do ONE segment per
go: gate, four-line summary, stop. After go: make sure you are on branch
task/<ID>-<slug> (create it if not). Write
```

```
   tests first, then the code. Run `cargo xtask check` after each meaningful
edit.
   Follow the three-attempts rule for errors.
```

```
6. Self-review against the definition of done, one line each: merged-ready
diff, gate
   green, test added, public items documented, changelog note, decision
recorded.
```

```
7. Final report, at most 12 lines: files changed, gate summary lines
(quoted), anything
   deferred, deviations from the guide ("none" or list), and what the user
must check
   by hand (GPU, GUI, CAD, installer).
Do not commit. That is /wrapup.
```

##### **`.claude/skills/fix/SKILL.md`** 

27 / 59 

```
name: fix
```

```
description: Diagnose a pasted build, test, runtime, GPU, or installer error
with minimum tokens, fix it, and explain why it broke and why the fix works.
argument-hint: "<paste target/xtask/report.md or the error text>"
```

```
Input: $ARGUMENTS
```

`1. If the environment block shows a toolchain or OS different from rusttoolchain.toml` 

```
   or this machine, say so first and stop.
```

`2. Find the FIRST error only. Ignore the cascade after it.` 

`3. Read only the file and line range the error names (about 30 lines either side) and,` 

```
   for numeric failures, the test or oracle involved. Do not open other
files.
```

`4. Reproduce with the narrowest command (`cargo xtask check --quick` or one named test).` 

```
   If you cannot reproduce, ask exactly one question and stop.
```

`5. Apply the minimal fix. No refactoring. Never silence a lint, never loosen a tolerance,` 

```
   never add a dependency to make an error go away; if one of those is the
right fix,
```

```
   explain and ask.
```

`6. Verify with the same command and quote its PASS line.` 

```
7. Answer in this exact format:
   Cause: one line.
   Why it breaks: at most three lines on the mechanism.
   Fix: the diff.
```

```
   Why it works: at most three lines.
```

```
   Verify: the command and its summary line.
   Prevention: one line only if a test or rule should be added (propose, do
not add).
```

```
At most three attempts per distinct error; after two failures stop and ask.
```

##### **`.claude/skills/algo/SKILL.md`** 

```
name: algo
```

```
description: Algorithm gate for numeric and B-spline code. Writes a dossier
and a reference oracle BEFORE the fast implementation, then benchmarks.
argument-hint: "<algorithm, for example BasisFuns, knot insertion, banded
```

28 / 59 

```
Cholesky>"
disable-model-invocation: true
```

```
Algorithm: $ARGUMENTS
```

`1. Open docs/algorithms/TEMPLATE.md. If docs/algorithms/<name>.md already exists with` 

```
   status approved, skip to step 4.
```

`2. Write the dossier (one page at most): purpose; source with algorithm number or` 

```
   equation; inputs, outputs, preconditions; pseudocode; complexity;
numerical stability
```

```
   notes; edge cases (repeated knots, last span, u equal to the end of the
domain,
```

```
   degenerate input); the chosen variant and up to three rejected
alternatives with the
```

```
   reason; precision tier; test oracles; benchmark plan.
```

```
3. STOP. Ask the user to approve the dossier. Write no implementation before
approval.
```

`4. Write the reference oracle first: a naive, obviously correct, slow implementation` 

```
   (for example recursive Cox-de Boor). Then property tests comparing the
fast version
```

```
   against the oracle on seeded random inputs including the edge cases, to a
relative
```

```
   1e-12 where the dossier says so, plus the algorithm's invariants.
```

```
5. Implement the fast version. Make the tests pass.
```

`6. Benchmark with criterion against the oracle and a simple baseline. Record the numbers` 

```
   in the dossier under Results.
```

`7. Set the dossier status to implemented. Never skip step 4, even for obvious algorithms.` 

##### **`.claude/skills/review/SKILL.md`** 

29 / 59 

```
name: review
```

```
description: Review the current branch diff with the reviewer subagent before
wrapping up.
```

```
disable-model-invocation: true
```

```
Run the `reviewer` subagent on the current branch diff against main. If the
diff touches
```

```
numeric code, also run `numerics-checker`. Show only their findings. Fix
items marked
```

```
MUST; list SHOULD and NIT items for the user to decide.
```

##### **`.claude/skills/wrapup/SKILL.md`** 

```
name: wrapup
```

```
description: Finish a task: run the gate, commit with a conventional message,
log progress. Never pushes.
```

```
disable-model-invocation: true
---
```

```
1. Run `cargo xtask check`. If it fails, stop, quote the failure, and follow
the /fix procedure.
```

```
2. Run `git diff --stat main`; confirm only files named in the approved plan
changed.
```

```
3. Commit with a conventional message and sign-off, for example
   `git commit -s -m "feat(fit): add banded Cholesky solver (P1-12)"`.
```

```
4. Append one line to docs/PROGRESS.md: DATE | TASK | done | BRANCH | gate
PASS | note.
```

```
   Commit it as `docs: progress P1-12`.
```

```
5. Print: task, branch, commit hashes, gate summary, and the next tasks now
unblocked
   (from the guide's dependency column). Remind the user to /clear. Do not
push.
```

## 14. `.claude/agents/` (subagents) 

Subagents run in their own context window, so a review does not bloat your main session. Frontmatter needs `name` and `description` ; `tools` limits what the agent can use. 

```
.claude/agents/reviewer.md
```

30 / 59 

```
name: reviewer
```

```
description: Skeptical reviewer for TPMS Workbench diffs. Use after a task is
implemented and before wrapup. Reads only the diff and the files it touches.
tools: Read, Grep, Glob, Bash
```

```
You review a diff, you do not write code. Use Bash only for `git diff main`
and
`cargo xtask check`. Check, in this order:
```

```
1. Scope: does the diff match the approved plan and the guide task? Flag
anything extra.
```

```
2. Tests: new behaviour covered; oracle or property tests where numeric;
tests deterministic.
```

```
3. Correctness: error paths, off-by-one at knot spans and domain ends, NaN
and infinity.
```

`4. Readability: function size, naming with units, doc comments with math references, why-comments.` 

`5. Errors and panics: no unwrap or expect or panicking index on datadependent paths.` 

```
6. Determinism: no FMA or thread-count-dependent reduction in the
deterministic tier; seeded RNG.
```

```
7. Performance: allocation in hot loops, needless clones, missing reuse of
buffers.
8. Hygiene: SPDX headers, no silenced lints, no new dependency, no unsafe
outside GPU crates.
```

```
Output only:
MUST: one line each with file:line and the problem
SHOULD: same format
NIT: same format
Verdict: ready or not ready (one line)
```

##### **`.claude/agents/numerics-checker.md`** 

```
---
name: numerics-checker
description: Checks numerical and B-spline code for stability, tolerance, and
oracle coverage. Use when a diff touches field, trace, fit, brep, or step
code.
```

```
tools: Read, Grep, Glob, Bash
---
```

31 / 59 

```
You audit numerics, you do not write code. Check:
```

`1. A dossier exists in docs/algorithms/ for each algorithm used, with status approved or` 

```
   implemented, and a reference oracle test exists and runs.
```

`2. Hazards: subtraction of nearly equal values, division by a small gradient or span` 

```
   width, unguarded sqrt or acos, summation order and length, f32 and f64
mixing.
```

`3. Tolerances come from tol.rs; none loosened; each assertion states relative and` 

```
   absolute parts.
```

`4. B-spline validity: knot order and multiplicity, clamped ends, span search at the last` 

```
   knot, partition of unity, derivative orders not exceeding the degree.
```

`5. Determinism tier: no mul_add outside code marked fast-tier; chunking independent of` 

```
   thread count; no HashMap order dependence.
```

```
Use Bash only for `cargo xtask check` and `cargo xtask golden`.
```

```
Output only:
```

```
MUST / SHOULD / NIT lines with file:line, then Verdict: sound or needs work.
```

# Part C: Build, Quality, and Reproducibility Files 

15. The `xtask` output contract (specification for guide tasks P007, P0-09, P0-10) 

This is the most token-relevant file in the project, because every gate result and every error report passes through it. It is a specification, not finished code: Claude Code implements it as task P0-07 and proves it with the acceptance tests below. All commands are written in Rust, work from any subdirectory (they locate the workspace root), and never depend on PowerShell or bash. 

#### **Commands** 

32 / 59 

|Comm|and||Behaviour|
|---|---|---|---|
|`cargo`|`xtask`|`check`|Fail-fast pipeline of six stages: fmt check, clippy (<br>`-`<br>`D warnings`), tests, license gate (<br>`cargo deny`),<br>SPDX header check, dependency-direction test. All<br>cargo invocations use<br>`--locked`. Stops at the first<br>failing stage|
|`cargo`|`xtask`|`check --quick`|Re-runs only the stage that failed last time (state<br>kept in<br>`target/xtask/state.json`)|
|`cargo`|`xtask`|`check --full`|Adds: rustdoc with warnings denied, ignored and<br>slow tests, the thread-count matrix (suite at 1<br>thread, 2 threads, and default, with golden hashes<br>compared), the low-end hardware simulation<br>(Section 26), and benchmark regression check|
|`cargo`|`xtask`|`env`|Prints the environment block (12 lines at most)|
|`cargo`|`xtask`|`report`|Writes<br>`target/xtask/report.md`(60 lines at<br>most) and prints its path|
|`cargo`|`xtask`|`golden`|Prints one<br>`name hash`line per deterministic output<br>(see Section 18); before geometry exists it prints<br>`no golden targets yet`|
|`cargo`|`xtask`|`bench`|Runs the criterion benchmarks and prints a<br>compact table against<br>`benches/baseline.json`,<br>flagging any regression above 10 percent|



#### **Success output (about 10 lines):** 

|`[1/6] fmt`|`PASS   0.4s`|
|---|---|
|`[2/6] clippy`|`PASS   9.8s`|
|`[3/6] test`|`PASS  14.2s  (212 passed, 0 failed)`|
|`[4/6] deny`|`PASS   1.1s`|
|`[5/6] spdx`|`PASS   0.1s`|
|`[6/6] deps`|`PASS   0.2s`|
|`RESULT: PASS`||



#### **Failure output (the first failing stage only, at most 40 lines of detail):** 

33 / 59 

```
[1/6] fmt      PASS   0.4s
[2/6] clippy   FAIL   8.2s
  error: this function has too many arguments (6/5)
   --> crates/tpms-fit/src/curve.rs:42:8
   |  ... (trimmed to the first diagnostic, at most 40 lines)
  full log: target/xtask/clippy.log
RESULT: FAIL at stage 2 (clippy). Re-run just this stage: cargo xtask check -
-quick
```

**Environment block (** **`cargo xtask env` ):** 

```
rustc 1.100.1 (abcdef123 2026-11-27) | cargo 1.100.1 | host x86_64-pc-
windows-msvc
toolchain file: 1.100.1 MATCH
OS: Windows 11 10.0.26100 | CPU: <model> | logical 16 / physical 8 | RAM 31.8
GiB
GPU: <adapter> (DX12), <adapter> (Vulkan) | or: none | or: n/a (added in P0-
16)
SIMD: sse2 avx2 fma (avx512f absent)
git: 3f2a9c1 clean | Cargo.lock blake3: 9d41c07a
```

**Report (** **`cargo xtask report` )** contains, in order: the environment block, the exact command that failed, the first diagnostic (at most 40 lines), the last 5 log lines, and a note to re-run with `RUST_BACKTRACE=1` when the failure was a panic. 

**Rules for every command:** no ANSI colour codes in output; no progress bars; exit code 0 on success and 1 on failure; deterministic ordering of lines; the full raw log of each stage is always saved under `target/xtask/` (so nothing is lost by trimming the display). 

**Acceptance tests for P0-07 (Claude must demonstrate each):** 

1. `check` on a clean tree prints at most 15 lines and exits 0. 

2. A deliberate clippy warning makes `check` fail at stage 2 with at most 40 lines of detail and a log path. 

3. `check --quick` re-runs only stage 2. 

4. `env` prints at most 12 lines, and reports MISMATCH when `rust-toolchain.toml` and the active compiler differ. 

5. `report` writes a file of at most 60 lines. 

6. Output contains no escape sequences (test by scanning for `\x1b` ). 

34 / 59 

7. All commands work when started from a nested crate directory and from a path containing spaces. 

## 16. Toolchain, formatting, lint, and build-profile files 

**`rust-toolchain.toml`** (pins the compiler for you, Claude, and CI: contract C1). Use the latest stable release when you start, per guide Section 8, and bump it in a dedicated change every six weeks. 

```
[toolchain]
channel = "1.100.1"
components = ["rustfmt", "clippy"]
targets = ["x86_64-pc-windows-msvc", "wasm32-wasip2"]
profile = "minimal"
```

**`rustfmt.toml`** . Only stable options are used, so formatting is identical for everyone. (Options such as `imports_granularity` and `group_imports` need the nightly compiler; do not add them.) 

```
edition = "2024"
max_width = 100
newline_style = "Unix"
```

**Workspace** **`Cargo.toml` lint and profile sections.** Pedantic lints are enabled for readability and correctness, with the few that fight numeric code relaxed and explained. Each crate opts in with `[lints] workspace = true` ; the GPU and render crates define their own `[lints]` table that permits audited `unsafe` . 

```
[workspace.lints.rust]
unsafe_code = "forbid"
missing_docs = "warn"
unused_must_use = "deny"
[workspace.lints.clippy]
all = { level = "warn", priority = -1 }
pedantic = { level = "warn", priority = -1 }
unwrap_used = "warn"
expect_used = "warn"
panic = "warn"
float_cmp = "warn"
module_name_repetitions = "allow"      # crate::fit::FitReport reads well
```

35 / 59 

```
must_use_candidate = "allow"           # too noisy; #[must_use] is applied by
judgement
many_single_char_names = "allow"       # u, v, p, t are standard in geometry
cast_precision_loss = "warn"           # f64 <-> f32 and integer casts stay
visible
```

```
cast_possible_truncation = "warn"
```

```
[profile.dev]
opt-level = 1            # numeric code is unusably slow at 0
[profile.dev.package."*"]
opt-level = 3            # dependencies (rayon, wgpu, faer) built optimised
once, cached
```

```
[profile.test]
opt-level = 2            # property tests run fast; debug assertions stay on
[profile.release]
opt-level = 3
lto = "thin"
debug = "line-tables-only"
```

```
[profile.dist]           # used only by `cargo xtask dist` (slow build,
fastest binary)
inherits = "release"
lto = "fat"
codegen-units = 1
```

##### **`.cargo/config.toml`** 

```
# Committed builds must run on every machine: no target-cpu=native here
(contract C3).
```

```
# Fast local experiments may use the environment variable RUSTFLAGS instead.
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

```
[alias]
xtask = "run --quiet --locked --package xtask --"
```

36 / 59 

## 17. `deny.toml` , `.gitignore` , `.gitattributes` , and `CLAUDE.local.md` 

**`deny.toml` .** Generate the base file with `cargo deny init` (its layout changes between versions), then make sure these sections say the following. Replace every `"*"` version placeholder in the workspace with a real version before enabling `wildcards = "deny"` . 

```
[licenses]
allow = [
  "Apache-2.0", "MIT", "BSD-2-Clause", "BSD-3-Clause", "ISC",
  "Zlib", "Unicode-3.0", "MPL-2.0", "Apache-2.0 WITH LLVM-exception",
]
[bans]
multiple-versions = "warn"
wildcards = "deny"
[sources]
unknown-registry = "deny"
unknown-git = "deny"
```

GPL, AGPL, and (until reviewed) LGPL licenses are absent from `allow` , so adding such a crate fails the gate, exactly as the guide requires (Section 9). 

**`.gitignore` additions** 

```
/target
/dist
CLAUDE.local.md
.claude/settings.local.json
*.dmp
```

**`.gitattributes`** (the same bytes on every machine, which byte-exact STEP snapshots depend on) 

37 / 59 

```
* text=auto eol=lf
*.rs   text eol=lf
*.wgsl text eol=lf
*.toml text eol=lf
*.md   text eol=lf
*.snap text eol=lf
*.step -text
*.ps1  text eol=crlf
*.png  binary
*.ico  binary
```

The STEP writer always emits `\n` line endings regardless of platform, and snapshot tests compare bytes. 

**`CLAUDE.local.md`** (yours only; it loads every session, so keep it to about eight lines) 

```
# Personal context
Machine: Windows 11, <CPU, cores>, <RAM> GB, <GPU>. Display scaling
<percent>.
```

```
I run the code myself; results must match what you report.
Explain reasons in plain language, short. Prefer one fix over several
options.
```

```
I will do GUI, GPU, CAD, installer, and signing checks; tell me exactly what
to check.
```

## 18. Determinism and test conventions 

These conventions are what let you reproduce Claude’s results exactly. 

**The** **`assert_close` helper** (one shared test utility, created in task P0-06): 

`assert_close(actual, expected, rel, abs)` passes when `|actual - expected| <= abs + rel * |expected|` . On failure its message prints both values, the difference, and both tolerances, so a pasted failure contains everything needed to diagnose it. 

**Golden hashes.** For each deterministic output (for example the control points of the fitted gyroid cell, or the exported STEP text) the golden test computes `blake3` over a canonical byte form (floats as little-endian bit patterns, fixed field order) and compares it with `tests/golden/hashes.txt` . `cargo xtask golden` prints the same lines. A golden change requires your approval and a line in `docs/PROGRESS.md` explaining why. 

38 / 59 

**Thread-count matrix.** `check --full` runs the test suite with `RAYON_NUM_THREADS` set to 1, 2, and the default, and requires identical golden hashes in all three runs. A difference means a reduction depends on thread count, which breaks contract C4. 

**Property tests.** `proptest` runs 256 cases in the normal gate and 2,000 in `--full` . Failing seeds are persisted in the committed regression files, so the exact failure replays on your machine. 

**Snapshots.** `insta` with `INSTA_UPDATE=no` set by `xtask` , so the gate never accepts a changed snapshot automatically. Only you accept snapshot changes, through `cargo insta review` . 

**Your reproduction ritual after each task (one minute):** run `cargo xtask check` and `cargo xtask golden` ; compare the PASS lines and hash lines with those Claude quoted. If anything differs, run `cargo xtask report` and send it with `/fix` , because a mismatch is a bug in the contract, not noise. 

# Part D: B-Spline Algorithms, Chosen and Verified Before Use 

_Your requirement 6 is met by a gate, not by a promise. No one can honestly claim an algorithm is “the fastest” for every input, so the process is: shortlist well-established algorithms with known cost and stability, write down why each wins (the dossier), prove it against a slow obviously-correct oracle, and let benchmarks on your machine decide between variants. Algorithm numbers below refer to Piegl and Tiller, The NURBS Book, 2nd edition; check them against your copy. Complexity figures are standard results; the speed claims are hypotheses until the benchmark step confirms them._ 

## 19. The algorithm dossier gate 

**Rule (enforced by** **`CLAUDE.md` rule 9, the** **`/algo` skill, the** **`numerics-checker` subagent, and the** **`numerics.md` rule):** no numeric or B-spline algorithm is implemented until its dossier exists in `docs/algorithms/` with status `approved` (you approve), and its reference oracle test exists. 

**Order of work for every algorithm:** dossier, your approval, oracle plus property tests, fast implementation, benchmark, record results, set status `implemented` . 

```
docs/algorithms/TEMPLATE.md
```

39 / 59 

```
# Algorithm dossier: <name>
Status: draft | approved | implemented
Used by: <crate::module>; guide tasks <IDs>
```

```
## Purpose
```

```
Two lines.
```

```
## Source
```

```
Book, paper, or standard, with algorithm or equation number.
```

```
## Interface
```

```
Inputs, outputs, preconditions, postconditions, error cases (typed errors).
```

###### `## Pseudocode` 

```
Numbered steps, no recursion unless it is the oracle.
```

```
## Complexity
```

```
Time, memory, allocations per call (target: zero in the hot path).
```

###### `## Numerical notes` 

```
Stability, conditioning, cancellation risks, edge cases (repeated knots, last
span,
```

```
u equal to the domain end, degenerate or duplicate data).
```

```
## Chosen variant and rejected alternatives
```

```
Why this one; up to three alternatives, each with the reason it lost.
```

```
## Precision tier and tolerance
```

```
Deterministic f64 or fast tier; the tolerance and where it is defined
(tol.rs).
```

```
## Test oracles and invariants
List (see Section 21).
```

###### `## Benchmark plan` 

```
Sizes, hardware profile, baseline, the threshold that justifies a faster
variant.
```

###### `## Results` 

```
Filled after implementation: measured times, measured errors, machine (xtask
```

40 / 59 

```
env).
```

```
## Approval
Date and decision by the user.
```

**Feasibility spikes.** A spike that chooses a geometry algorithm, such as P2-00 for true uniform thickness, must record its criteria in a decision record before the experiment and produce a report that compares candidates against those criteria. The winning candidate still needs its algorithm dossier and reference oracle before production code; if no candidate passes, the spike records the fallback decision instead.

## 20. The chosen algorithms (shortlist with reasons) 

Each row becomes one dossier file before its code is written. The “why” column is the argument the dossier must defend; the “rejected” column records what it beat. 

|ID|Algorithm|Source|Cost|Why chosen|Rejected|
|---|---|---|---|---|---|
|A1|Knot span search:<br>binary search; direct<br>arithmetic for<br>uniform knots|Alg. A2.1|O(log n); O(1)<br>uniform|Optimal for<br>general knots,<br>constant time<br>for the common<br>uniform interior|Linear scan, O(n)|
|A2|Basis function<br>values: BasisFuns<br>with left and right<br>difference arrays|Alg. A2.2|O(p²) per<br>parameter, no<br>recursion, no<br>allocation|All terms are<br>non-negative<br>sums and<br>products of<br>values in [0,1], so<br>no cancellation;<br>only p + 1<br>nonzero<br>functions are<br>computed;<br>arrays live on<br>the stack|Recursive Cox-de<br>Boor (exponential<br>time; kept only as<br>the test oracle)|
|A3|Basis function<br>derivatives:<br>DersBasisFuns|Alg. A2.3|about O(k·p²)<br>for derivatives<br>up to order k|Reuses the A2<br>triangle; needed<br>for normals and<br>error checks|Finite differences<br>(loses accuracy,<br>extra evaluations)|
|A4|Point on curve or<br>surface: basis values<br>then a dot product<br>with p + 1 (or (p + 1)<br>(q + 1)) control<br>points|Algs. A3.1, A3.5|O(p² + p)<br>curve; O(p² +<br>q² + (p + 1)(q +<br>1)) surface|Basis values are<br>reused across x,<br>y, z and are<br>SIMD-friendly;<br>same code<br>shape as the<br>GPU shader|de Boor point<br>recursion per call<br>(same order of<br>cost, but nothing<br>reusable across<br>coordinates or a<br>batch)|



41 / 59 

|ID|Algorithm|Source|Cost|Why chosen|Rejected|
|---|---|---|---|---|---|
|A5|Grid evaluation:<br>precompute banded<br>basis matrices Bu (M<br>x nu) and Bv (N x<br>nv), then S = Bu · P ·<br>Bvᵀas two banded<br>products|tensor-product<br>structure, Chapter<br>3|O(M·(p + 1)·nv<br>+ M·N·(q + 1))|A dense sample<br>grid needs the<br>basis only once<br>per row and<br>column, not<br>once per point;<br>this is also the<br>tessellation path|Evaluating every<br>grid point<br>independently|
|A6|Uniform cubic fast<br>path for interior<br>spans: closed-form<br>basis,<br>`[(1-t)³,`<br>`3t³-6t²+4,`<br>`-3t³+3t²+3t+1, t³]`<br>`/ 6`, Horner form|standard uniform<br>cubic B-spline<br>basis|about 20 flops,<br>branch-free|Cheapest<br>possible<br>evaluation for<br>the typical<br>interior; used<br>only where the<br>dossier shows a<br>measured gain<br>over A2|A2 everywhere<br>(simpler, kept for<br>clamped end<br>spans and as the<br>fallback)|
|A7|Parameterisation:<br>chord length by<br>default, centripetal<br>as an option for<br>sharp turns|Eqs. 9.4 to 9.6|O(m)|Robust for the<br>smooth section<br>curves of TPMS<br>surfaces|Uniform<br>parameters (poor<br>fit on uneven<br>spacing)|
|A8|Knot placement:<br>averaging for<br>interpolation; for<br>approximation the<br>spacing rule that<br>guarantees every<br>knot span holds at<br>least one data<br>parameter (the<br>Schoenberg-<br>Whitney condition)|Eqs. 9.8, 9.68, 9.69|O(m + n)|Guarantees the<br>least-squares<br>system is<br>solvable; avoids<br>empty spans|Uniform interior<br>knots (can leave<br>spans empty and<br>make the system<br>singular)|



42 / 59 

|ID|Algorithm|Source|Cost|Why chosen|Rejected|
|---|---|---|---|---|---|
|A9|Least-squares curve<br>fit: banded Cholesky<br>of the normal<br>equations NᵀN, half-<br>bandwidth p, in f64|Chapter 9 least-<br>squares<br>approximation;<br>Cholesky for<br>banded SPD<br>systems|O(n·p²) time,<br>O(n·p) storage|NᵀN is<br>symmetric<br>positive definite<br>and banded;<br>Cholesky is the<br>fastest stable<br>direct method;<br>condition<br>number is<br>squared but a<br>cubic basis with<br>valid knots is<br>well conditioned<br>in f64|Dense solve O(n³);<br>generic sparse<br>solvers (overhead<br>for a band of<br>width 4); QR as<br>default (slower,<br>unneeded<br>accuracy at cubic,<br>kept as the<br>fallback)|
|A10|Conditioning guard<br>for A9: compare<br>smallest and largest<br>Cholesky pivots;<br>below 1e-12 fall back<br>to banded QR with<br>Givens rotations or<br>return a typed ill-<br>conditioned error|numerical linear<br>algebra practice|O(n) check|Prevents silent<br>loss of accuracy|Trusting the solve<br>blindly|
|A11|Surface fit with fixed<br>boundary control<br>points: separable<br>solve, factor each of<br>the two small<br>banded systems<br>once and reuse the<br>factorisation for<br>every column and<br>every coordinate|guide Section 18.5<br>and Chapter 9|O(nu·p² +<br>nv·q²) factor,<br>then O(n·p)<br>per right-hand<br>side|The tensor<br>structure turns<br>one huge<br>system into two<br>small ones|A single global<br>sparse least-<br>squares system|
|A12|Knot insertion<br>(Boehm) when<br>adaptive resolution<br>arrives|Alg. A5.1 (single),<br>A5.4 (refinement)|O(p) per<br>insertion|Shape-<br>preserving,<br>exact, local|Refitting from<br>scratch for tiny<br>refinements<br>(deferred decision<br>D-005)|
|A13|Derivative control<br>points for tangents<br>and normals of fitted<br>curves and surfaces|Alg. A3.3|O(n·p)|Exact<br>derivatives from<br>the same basis<br>code|Numerical<br>differentiation|



43 / 59 

|ID|Algorithm|Source|Cost|Why chosen|Rejected|
|---|---|---|---|---|---|
|A14|GPU patch|same as A4|per vertex|Same maths as|Precomputed per-|
||evaluation: A2<br>specialised to p = 3<br>in registers, control<br>points in a storage<br>buffer, f32 with cell-<br>local coordinates|||the CPU path, so<br>one oracle<br>covers both|pixel tables<br>(memory heavy)|



#### **Implementation conventions that serve both speed and readability** 

- The degree is a const generic ( `BSplineCurve<const P: usize>` ) on hot paths, so loop bounds are compile-time constants and the compiler can unroll them; a runtimedegree wrapper delegates to the generic code for the supported degrees (1 to 5). 

- Control points use a flat row-major `Vec<[f64; 3]>` ; the tensor gather of a (p + 1) x (q + 1) block is a small, cache-friendly copy. 

- No allocation in evaluation: basis arrays are `[f64; P + 1]` on the stack (or fixed `[f64; 6]` where const-generic array lengths are not yet usable on stable). 

- No `unsafe` . Bounds-check cost is handled by slicing the window of control points once per call, then iterating over the slice. 

- Every function cites its dossier in its doc comment ( `See docs/algorithms/basisfuns.md` ). 

**Honest limits.** The cost figures are standard asymptotic results; the real fastest variant for your CPU depends on cache and vector units, which is why A6 is optional and benchmark-gated, and why the dossier's Results section stores measured numbers with the machine's `cargo xtask env` block. 

**Other algorithms that need a dossier before code (same gate, same** **`/algo` procedure).** The B-spline table above is not the only numeric work in the guide; these follow the same rule. 

|ID|Algorithm|Guide<br>task|Reference oracle|
|---|---|---|---|
|N1|Newton projection onto<br>`f = c`|P1-06|Projection onto an exact implicit<br>sphere (<br>`x² + y² + z² - 1`),<br>where the true nearest point is<br>known; also bisection along the<br>gradient|



44 / 59 

|ID|Algorithm|Guide<br>task|Reference oracle|
|---|---|---|---|
|N2|Predictor-corrector section-curve<br>tracing|P1-07|Very fine grid sign-change<br>sampling compared with the traced<br>curve|
|N3|Coons patch plus Newton<br>sampling and fold check|P1-13|Patches on an exact sphere or<br>plane, where the surface and a fold-<br>free parameterisation are known|
|N4|Symbolic differentiation and<br>simplification|P1-02|Central finite differences and dual-<br>number differentiation at random<br>points|
|N5|Fit-error estimator, abs(f(S))<br>divided by the gradient norm|P1-15, P1-<br>16|Brute-force nearest-point distance<br>on a few patches (the guide’s slow<br>reference checker)|
|N6|Layout validity checks (edge-use<br>count, Euler characteristic)|P1-10|Hand-built small meshes with<br>known topology, including<br>deliberately broken ones|
|N7|STEP real-number formatter and<br>reference self-check|P1-19|Round trip through a tiny parser;<br>reals always contain a decimal point|



## 21. Verification before any algorithm is used 

Every algorithm must pass its row below before another module may call it. The oracle is a slow, obviously correct implementation living in the test code (for B-splines, the recursive Cox-de Boor definition). 

|Algorithm|Required tests (seeded, property-<br>based unless noted)|Tolerance|
|---|---|---|
|A1 span search|Returned span satisfies<br>`u_k <= u`<br>`< u_(k+1)`for random knots;<br>correct at the last knot (returns<br>the last non-empty span); with<br>repeated knots|exact (integer)|



45 / 59 

|Algorithm|Required tests (seeded, property-<br>based unless noted)|Tolerance|
|---|---|---|
|A2 basis values|Partition of unity; all values non-<br>negative; at most p + 1 nonzero;<br>equals the recursive oracle at<br>random parameters, at every knot,<br>and at both domain ends; degrees<br>1 to 5; valid knot vectors with<br>multiplicity up to p|1e-13 absolute|
|A3 derivatives|Equals central finite differences<br>at non-knot parameters; equals<br>the derivative-control-point result<br>(A13); orders above p return zeros|1e-6 relative to finite<br>difference; 1e-12 against A13|
|A4 evaluation|Polynomial reproduction: control<br>points sampled at the Greville<br>abscissae of a degree-p<br>polynomial reproduce it exactly;<br>affine invariance (translating or<br>scaling the control points moves<br>or scales the curve identically);<br>end-point interpolation for<br>clamped knots|1e-12|
|A5 grid evaluation|Equals independent A4 evaluation<br>at every grid point|1e-13|
|A6 uniform cubic<br>path|Equals A2 on 1,000,000 random<br>local parameters|1e-14|
|A7, A8 parameters<br>and knots|Parameters strictly increasing for<br>distinct points; every knot span<br>contains at least one parameter<br>(Schoenberg-Whitney); duplicate<br>points return a typed error, never<br>NaN|exact|



46 / 59 

|Algorithm|Required tests (seeded, property-<br>based unless noted)|Tolerance|
|---|---|---|
|A9, A10 least<br>squares|Data sampled from a spline with<br>the same knots is recovered;<br>residual of the normal equations is<br>small; banded Cholesky equals a<br>dense Cholesky on random<br>banded SPD matrices; the<br>conditioning guard triggers on a<br>deliberately singular case|1e-10 on control points; 1e-12<br>relative residual|
|A11 surface fit|Boundary control points are**bit-**<br>**identical**to the supplied curves<br>(the guide’s watertightness<br>requirement); corners<br>interpolated exactly; recovers a<br>known surface|exact for boundary; 1e-10<br>interior|
|A12 knot insertion|Curve shape unchanged after<br>insertion; control-point count<br>grows by exactly one|1e-13|
|A13 derivative<br>control points|Derivative curve equals A3 at<br>random parameters|1e-12|
|A14 GPU patch<br>evaluation|GPU f32 result agrees with the<br>CPU deterministic tier|1e-4 times the cell size (initial;<br>tighten with data)|



**Cross-implementation check.** In addition to the in-repo oracle, the values and first two derivatives of random splines are compared with an independent library (SciPy) through committed fixture files (Section 22). This catches a mistake that an oracle written by the same author could share. 

**Edge-case checklist** (every algorithm that touches knots or parameters): parameter exactly at the start and end; repeated interior knots at multiplicity 2 and p; minimal control count (n = p + 1); very uneven knot spacing (ratio 1e6); a single data point; collinear data; duplicate data points. 

**Performance verification.** Benchmark each variant against the oracle and the simpler variant at three sizes (small, typical, large) and record the results. Decision rule (provisional): keep the simpler variant unless the faster one wins by at least 1.5 times in a path that profiling shows is hot, with identical accuracy. 

47 / 59 

## 22. Reference fixtures from SciPy (dev-only) 

The guide’s Rust-first policy allows Python for dev-only tooling (ADR-001 exception, as for the FreeCAD check). The script below generates fixtures once; the Rust tests then read the committed JSON. **Claude must never type fixture numbers by hand;** they come only from running this script. 

Setup (once): `python -m pip install numpy scipy` . Run: `python tools/oracle/gen_bspline_fixtures.py` . 

##### **`tools/oracle/gen_bspline_fixtures.py`** 

```
# SPDX-License-Identifier: Apache-2.0
```

```
"""Generate B-spline reference fixtures with SciPy. Dev-only, never shipped.
```

```
Run from the repository root:
    python tools/oracle/gen_bspline_fixtures.py
Writes crates/tpms-fit/tests/fixtures/bspline_scipy.json
"""
import json
from pathlib import Path
```

```
import numpy as np
import scipy
from scipy.interpolate import BSpline
```

```
SEED = 20261214
rng = np.random.default_rng(SEED)
```

```
def make_case(degree: int, n_ctrl: int, repeated: bool) -> dict:
    """One random clamped spline on [0, 1] with 3D control points."""
    n_interior = n_ctrl - degree - 1
    interior = np.sort(rng.uniform(0.05, 0.95, n_interior))
    if repeated and n_interior >= 2:
        interior[1] = interior[0]  # a knot of multiplicity 2 (always <=
degree here)
    knots = np.concatenate([np.zeros(degree + 1), interior, np.ones(degree +
1)])
    control_points = rng.uniform(-10.0, 10.0, (n_ctrl, 3))
    spline = BSpline(knots, control_points, degree)
    random_u = rng.uniform(0.0, 1.0, 200)  # almost surely not on a knot
```

48 / 59 

```
    value_u = np.unique(np.concatenate([[0.0, 1.0], interior, random_u]))
    case = {
        "degree": degree,
        "knots": knots.tolist(),
        "control_points": control_points.tolist(),
        "value_u": value_u.tolist(),
        "value": spline(value_u).tolist(),
        "deriv_u": random_u.tolist(),  # derivatives are checked away from
knots
        "d1": spline.derivative(1)(random_u).tolist(),
    }
    if degree >= 2:
        case["d2"] = spline.derivative(2)(random_u).tolist()
    return case
cases = []
for degree in (1, 2, 3, 4, 5):
    for n_ctrl in (degree + 1, degree + 4, degree + 12):
        cases.append(make_case(degree, n_ctrl, repeated=False))
        if n_ctrl - degree - 1 >= 2:
            cases.append(make_case(degree, n_ctrl, repeated=True))
out = Path("crates/tpms-fit/tests/fixtures/bspline_scipy.json")
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(
    json.dumps(
        {"generator": "scipy", "scipy": scipy.__version__, "numpy":
np.__version__,
         "seed": SEED, "cases": cases},
        indent=1,
    )
)
print(f"wrote {len(cases)} cases to {out}")
```

The Rust test loads the JSON with `serde_json` , rebuilds each spline with its own code, and asserts values at 1e-12 and derivatives at 1e-10 (derivatives amplify rounding). Because Python prints floats with enough digits to round-trip exactly, no precision is lost in the file. If a SciPy call fails on your installed version, report the error with `/fix` rather than editing numbers by hand. 

49 / 59 

# Part E: Maximum Performance on Any Hardware 

_The goal is software that detects what it is running on, uses it well, and stays correct on a weak machine. The guiding rule:_ **_hardware may change how fast and how smoothly the app runs, never what the exported geometry is._** _Every number in this part is a provisional starting value to be replaced by measurements (Section 27)._ 

## 23. Hardware profile and performance plan 

At start-up the app builds a `HardwareProfile` , derives a `PerfPlan` from it, and the user can override any field in the Compute settings (guide Section 23). The same code runs in tests with a forced profile (Section 26). 

#### **What is detected** 

|Item|How|Notes|
|---|---|---|
|Logical cores|`std::thread::available_parallelism`|Respects Windows<br>processor-group and<br>affinity limits|
|Physical cores|A small system-information crate, for<br>example<br>`sysinfo`|New dependency: needs<br>your approval and a line in<br>the dependency policy<br>(guide Section 8) before<br>use|
|Total and<br>available RAM|Same crate|Re-read before large jobs;<br>free memory changes|
|CPU features|`std::is_x86_feature_detected!`(and the<br>ARM equivalent)|Needed for runtime SIMD<br>dispatch|
|GPU adapters|wgpu adapter enumeration: name, backend,<br>device type, limits, features|Already required by guide<br>task P0-16|



#### **What the plan contains, and what may vary by hardware** 

50 / 59 

|May vary with the hardware (changes speed<br>or preview quality only)|Never varies (would change results)|
|---|---|
|Worker thread count|Fit tolerance and spline resolution|
|Maximum concurrent patches (memory<br>cap)|Chunk partitioning used in any reduction<br>(fixed constants)|
|Preview resolution scale and tessellation<br>density|Summation order and algorithm variant in<br>the deterministic tier|
|GPU versus CPU for sampling, and which<br>adapter|Anything written to a STEP file|
|SIMD width and FMA, in the fast tier only|Tolerances in<br>`tol.rs`|



This separation is what makes contract C4 hold on every machine: a weak laptop produces the same bytes as a workstation, only later. 

#### **Starting tiers (provisional, replaced by** **`cargo xtask hw` measurements)** 

|Setting|Low|Mid|High|
|---|---|---|---|
|Typical machine|up to 4 logical cores, 8<br>GB RAM or less,<br>integrated or no GPU|6 to 10 cores, 16<br>GB, mainstream<br>GPU|12+ cores, 32 GB<br>or more, discrete<br>GPU|
|Worker threads while<br>the UI is active|logical minus 1 (at least<br>1)|logical minus 1|logical minus 2|
|Memory budget for<br>jobs|40 percent of available<br>RAM|50 percent|60 percent|
|Preview resolution<br>scale (range the<br>governor may use)|0.5 to 0.75|0.75 to 1.0|1.0|
|Preview tier started|Live (raymarch),<br>reduced steps|Live, then Mesh|Live, Mesh,<br>Fitted in parallel|
|Compute for sampling|CPU unless the<br>benchmark shows the<br>GPU is faster|GPU if faster|GPU|



51 / 59 

The benchmark rule behind the last row: **the GPU is used only if a short start-up benchmark shows it beating the CPU path on this machine.** Integrated GPUs and software adapters often lose, and the app should not pay transfer and compile costs to run slower. 

## 24. CPU strategy 

- **Parallelism.** One `rayon` pool sized from the plan. Parallelise across **patches** first (coarse and independent), then across rows inside a patch for grid evaluation. Never nest parallel loops so deeply that the thread count multiplies. Leave one core free while the UI is interactive. 

- **Determinism under parallelism.** Chunk boundaries are fixed constants (for example 16 rows), independent of thread count. Each chunk returns a partial result stored at its chunk index; partials are combined sequentially in index order. The thread-count matrix test (Section 18) proves it. 

- **SIMD.** The baseline x86-64 build only guarantees SSE2, and committed builds must not assume more (contract C3). The fast tier therefore uses runtime dispatch: detect AVX2 or AVX-512 (or NEON on ARM) once at start-up and call the matching kernel, with the scalar kernel always compiled and tested. Candidate mechanisms are `pulp` or `multiversion` , both already in the same family as the guide’s `wide` / `pulp` entry; choose between them with a benchmark and record it as decision D-018. The deterministic tier uses the scalar or non-fused vector kernel. 

- **Memory.** Process patch by patch and release buffers. Use per-thread scratch buffers created once per worker ( `rayon` ’s `for_each_init` pattern) so hot loops never allocate. Estimate bytes per patch as `samples x 3 coordinates x 8 bytes x a safety factor of 4` and set concurrent patches to `floor(memory budget / bytes per patch)` , so a low-memory machine slows down instead of failing. 

- **Cache.** Tile large loops so a tile’s working set fits in a conservative 256 KB of L2. The banded basis products touch only a 4 x 4 window of control points per sample, which is cache-friendly by construction; avoid strides that jump across rows. 

- **Layout.** Structure of arrays (separate x, y, z slices) for long batched evaluations where SIMD helps; array of structures ( `[f64; 3]` points) for control points, where the gather of a small window dominates. 

- **No hidden cost.** No `unsafe` , no fast-math (Rust does not enable it), no FMA in the deterministic tier. A faster allocator such as `mimalloc` is considered only if profiling shows allocation as hot, and then as a separate, approved dependency. 

52 / 59 

- **I/O.** The STEP writer builds output in a pre-sized `String` and writes through `BufWriter` ; no per-entity flushes. 

- **Profiling tools.** `criterion` for micro-benchmarks, `puffin` for in-app frame and job timing (as in the guide), and a sampling profiler such as `samply` or a Tracy build for whole-program profiles. Profile before optimising, always. 

## 25. GPU strategy 

- **Limits-driven kernels.** Read adapter limits at start-up and size workgroups from them (default 64; never above `max_compute_invocations_per_workgroup` or 

- `max_compute_workgroup_size_x` ). Split buffers so none exceeds `max_buffer_size` 

- or `max_storage_buffer_binding_size` . 

- **Keep each dispatch short.** On Windows a GPU task that runs for about two seconds can trigger Timeout Detection and Recovery, which resets the device. Split large jobs into many small dispatches targeting a few milliseconds each on weak GPUs, and treat device loss as a normal event (guide Section 22). 

- **Integrated and software adapters.** Integrated GPUs share system memory: use smaller buffers and the lower preview scale. A software adapter (WARP) counts as CPU-class, so compute runs on the CPU path instead. 

- **Precision.** f32 with cell-local coordinates; final f64 polish and all fitting on the CPU, exactly as the guide specifies. 

- **Frame-time governor.** A small controller keeps the preview at its frame budget (16 ms discrete, 33 ms integrated, from guide Section 24) by adjusting the resolution scale between the plan’s limits, using a moving average of recent frame times. It affects only the preview, never exported data. 

- **Memory.** wgpu reports limits but not free video memory, so start conservative, allow a user override, catch allocation failure, and retry at half size. 

- **Verification.** Every kernel passes the CPU conformance test (Section 21, row A14) on your GPU and on the software adapter. 

## 26. Testing low-end and high-end behaviour on one machine 

You cannot own every PC, so the plan is simulated first and real hardware second. 

**`cargo xtask check --hw low|mid|high`** forces the performance plan by setting `TPMS_HW_PROFILE` : 

53 / 59 

|Profile|Forced behaviour|
|---|---|
|`low`|2 worker threads, 2 GiB job-memory cap, CPU only,|
||scalar kernels (<br>`TPMS_SIMD=scalar`), preview scale|
||0.5|
|`mid`|6 threads, 8 GiB cap, GPU allowed, best SIMD|
|`high`|All logical cores, no cap, best SIMD, GPU preferred|



`check --full` runs the whole suite under `low` and `high` . **Pass condition: every golden hash is identical under both** , and functional tests pass. Timing is checked only in benchmarks, never in unit tests, because timing in unit tests makes them flaky. 

**`cargo xtask hw`** prints the detected profile and the plan chosen (12 lines at most). Add it to every performance report. 

**Real-hardware matrix (your lane).** Before each release candidate, run `cargo xtask golden` and `cargo xtask bench` on at least: your machine; one weaker PC or a low-core cloud VM; and, if you can reach one, a machine with a different GPU vendor. Record the results in `docs/hardware-matrix.md` : 

```
| Machine | Cores/RAM | GPU | Golden match | Fit cell (s) | Preview fps |
Notes |
```

**Making timings trustworthy on Windows:** plug in the power cable and use the same power plan; close other applications; let the CPU settle for a minute; run each benchmark at least three times and use the median; to emulate fewer cores for an experiment use the Windows `start /affinity` mask or a Job Object limit, and note that thermal throttling on laptops can distort long runs. 

## 27. Benchmarks, budgets, and regression gates 

**The benchmark suite (criterion, fixed seeds,** **`black_box` )** 

|Benchmark|Why it matters|
|---|---|
|`basis_funs_p3`(nanoseconds per call)|The innermost cost of every evaluation|
|`grid_eval_128x128`|Preview tessellation and fit-error evaluation|



54 / 59 

|Benchmark|Why it matters|
|---|---|
|`curve_fit_n64`,<br>`n256`,<br>`n1024`|Scaling of the banded solve|
|`surface_fit_16x16`,<br>`32x32`|One patch, the unit of parallel work|
|`newton_projection_1e5`|Tracing throughput|
|`step_write_1e5_entities`|Export speed|
|`patch_parallel_scaling`at 1, 2, 4, 8 threads|Speed-up curve and parallel efficiency|



**Baselines are per machine.** `benches/baseline.json` is keyed by a machine identifier (a hash of the `xtask env` block), because absolute times differ between PCs. A change that makes a benchmark more than 10 percent slower than the same machine’s baseline opens an issue automatically. 

**Scaling check (provisional):** patch-parallel fitting should reach at least 70 percent of ideal speed-up up to the number of physical cores. A lower figure means contention, false sharing, or a serial section, and is investigated before moving on. 

**Peak memory** is recorded for the full lattice job and compared with the memory plan, so an estimate error shows up in a benchmark, not as a crash on a customer’s PC. 

**The optimisation protocol (prevents premature micro-tuning and keeps code readable):** 

1. Measure and profile; name the hot spot. 

2. Change one thing. 

3. Re-run the benchmark and the golden hashes. 

4. Keep the change only if it beats the decision threshold in Section 21 and all tests pass; otherwise revert it. 

5. Record the result in the dossier Results section or the progress log. 

Performance numbers in guide Section 24 stay provisional until the first full benchmark run on real hardware replaces them. 

55 / 59 

# Part F: Token Budget, Checklists, and First Day 

## 28. Token budget tactics 

Your subscription limits are shared across chat and Claude Code, so tokens are the budget for the whole project. Every row is already built into a file above; this table is the reason each file exists. 

|Tactic|What it saves|Where it lives|
|---|---|---|
|Short always-on context<br>(<br>`CLAUDE.md`under 150 lines)|Paid in every request of every<br>session|Section 10|
|Path-scoped rules|Numerics, GPU, UI, and STEP<br>guidance load only when those<br>files are touched|Section 12|
|Guide split into per-section files<br>with an index|A task reads one section<br>(hundreds of words), not the<br>whole guide (tens of thousands)|Sections 4 and 9|
|One task per session,<br>`/clear`<br>between tasks|No carry-over of finished work<br>into the next request|Section 5|
|Plan of at most 10 lines before<br>any code|A wrong direction is caught for<br>the cost of ten lines|Section 13 (<br>`/task`)|
|Compact gate output, fail-fast,<br>trimmed reports|Errors cost tens of lines instead<br>of thousands|Section 15|
|First error only, three-attempts<br>rule|Stops cascades and retry loops|Sections 6 and 10|
|Search before opening, open<br>line ranges|Avoids reading whole files and<br>crates|`CLAUDE.md`token<br>discipline|
|Subagents for review|Review reading happens in a<br>separate context, and only the<br>findings return|Section 14|



56 / 59 

|Tactic|What it saves|Where it lives|
|---|---|---|
|No MCP servers|Their tool definitions would be<br>added to every request|Stage S0|
|Formatting by hook, not by<br>conversation|Style needs no tokens at all|Section 11|
|Hard-to-read output denied<br>(<br>`target/`)|Claude cannot wander into build<br>artefacts|Section 11|
|Algorithm dossier before code|A one-page decision instead of<br>rewriting a wrong<br>implementation|Part D|
|Commit at every green gate|A bad session costs one<br>`git`<br>`switch`, not a long recovery<br>thread|Section 13<br>(<br>`/wrapup`)|



**Model choice.** Use `/model` to pick a lighter model for routine implementation (field crate, tests, xtask, UI widgets) and a stronger one for the work where a mistake is expensive: the P1-00 layout experiment, the dossiers for A9 to A11, and hard debugging. Check the current model list and the usage cost of each in the Claude Code docs before deciding. 

**Habits that save the most:** 

- Refer to IDs and paths ( `P1-12` , `crates/tpms-fit/src/solve.rs:88` ) instead of describing things in sentences. 

- State the acceptance check in one line (“done when `cargo xtask check` passes and `golden` prints a hash for the gyroid cell”). 

- Keep `/compact` for the middle of a long task only, and give it instructions: _“keep the approved plan, public API, failing test, and decisions; drop everything else.”_ 

- Look at `/usage` at each phase gate and tighten whichever skill or rule the heaviest sessions used. 

**Anti-patterns that waste the most:** pasting whole files or full build logs; “look through the project and tell me what is wrong”; two tasks in one session; re-asking for the guide to be summarised; arguing with a wrong answer for many turns instead of restarting from the last commit. 

57 / 59 

## 29. Checklists 

**A. Before each task (you, 1 minute).** Previous task merged and logged. Branch created. `/clear` done. You know which guide task row you are about to name. You know whether this task has a human-only part and have it scheduled in your lane. 

**B. After each task (you, 2 minutes).** Re-run `cargo xtask check` and `cargo xtask golden` . Compare with Claude's quoted lines. Skim the diff for scope (does it match the plan Claude proposed?). If the task delivers a user-visible capability from `docs/purpose.md`, check its end-to-end workflow evidence. Do the human-only checks. Then `/wrapup` .

#### **C. When your result differs from what Claude reported.** 

1. Run `cargo xtask env` and compare with the environment block in Claude’s report (different toolchain, uncommitted changes, or a stale `target/` are the usual causes). 

2. Run `cargo clean -p <crate>` for the affected crate and repeat the gate once. 

3. If it still differs, run `cargo xtask report` and `/fix` with one line saying what differs. Do not accept “it worked for me”: with Claude Code it ran on your machine, so a difference is a real bug or a missing contract item. 

**D. When Claude drifts from the guide.** Type: _“Which guide section and task row justify this change?”_ If it cannot answer, run `git restore .` (it will ask permission), `/clear` , and restart with `/task <ID>` . If the guide is genuinely wrong or silent, fix the guide first, regenerate the split files, then continue. 

**E. When a gate is red and Claude keeps failing.** After the third attempt it must stop. Read its three-line summary, decide whether the task plan, the guide, or the tolerance is wrong, change that, and restart the task fresh. 

#### **F. Honest limits of this setup.** 

- Claude Code can still make mistakes. The gate, the oracles, the golden hashes, and your review are the safety net; none of them is optional. 

- Claude Code configuration syntax (permission rules, hook entries, frontmatter, argument placeholders) changes between versions. The file layout and the frontmatter field names above were checked against the current docs; verify rule and hook syntax with `/permissions` and `/hooks` after adding the files. 

- Crate names, algorithm numbers, performance tiers, and thresholds are starting points. The decision rule is always: measure on your machine, record it, then change the number. 

- Human-only checks (GPU behaviour, CAD import validity, installer runs, signing) cannot be delegated to Claude Code; it prepares evidence and you judge it. 

58 / 59 

## 30. The first day, as a script 

1. **S0.** Install the tools (guide Section 7), install Claude Code, sign in with your subscription, confirm `ANTHROPIC_API_KEY` is unset. Do not add MCP servers. 

2. **Create the repository** and add the legal files (guide Section 9). Create the folders from Section 8 of this document. 

3. **Copy the configuration files yourself** (do not ask Claude to write its own rules): `CLAUDE.md` (Section 10), `.claude/settings.json` without the hooks block (Section 

11), the six rules files (Section 12), the five skills (Section 13), the two subagents (Section 14), `rust-toolchain.toml` , `rustfmt.toml` , `.cargo/config.toml` , `.gitignore` , `.gitattributes` , `deny.toml` (Sections 16 and 17), `docs/algorithms/TEMPLATE.md` (Section 19), `docs/PROGRESS.md` and the INDEX 

template (Section 9). Commit as `chore: add Claude Code configuration` . 

4. **Start** **`claude` .** Run `/memory` , `/hooks` , `/permissions` , and type `/` to confirm the skills appear. 

5. **Export the guide to Markdown** , save it as `docs/guide/full.md` , and ask once: _“Split docs/guide/full.md into one file per H2 section named NN-slug.md using the section number, keep heading text unchanged, then create docs/guide/INDEX.md from docs/guide/INDEX.template.md.”_ Check the result, commit. 

6. **`/task P0-06`** (workspace and the `assert_close` helper). Say `go` after the plan. `/wrapup` . `/clear` . 

7. **`/task P0-07`** (xtask with the Section 15 contract and its seven acceptance tests). `/wrapup` . `/clear` . Now add the formatting hook block from Section 11. 

8. **Continue down the Phase 0 lane plan** (Section 3), running the loop in Section 5. Switch to the Phase 1 lane plan after the Phase 0 gate (Section 7). 

9. **Before the first B-spline task (P1-11),** run `/algo BasisFuns` , review the dossier, approve it, and generate the SciPy fixtures (Section 22). 

**What to bring back to this chat if you want revisions:** the first `cargo xtask report` you ever need, any `/fix` answer you disagree with, or any skill or rule that cost more tokens than expected (with the `/usage` figures). With those, the files above can be tightened with evidence instead of guesses. 

59 / 59 

