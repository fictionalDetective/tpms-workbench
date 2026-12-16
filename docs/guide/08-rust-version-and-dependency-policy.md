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


versions published within a minimum number of days. Turn it on with a cooldown of a few days as a cheap supply-chain safeguard; read the Cargo documentation for the exact setting name. Run a weekly automated dependency-update PR (Dependabot or Renovate) that goes through the same CI and `cargo deny` gate as any other change. Rust 1.100 also adds a Cargo warning for unused dependencies, which you should treat as a CI failure.

**Version skew rule:** `wgpu` , `egui` , `eframe` , and `egui-wgpu` must be upgraded together in one PR, because they depend on each other's exact versions (risk R6).
