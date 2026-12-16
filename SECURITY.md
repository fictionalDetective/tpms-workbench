# Security policy

## Supported versions

Nothing is released yet. The project is pre-alpha and there is no supported release
line; fixes land on `main` only. This section will gain a table at the first tagged
release.

## Reporting a vulnerability

Do **not** open a public issue.

Use GitHub's private reporting:
<https://github.com/fictionalDetective/tpms-workbench/security/advisories/new>

Include, if you can:

- affected commit or version,
- what an attacker gains, and what they need to start,
- the smallest reproduction you have,
- whether the issue is in the core crates, the plugin host, or the installer.

## What to expect

| Stage | Target |
| --- | --- |
| Acknowledgement | 7 days |
| Initial assessment | 14 days |
| Fix or mitigation plan | 30 days for confirmed issues |

There is no bug bounty. Credit is given in the advisory unless you ask otherwise.

## Scope

The workbench opens untrusted input: project files, plugin bundles, and STEP files
written by other tools. In scope:

- memory safety in any parser (project file, plugin manifest, STEP input),
- arbitrary code execution through the WASM plugin sandbox,
- path traversal in project or export handling,
- privilege issues in the Windows installer.

Out of scope: denial of service through a deliberately huge project file on a machine
the attacker already controls; anything requiring a modified local build.

## Hardening already in the tree

- `unsafe_code` is forbidden workspace-wide.
- Plugins run sandboxed as `wasm32-wasip2` components with a capability-limited host.
- Network access is not enabled in the plugin host by default.
- `cargo deny check advisories` runs in the gate.
