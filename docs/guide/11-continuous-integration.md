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
