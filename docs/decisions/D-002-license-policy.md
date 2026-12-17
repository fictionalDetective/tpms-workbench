# D-002: Licence and dependency policy

- **Status:** accepted
- **Date:** 2026-12-16
- **Deciders:** project maintainer
- **Guide:** §9.4 (`deny.toml`), §9.5 (ADR-002)

## Context

The repository is public and Apache-2.0. Users will embed exported geometry in their own
products, so the project's licence must not restrict what they can do with their
designs. Plugins will be third-party code, and the dependency tree will grow into the
hundreds of crates during Phases 1–3.

A licence policy enforced by attention fails quietly: nobody re-reads the tree after a
transitive bump.

## Decision

The project is **Apache-2.0**. Every `.rs` file begins with
`// SPDX-License-Identifier: Apache-2.0`, checked by `cargo xtask spdx`.

Dependencies are restricted to an allowlist in `deny.toml`, enforced by
`cargo deny check` in `cargo xtask check --full` and in CI:

- **Allowed:** Apache-2.0, Apache-2.0 WITH LLVM-exception, MIT, MIT-0, BSD-2-Clause,
  BSD-3-Clause, ISC, Zlib, Unicode-3.0, Unicode-DFS-2016, MPL-2.0, CC0-1.0, BSL-1.0,
  and the two font licences added in Amendment 1.
- **Denied:** GPL-2.0, GPL-3.0, AGPL-3.0 — they would relicense the product.
- **LGPL:** reviewed case by case, with the reasoning written into the pull request.
  Static linking in Rust makes LGPL awkward, so the default answer is no.
- **Sources:** crates.io only. Unknown registries and unknown git sources are denied.
- **Wildcards:** denied. Every dependency is pinned to a real version.

Adding a licence to the allowlist is a change to this record, not a one-line diff.

## Consequences

- Some crates are simply unavailable. When that costs a week of work, the answer is to
  find another crate or write the 200 lines, not to relicense the project.
- A transitive dependency changing licence fails CI before release, not after.
- MPL-2.0 is file-level copyleft: files we modify from an MPL crate must keep their
  notices. This is acceptable because we do not modify them in place.
- The allowlist will need upkeep: it started with the guide's eight entries plus the
  handful this toolchain actually pulls in.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| MIT | Weaker patent grant; for a geometry tool with commercial users, Apache's explicit grant matters |
| Dual MIT/Apache-2.0 | Extra bookkeeping for a project with no library consumers yet; revisit when `tpms-plugin-sdk` is published |
| Permissive-only (drop MPL) | Excludes useful crates for no practical gain; MPL's file-level copyleft does not reach our code |
| Per-dependency review without a gate | The failure mode is silent and arrives months later, in a release |

## Amendment 1 — font asset licences (2026-12-16, P0-11)

The first GUI dependency appeared with P0-11, and the gate rejected it immediately:

```
error[rejected]: failed to satisfy license requirements
  epaint_default_fonts v0.38.1
  license = "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0"
```

`epaint_default_fonts` is data: the Ubuntu-Light and NotoEmoji fonts egui renders text
with. Both font licences are permissive and impose no condition on the surrounding
program — but **OFL-1.1 requires the licence text to travel with the fonts**. So:

- `OFL-1.1` and `Ubuntu-font-1.0` are added to the allowlist, with that reason in
  `deny.toml` next to them so the next reader does not have to rediscover it.
- Both font licence texts must ship in `THIRD-PARTY-LICENSES.html` at P0-20. A licence
  check that passes while the artefact ships the font without its licence is a false
  pass, and this paragraph is the reminder P0-20 has to satisfy.

No other entry changed. The allowlist invokes `unused-allowed-license = "allow"`
because it is a policy list, not an inventory: it deliberately keeps allowances
(MPL-2.0 today) that nothing currently uses.

## Amendment 2 — bundled font files (2026-12-16, P0-13)

§31 asks for one bundled UI sans-serif and one monospace. `tpms-app` now embeds Inter
(variable) and JetBrains Mono (Regular), both `OFL-1.1` (already allowed above). These
are font files in `crates/tpms-app/assets/fonts/`, not crates, so `cargo deny` never
sees them; they are listed in the root `NOTICE` with their copyright lines, and their
licence texts sit beside them. P0-20 must include **four** font licence texts in
`THIRD-PARTY-LICENSES.html`: Ubuntu-Light and NotoEmoji (Amendment 1) plus Inter and
JetBrains Mono (this amendment).
