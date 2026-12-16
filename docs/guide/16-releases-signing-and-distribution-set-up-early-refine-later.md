## 16. Releases, signing and distribution (set up early, refine later)

1. **Release workflow:** on a version tag, build x64, run `cargo xtask dist` , generate `THIRD-PARTY-LICENSES.html` with `cargo-about` and an SBOM with `cargo-`

`cyclonedx` , and attach everything to a GitHub Release.

2. **Code signing:** unsigned installers trigger SmartScreen warnings. Options: a standard or EV certificate, Azure's trusted signing service, or SignPath Foundation (free signing for qualifying open-source projects; check current eligibility). Wire signing into `xtask` , with secrets held in GitHub Actions.

3. **winget:** write a manifest template under `installer/winget/` and submit your first release to the winget-pkgs repository; automate later with a workflow.

4. **Auto-update:** evaluate Velopack versus `self_update` against GitHub Releases. Whichever you choose, updates must verify signatures. Defer implementation until v0.1.

5. **Provenance:** enable GitHub build attestations for release artifacts.


_The riskiest work in the project. The overview comes first, then the detailed design of each geometry crate, the task table, and the exit criteria._
