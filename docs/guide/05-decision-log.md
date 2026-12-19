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
