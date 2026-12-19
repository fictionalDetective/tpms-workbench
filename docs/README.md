# TPMS Workbench

A Windows-first desktop application for designing, validating and exporting triply
periodic minimal surfaces (TPMS) as CAD geometry.

Given a surface family (gyroid, Schwartz P, diamond, and point- and space-group
symmetries thereof), the workbench builds a field, traces the level set, fits it with
B-splines, sews a B-rep and writes STEP AP242 - directly from the field, never through
an intermediate mesh.

**Status: Phase 1, geometry spike in progress.** The workspace, the gate and the
installer tooling work, and `cargo run -p tpms-app` opens the application shell - a
window with a menu bar, a dock layout and a status bar. P1-00 has validated the patch
layout in a throwaway prototype (see the report in this book); the Rust geometry
crates are being built. There is no viewport and no geometry in the product yet, so
do not expect a working workbench in this tree until Phase 1 closes.

## What is in this book

- **[Progress](PROGRESS.md)** - one line per finished task; the resume pointer.
- **[Purpose, scope and traceability](purpose.md)** - the v0.1 product capabilities,
  with guide/task traceability and acceptance gates.
- **[Decision records](decisions/index.md)** - every decision that constrains the
  code, with context, consequences and rejected alternatives.
- **Task records** - one card per unit of work: goal, change, acceptance evidence and
  the decisions taken inside the task.
- **[Development guide](guide/INDEX.md)** - the specification this project is built
  from, split by section.

A user guide, a plugin guide and a protocol reference arrive with the phases that
create those surfaces (Phase 2 onwards); this skeleton reserves their place.

## Building it

The book is an [mdBook](https://rust-lang.github.io/mdBook/) built from `docs/`:

```powershell
cargo xtask docs        # mdbook build docs -> docs/book
```

The `docs` workflow (`.github/workflows/docs.yml`) builds the same book on every pull
request and deploys it to GitHub Pages from `main`.

## Source, licence and contributing

- Source: <https://github.com/fictionalDetective/tpms-workbench>
- Licence: Apache-2.0 - see `LICENSE` and `NOTICE` in the repository.
- Contributions: `CONTRIBUTING.md`. Commits are signed off (`git commit -s`) under the
  Developer Certificate of Origin, and the gate (`cargo xtask check --full`) must be
  green.
