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
