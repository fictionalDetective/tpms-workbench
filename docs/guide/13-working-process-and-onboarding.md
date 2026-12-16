## 13. Working process and onboarding

**Rhythm:** a weekly 30-minute planning and review meeting (or a written update if you work solo), a demo at the end of every phase, and a fortnightly review of the decision log and risk register.

**New contributor on day one:** clone, run `cargo xtask ci` , read ADR-001 to ADR-004 and the architecture page, pick a task labelled `good first issue` . Keep labels simple: `area/field` , `area/fit` , `area/ui` , `area/installer` , `area/plugins` , `kind/bug` , `kind/feature` , `good first issue` , `needs-decision` .

**Reviewer checklist:** Does it have a test? Does it change an API or file format (then it needs an ADR)? Does it add a dependency (license and maintenance checked)? Can a numeric failure panic? Is output deterministic?

### Working effectively with an AI coding assistant on this project

Since this project is likely to be built partly with Claude Code, set it up so the assistant helps rather than drifts:

1. **Keep a** **`CLAUDE.md` at the repo root** with the build and test commands ( `cargo xtask ci` ), the crate dependency direction, the engineering policies of Section 20, and the rule that new dependencies need a license check.

2. **Give it one task ID at a time** (for example "implement P1-06 as specified in the guide") and require tests first.

3. **Review every diff** , especially numerics and `unsafe` blocks, and never accept a change that has not passed `cargo xtask ci` .


4. **Do not let it make design decisions silently.** For anything in the decision log, ask for options and trade-offs, run the experiment yourself, and record the result.

5. **Validate geometry independently.** Anything that touches STEP validity or fit error should be checked against FreeCAD and the numerical volume, not just against the assistant's own tests.

6. **Keep sessions focused:** one crate or one task per session, with the relevant sections of this guide pasted in or referenced from the repo.


_Prove the whole delivery chain (build, test, install, upgrade, uninstall, release) with an empty application before writing real geometry code._
