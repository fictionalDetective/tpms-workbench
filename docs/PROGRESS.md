# Progress

One line per finished task, newest last. **This file is the resume pointer** — a fresh
session reads its last 20 lines and nothing else about history.

| Date | Task | Note |
| --- | --- | --- |
| 2026-12-16 | P0-01 | Toolchain: rustc/cargo 1.100.1 (pinned toolchain + wasm32-wasip2, rustfmt, clippy), nextest 0.9.154, deny 0.22.3, cargo-about 0.9.3, sccache, Git 2.56.1, MSVC 2022 + SDK 26100, WiX v7 (guide says v4 — verify at P0-20), FreeCAD 26.3, RenderDoc, Claude Code 2.1.347 |
| 2026-12-16 | P0-02 | Public repo `fictionalDetective/tpms-workbench` (HTTP 200 unauthenticated); LICENSE (Apache-2.0 canonical, 11358 bytes), NOTICE, README, CONTRIBUTING (DCO + `-s`), CODE_OF_CONDUCT (Contributor Covenant 2.1), SECURITY, GOVERNANCE, PR template, 2 issue forms + config. Audit fixes: CoC enforcement contact filled in, SECURITY split into "enforced today" vs "planned", `docs/decisions/README.md` template added, forms given default `title` |
| 2026-12-16 | docs | Guide converted to Markdown and split into 47 section files + INDEX; pipeline doc at `docs/pipeline/full.md`; `AGENTS.md`; task cards P0-03..P0-10 |
| 2026-12-16 | P0-06 | 12-crate workspace, `cargo build --workspace` green; workspace lints (unsafe_code forbid, clippy all+pedantic); clippy `-D warnings` green |
| 2026-12-16 | P0-03 | `rust-toolchain.toml` (1.100.1), `rustfmt.toml`, `clippy.toml`, `.editorconfig`, `.gitattributes`; `cargo fmt --check` green |
| 2026-12-16 | P0-04 | `deny.toml` v2: permissive allowlist, advisories, source pinning, wildcard ban. Verified both directions - clean tree exit 0; a GPL-3.0 path crate exits 4 with `error[rejected]` |
| 2026-12-16 | P0-07 | `cargo xtask check` gate: PASS/FAIL per stage, 40-line error cap, full log at `target/xtask/check.log`, exit 1 on failure, `--quick` replays `last-fail.txt`, `--full` adds deny+doc, `ci` alias. 10 tests cover the output contract. Verified: clean tree 5 stages PASS; injected clippy warning to FAIL + exit 1 |
| 2026-12-16 | P0-09 | `cargo xtask spdx` stage: reads `git ls-files -z`, so only tracked `.rs` files are walked; reports 20 paths max then a count. Verified: header removed from one file -> FAIL naming the path, exit 1 |
| 2026-12-16 | P0-10 | `xtask/tests/architecture.rs`: allowed local edges enforced as a test, binaries import-banned. Verified: `tpms-step -> tpms-field` fails with "tpms-step must not depend on tpms-field (allowed: tpms-brep)". Parser bug caught by its own tests (`unquote` trimmed quotes before whitespace) |
| 2026-12-16 | P0-08 | `.github/workflows/ci.yml` on `windows-latest`: pinned 1.100.1 with both targets, rust-cache keyed on `rust-toolchain.toml`, nextest+cargo-deny via install-action, one step `cargo xtask ci`. Verified: push run success in 45-46s with no annotations; PR #1 carrying a deliberate clippy warning failed with `FAIL clippy` / `gate: FAIL (1 of 6 stages)`, then closed unmerged |
| 2026-12-16 | repo | `gh` 2.106.1 installed and authed as `fictionalDetective` (keyring, scopes repo+workflow); description and six topics set and read back via API |
| 2026-12-16 | P0-05 | Decision records `docs/decisions/D-001-rust-first.md`, `D-002-license-policy.md`, `D-003-direct-field-tracing.md`: one page each, alternatives rejected stated. D-003 records the §17.1-17.5 pipeline and its fallback (finer patch grid, never a mesh). §5 vs §9.5 directory discrepancy resolved to `docs/decisions/` and documented |
| 2026-12-16 | P0-11 | `tpms-app`: eframe/egui 0.38.1 (wgpu ^30, pinned in `[workspace.dependencies]`), menu bar, status bar, About dialog, central placeholder. Verified by Win32 probe on debug and release: 1280x800 client, `WM_GETMINMAXINFO` min track 976x679, resize applied, `WM_CLOSE` exit 0, no console window in release (13.7 MB). `deny` failed on `epaint_default_fonts` (OFL-1.1 + Ubuntu-font-1.0) -> allowed and recorded as D-002 Amendment 1. egui 0.38 API differs from 0.2x: `App::ui`, `egui::Panel` |
| 2026-12-16 | P0-12 | Dock layout (§27): `egui_dock` 0.23.0 + serde/serde_json; Parameters left 280 px, Viewport centre, Jobs/Log across the bottom 220 px; View menu re-opens panels, Reset layout; window minimum 1100x700. Added `cargo xtask fix` (the fmt stage only checks) and made a green gate delete `target/xtask/check.log`. Verified: layout restored across a restart after swapping two stored tabs (so the file is read, not overwritten), a corrupt stored layout falls back to default with exit 0, screenshots match §27 |
| 2026-12-17 | P0-13 | Theme (§31): `theme.rs` with colour-role palettes (dark/light), 4 px spacing grid, radii 4/8, type scale 11-24, bundled Inter + JetBrains Mono (OFL-1.1, hashes in `assets/fonts/README.md`, listed in `NOTICE`, D-002 Amendment 2); View > Theme follows system or overrides, persisted as `theme_preference_v1`. Contrast is a unit test over every role x backdrop: worst text 5.67 dark / 5.23 light (floor 4.5), worst control boundary 3.32 / 3.28 (floor 3.0). System-following proven by unit test (OS Dark and Light both resolve correctly) and live probe (OS dark -> dark). Probe switched to `PrintWindow(PW_RENDERFULLCONTENT)` after a desktop capture caught an unrelated foreground window |
| 2026-12-17 | P0-14 | Windows identity: `build.rs` generates the `.rc` (version from `CARGO_PKG_VERSION`) and compiles it via `embed-resource` 3.0.12; manifest (PerMonitorV2, longPathAware, activeCodePage UTF-8, asInvoker); 6-frame icon generated by `assets/make_icon.py` plus 64x64 RGBA window icon. Verified from the PE: manifest/version/icon resources present, version info strings correct, running window DPI context is PerMonitorV2, `WM_GETICON` non-zero, crisp at 100% and at egui zoom 150%/200%. Two-monitor DPI change not exercisable here (single 96-DPI monitor): open manual check |

## Open items

- DCO GitHub App must be enabled on the repository by the owner — it is not a workflow
  file, so `CONTRIBUTING.md` is the only thing enforcing sign-off until it is on.
- Defender exclusions for `target\`, `~\.cargo`, sccache cache - needs an elevated shell.
- sccache 0.21.0 crashed once (`0xc0000409`) and served a truncated `.rmeta`, which made
  five crates fail with `only metadata stub found`. Deleting
  `%LOCALAPPDATA%\Mozilla\sccache` fixed it. Watch for a repeat; a machine-wide
  `RUSTC_WRAPPER` is set in the user environment, so it affects every Rust build here.
- WiX v7 installed vs WiX v4 in the guide. Resolve at P0-20, record as a decision.
