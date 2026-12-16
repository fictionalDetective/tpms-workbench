## 46. Quality gates and release checklist

**Every pull request:** format, clippy with warnings denied, unit and property tests, `cargo deny` , SPDX headers, dependency-direction test, docs build, and one reviewer.

**Every nightly:** full test suite, CPU-versus-GPU conformance on a real GPU, benchmarks against baseline, fuzzing for a fixed time, and the FreeCAD validation job.

#### **Every release:**

1. Update the version, changelog, and `NOTICE` ; regenerate `THIRD-PARTYLICENSES.html` and the SBOM.

2. Run the full nightly suite on the release commit.

3. Update the interop matrix with results from the actual release artifacts.

4. Build with `cargo xtask dist` in CI from the tag (never from a developer machine), then sign.

5. Run the sandbox lifecycle test: fresh install, upgrade from the previous release, uninstall.

6. Publish a release candidate and let it soak for about three days before the final tag.

7. Publish release notes (including known issues and plugin API changes), the winget manifest update, and the update feed.

8. **Hotfix path:** branch from the release tag, minimal fix, same checks, patch version bump.
