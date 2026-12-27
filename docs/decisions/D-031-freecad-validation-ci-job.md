# D-031: FreeCAD 26.3 validation script and CI job for STEP exports

- **Status:** accepted (approved by the user with `Go` on 2026-12-27,
  continuing P1-22 and accepting the proposed runner arrangement)
- **Date:** 2026-12-27
- **Deciders:** project maintainer
- **Guide:** §18.7 validation harness; §18.8 P1-22; §20 STEP and B-rep rules;
  pipeline §18 CAD validation conventions
- **Related:** D-028 (STEP writer core), D-029 (STEP B-rep entities and product
  structure), D-030 (`insta` snapshots and determinism gate), N7, N8, P1-20,
  P1-21, P1-22, P1-23, P1-24

## Context

P1-20 validated the synthetic curved-face solid manually in a local Windows
FreeCAD 26.3.0 install, and P1-21 pinned the complete AP242/AP214 exports as
`insta` snapshots. Neither task committed a FreeCAD validation script or a CI
job. P1-22 requires both and its acceptance is that CI fails on an invalid
solid.

The validation harness (guide §18.7) says the FreeCAD import script is a
dev-only Python script run with FreeCAD's command-line executable: read the
STEP file, assert the shape is valid, has exactly one solid and positive
volume, and run FreeCAD's shape check. The pipeline allows Python for dev-only
tooling (ADR-001 exception), as with the existing `tools/oracle` generators.

CI must run on ephemeral GitHub-hosted runners that do not ship FreeCAD. The
runner and FreeCAD install therefore have to be pinned and reproducible, and
they should match the FreeCAD 26.3.0 release already used for local P1-20
evidence rather than an unpinned distro package.

## Decision

Add a `freecad` job to `.github/workflows/ci.yml` on `ubuntu-24.04`, install
official FreeCAD 26.3 headlessly from its checksum-pinned Linux x86_64
AppImage, generate the synthetic curved-solid AP242 and AP214 files with a
dev-only example, and validate them with a committed FreeCAD Python script.

In practice:

- **CI job** - `.github/workflows/ci.yml` gains a `freecad` job parallel to
  `gate`, triggered by the workflow's existing `push` (main), `pull_request`
  and `workflow_dispatch` events. It uses `ubuntu-24.04` (not the moving
  `ubuntu-latest` label), Rust `1.100.1` for the fixture generator, and the
  official FreeCAD 26.3 Linux x86_64 AppImage from the `26.3` GitHub release.
  The job verifies the AppImage SHA-256
  `e2028091b1e4168ce75f62f49e9a6694932f7865911a712efed1368ee96c39b2`,
  extracts it with `--appimage-extract` (no FUSE), and runs the extracted
  `freecadcmd` directly with `QT_QPA_PLATFORM=offscreen`.
- **Current-writer fixtures** - a dev-only example,
  `crates/tpms-step/examples/export_validation_fixtures.rs`, writes
  `curved-ap242.step` and `curved-ap214.step` from `write_step` and the shared
  synthetic curved-solid fixture in `crates/tpms-step/tests/support/mod.rs`.
  CI generates the files immediately before validation, so a writer
  regression cannot pass by validating stale committed STEP files. The
  fixture module is shared with the P1-20/P1-21 integration tests and does
  not change their outputs.
- **Validator** - `tools/freecad/validate_step.py` runs inside FreeCAD's
  Python via `freecadcmd tools/freecad/validate_step.py -- FILE [FILE ...]`.
  It requires a readable file whose top-level shape is `Solid`, has exactly
  one solid, is valid and closed, has positive finite volume, and has a clean
  `Shape.check(True)` result (an exception from the check is a failure). It
  prints one JSON `FREECAD_VALIDATION` record per file plus a pass/fail summary
  and exits nonzero on any invalid file. Because `freecadcmd` exits `0` for
  unhandled Python exceptions, the script catches errors and converts them
  into explicit exit codes; it also flushes output because `sys.exit` bypasses
  Python's normal shutdown flush under FreeCAD.
- **Negative-path proof** - the script's `--self-test` mode validates a
  FreeCAD-generated box (must pass), an open shell wrapped into an invalid
  solid (must be rejected), and an invalid STEP file exported and re-read
  through the real file path (must be rejected). The CI job runs this mode
  before validating the two fixtures, so a validator that accepts invalid
  solids fails CI.
- **Scope** - P1-22 adds dev-only validation infrastructure only: no change
  to `write_step`, no new Rust dependency, no production Python dependency,
  no shipped export UI/CLI, and no volume comparison against an independent
  numerical oracle (P1-23) or commercial-CAD matrix (P1-24).

## Consequences

- Every push/PR/dispatch CI run now exercises the current Rust STEP writer
  through real FreeCAD, headless and reproducible, and fails if the solid is
  invalid, unreadable, open or not a single positive-volume solid.
- The CI FreeCAD version matches the local P1-20 evidence (`26.3.0`) and is
  pinned by release tag and AppImage checksum; no package-manager version
  drift is possible without an explicit workflow edit.
- The job adds a FreeCAD AppImage download (about 767 MB) and extraction per
  run; no cache is required by the task, and the job is independent of the
  Windows `gate` job.
- The validator's self-test guards the failure path itself, not only the
  happy-path fixtures.
- FreeCAD validation remains library/fixture-level evidence for the synthetic
  curved solid. Real gyroid/Schwarz P sheet validation, numerical volume
  agreement and commercial CAD checks remain later tasks.

## Alternatives rejected

| Alternative | Why it lost |
| --- | --- |
| Install a distro FreeCAD package on the runner | Version is not pinned to the locally validated 26.3.0 release and varies with runner image apt state. |
| Run the FreeCAD job on `windows-latest` | Same release is available, but the Ubuntu runner is cheaper and the AppImage runs headlessly without an installer; the exact Linux 26.3.0 binary was verified against the same fixtures in a local Ubuntu 24.04 environment. |
| Validate the committed `insta` snapshot payloads by parsing `.snap` files | Couples the CAD job to snapshot metadata instead of the writer's live output; generating from the example is simpler and fails on writer regressions. |
| Commit fixed `.step` fixtures and validate those | Stale fixtures could stay valid after the writer changes, unless a separate equality test duplicates the snapshot gate. |
| Put FreeCAD validation inside `cargo xtask check` | FreeCAD is not installed on every developer machine or in the existing Windows gate job; a separate CI job keeps the local gate dependency-free. |
| Raise an exception from the validator on failure | `freecadcmd` exits `0` for unhandled Python exceptions, so CI would pass on invalid solids. |
| Test only valid fixtures without a negative path | Would not demonstrate P1-22's "CI fails on an invalid solid" condition. |
| Add Python as a runtime dependency or ship the script in the app | The validation script is dev-only tooling (ADR-001 exception); the product remains Rust. |

## Approval

Approved by the user with `Go` on 2026-12-27 following the P1-22 proposal.
Implementation, local Windows and Ubuntu 24.04 FreeCAD evidence, CI run
results and live-site verification are recorded in
[`docs/tasks/P1-22.md`](../tasks/P1-22.md).
