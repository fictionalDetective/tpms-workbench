# Windows installer (P0-20)

`installer/tpms-workbench.wxs` is the WiX v7 source for the per-machine MSI. It is not
built by the gate; `cargo xtask dist` builds it together with the release binary, the
staged files and the portable ZIP:

```
cargo xtask dist
cargo xtask dist --version 0.2.0     # override ProductVersion for upgrade tests (P0-23)
```

Outputs under `target/dist/` (git-ignored):

| File | What it is |
| --- | --- |
| `THIRD-PARTY-LICENSES.html` | Licence texts for every linked Rust crate plus the four compiled-in fonts (D-002) |
| `TPMS-Workbench-<version>-x64/` | Staged files: `tpms-app.exe`, `LICENSE`, `NOTICE`, `THIRD-PARTY-LICENSES.html` |
| `TPMS-Workbench-<version>-x64.msi` | Per-machine installer (x64) |
| `TPMS-Workbench-<version>-x64.msi.sha256` | SHA-256 checksum of the MSI (P0-21) |
| `TPMS-Workbench-<version>-x64-portable.zip` | The staged folder zipped; no install needed |
| `TPMS-Workbench-<version>-x64-portable.zip.sha256` | SHA-256 checksum of the portable ZIP (P0-21) |

## Checksums (P0-21)

`cargo xtask dist` writes `<artifact>.sha256` beside the MSI and the portable ZIP, one
line in `sha256sum` format (`<64 lowercase hex>  <file name>\n`). Verify in PowerShell
(or compare with `certutil -hashfile <file> SHA256`):

```powershell
foreach ($f in 'TPMS-Workbench-<version>-x64.msi', 'TPMS-Workbench-<version>-x64-portable.zip') {
    $line = (Get-Content "target\dist\$f.sha256" -Raw).Trim().Split('  ')
    $ok = (Get-FileHash "target\dist\$f" -Algorithm SHA256).Hash.ToLower() -eq $line[0]
    "$f : $ok"
}
```

Checksums prove the file is intact and matches the published sidecar; they are not a
signature (the sidecar travels with the artifact, and anyone can regenerate both).

## Identity (never change)

| Field | Value |
| --- | --- |
| UpgradeCode | `7F47D505-9C84-4423-B023-94BC930A5512` |
| Product name | `TPMS Workbench` |
| Manufacturer | `TPMS Workbench authors` |
| Install folder | `%ProgramFiles%\TPMS Workbench` |
| Component `InstalledDocuments` GUID | `98D8CB03-EED0-430E-857E-D958233C948A` |
| ProgId | `TPMSWorkbench.Document` (`.tpms`, open verb) |

The UpgradeCode ties every future version to this product: `MajorUpgrade` uses it to
find and replace the previous install. Changing it would make new versions install side
by side with the old one instead of upgrading it.

## What the installer does

- Installs one feature, `Main`, containing `tpms-app.exe` and the three documents
  (`LICENSE`, `NOTICE`, `THIRD-PARTY-LICENSES.html`), all under `%ProgramFiles%\TPMS Workbench`.
- Adds a Start Menu shortcut (`TPMS Workbench`) in a folder of the same name.
- Registers the `.tpms` extension (`TPMSWorkbench.Document`, `application/x-tpms`) with
  an `open` verb running `tpms-app.exe "%1"`. The app ignores arguments it does not know;
  `--cpu-only` and `--smoke-test` are the two flags it reads, so opening an associated
  file starts the app normally.
- The application never writes into its install directory; user settings live in
  `%APPDATA%\TPMSWorkbench`, logs and crash dumps in `%LOCALAPPDATA%\TPMSWorkbench`.
- Uninstall: Apps and Features shows the entry (no Modify or Repair, `ARPNOMODIFY`).
  The Maintenance dialog's Remove path goes through `RemoveUserDataDlg`, which asks
  whether to delete the current user's settings and logs. The box is cleared by default,
  so a silent uninstall (`msiexec /x <msi> /qn`) keeps user data. Deleting it runs an
  immediate custom action from the Exit dialog's Finish button, elevated as the invoking
  user, so it only removes that user's `%APPDATA%\TPMSWorkbench`,
  `%LOCALAPPDATA%\TPMSWorkbench` and the pre-P0-19 `%APPDATA%\TPMS Workbench`; failures
  are ignored.

## UI

The UI is the standard `WixUI_InstallDir` flow (Welcome, Licence, Install folder,
VerifyReady, Progress, Exit), reproduced in `tpms-workbench.wxs` as `TPMSWorkbenchUI`
so the Remove path can insert `RemoveUserDataDlg` before VerifyReady. The licence shown
is `installer/license.rtf` (short Apache-2.0 notice; the full text is installed as
`LICENSE`).

## Toolchain (WiX v7)

WiX v7.0.1 is what we build with (the guide's examples are v4 syntax; the v4 schema is
unchanged). One-time setup per machine:

```
wix eula accept wix7
wix extension add WixToolset.UI.wixext
```

- WiX v7 requires the OSMF EULA to be accepted before any command works (`WIX7015`).
- The UI elements live in the `WixToolset.UI.wixext` extension; `xtask dist` passes
  `-ext WixToolset.UI.wixext`.
- `wix` must be on `PATH`, or set the `WIX` environment variable to `wix.exe`.
- `cargo-about` (0.9.x) must be installed (`cargo install cargo-about`); the crate list
  comes from `Cargo.lock` and `about.toml`, which mirrors the `deny.toml` allowlist.
  `xtask dist` renders `installer/licenses.hbs`, then replaces the
  `<!-- FONT-LICENCE-TEXTS -->` marker with the four font licence texts.

## Checking a build without administrator rights

```
wix msi validate target\dist\TPMS-Workbench-<version>-x64.msi
msiexec /a target\dist\TPMS-Workbench-<version>-x64.msi /qn TARGETDIR=%TEMP%\tpms-extract
```

`wix msi validate` runs the ICE checks (`ICE43`/`ICE57` are why the Start Menu shortcut
is advertised and why the document component has an explicit GUID). The administrative
install (`msiexec /a`) extracts the payload without touching the machine.

## Live install/uninstall (needs an elevated shell)

PowerShell (use `%TEMP%` instead of `$env:TEMP` in cmd.exe; `%TEMP%` is passed literally
by pwsh, which makes msiexec fail with "Error Opening Installation Log File"):

```
msiexec /i "target\dist\TPMS-Workbench-<version>-x64.msi" /l*v "$env:TEMP\tpms-install.log"
msiexec /x "target\dist\TPMS-Workbench-<version>-x64.msi" /l*v "$env:TEMP\tpms-uninstall.log"
```

Then check: Apps and Features entry, Start Menu shortcut, `.tpms` association
(`assoc .tpms`, `ftype TPMSWorkbench.Document`), `%ProgramFiles%\TPMS Workbench`
contains the four files, and after uninstall the folder and shortcut are gone. Run the
uninstall once interactively to see `RemoveUserDataDlg` and once silently to confirm
user data survives.

## Clean-machine lifecycle test (P0-22)

`tpms-app.exe --smoke-test` opens the real 1280x800 window, paints two frames with the
wgpu context open, closes the window and exits 0 only when the event loop succeeded and
a wgpu adapter was present; any other outcome exits 1. It is the launch check every
later phase's clean-machine test reuses.

`installer/smoke-test.ps1` drives the whole lifecycle as administrator on a fresh
machine. Every step prints `PASS` or `FAIL`:

1. preflight: an elevated shell, exactly one `TPMS-Workbench-*-x64.msi` in the artifacts
   folder, and no existing install (`%ProgramFiles%\TPMS Workbench` or Apps and Features
   entry) — it refuses to run on a machine that is not clean
2. install: `msiexec /i <msi> /qn /norestart /l*v install.log`
3. verify: the four files in `%ProgramFiles%\TPMS Workbench`, the Apps and Features
   entry with the MSI's version, the Start Menu shortcut, the `.tpms` ProgId, content
   type and `open` verb command
4. smoke: run the installed `tpms-app.exe --smoke-test` (must exit 0), then check the
   app wrote `%APPDATA%\TPMSWorkbench\config\settings.json` and a `smoke test passed`
   line in its log under `%LOCALAPPDATA%\TPMSWorkbench\logs`
5. uninstall: `msiexec /x <msi> /qn /norestart /l*v uninstall.log`
6. cleanup: program folder, Apps and Features entry, shortcut and `.tpms` keys are gone,
   while the silent uninstall kept the settings and logs the smoke run created

The exit code is 0 only when every step passed. The report is written to
`<OutDir>\smoke-test-report.txt` (default `<ArtifactsDir>\sandbox\`) together with
`install.log`, `uninstall.log` and copies of the app's settings and logs.

### Windows Sandbox

```
cargo xtask dist        # produces target/dist/TPMS-Workbench-<version>-x64.msi
cargo xtask sandbox     # self-tests the script, writes target/dist/smoke-test.wsb
```

Open `target/dist/smoke-test.wsb` on Windows Pro or Enterprise with Windows Sandbox
enabled (or run `& 'C:\Windows\System32\WindowsSandbox.exe' <path to .wsb>` if `.wsb` is
associated with another program). The template `installer/smoke-test.wsb.template` has
no network and no vGPU, caps sandbox memory at 2048 MB, maps `installer/` read-only to
`C:\TPMS\script` and `target/dist/` read-write to `C:\TPMS\dist`, and runs the script as
the logon command. The script's console window closes when it finishes, so the result
is in the report and logs that come back to `target/dist/sandbox/`. Only one MSI may be
in `target/dist/`: the script fails asking for `-Msi` if there are several. Close the
sandbox once the report ends in `RESULT: PASS (exit 0)`.

On the reference 8 GB hybrid-GPU laptop the sandbox failed to connect at boot
(`The connection to the sandbox was lost. Error 0x80072746`) with vGPU enabled and the
default 4 GB memory; disabling vGPU and setting `MemoryInMB` to 2048 connects, and the
smoke test passes on the WARP adapter. Windows Sandbox also needs the pending feature
install to be followed by a reboot before `WindowsSandbox.exe` starts.

### Clean VM instead of Sandbox

Copy the MSI and `installer/smoke-test.ps1` onto a clean VM checkpoint and run from an
elevated PowerShell:

```
powershell -NoProfile -ExecutionPolicy Bypass -File installer\smoke-test.ps1 -ArtifactsDir C:\TPMS\dist -OutDir C:\TPMS\dist\sandbox
```

`-SelfTest` runs only the script's helper checks (MSI discovery, version parsing,
report text, registry reader) without changing the machine; `cargo xtask sandbox` runs
it before writing the `.wsb`. `-ShutdownOnPass` shuts the sandbox down after a pass.

## Upgrade and downgrade test (P0-23)

```
cargo xtask upgrade                          # builds N = 0.1.0 and N+1 = 0.2.0, writes target/dist/upgrade-test.wsb
cargo xtask upgrade --from 1.4.0 --to 1.5.0  # other adjacent versions (1-3 numeric fields, from < to)
```

`cargo xtask upgrade` runs `cargo xtask dist --version <N>` and `--version <N+1>` (both
MSIs are built from the current tree, differing in `ProductVersion`), self-tests
`installer/upgrade-test.ps1`, fills `installer/upgrade-test.wsb.template` and writes
`target/dist/upgrade-test.wsb`. The `.wsb` has the same sandbox shape as P0-22 (no
network, no vGPU, 2048 MB) and runs `upgrade-test.ps1 -FromVersion <N> -ToVersion <N+1>`.
On the host use `& 'C:\Windows\System32\WindowsSandbox.exe' target\dist\upgrade-test.wsb`
(close the sandbox when the report appears; the console closes itself).

The script prints `PASS`/`FAIL` for each step and exits 0 only if all passed:

1. preflight: elevated, both MSIs present and `N < N+1`, machine clean
2. install build N silently; verify files, Apps and Features `DisplayVersion = N`,
   shortcut and `.tpms` association
3. run `tpms-app.exe --smoke-test` (exit 0), set `"theme": "dark"` in
   `%APPDATA%\TPMSWorkbench\config\settings.json`, record its SHA-256 and copy it to
   `settings-after-seed.json`
4. install build N+1 silently (`MajorUpgrade` removes N and installs N+1); verify one
   Apps and Features entry with `DisplayVersion = N+1`, files/shortcut/association
   intact, and `settings.json` byte-identical (`settings-after-upgrade.json`)
5. run build N+1 `--smoke-test` (exit 0); log has `smoke test passed`; theme is still
   `dark`
6. attempt to install build N again: `msiexec` must exit nonzero and the log must
   contain `A newer version of TPMS Workbench is already installed` (the
   `DowngradeErrorMessage`); N+1 must stay installed with files and settings unchanged
   (`settings-after-downgrade.json`)
7. silent uninstall of N+1; folder, Apps and Features entry, shortcut and `.tpms` keys
   gone; `%APPDATA%\TPMSWorkbench` (dark theme) and `%LOCALAPPDATA%\TPMSWorkbench` kept

Report: `target/dist/sandbox/upgrade/upgrade-test-report.txt` (default
`<ArtifactsDir>\sandbox\upgrade\`) with `install-N.log`, `upgrade.log`, `downgrade.log`,
`uninstall.log`, the three settings snapshots and `app/` (logs + settings). On a clean VM:

```
powershell -NoProfile -ExecutionPolicy Bypass -File installer\upgrade-test.ps1 -ArtifactsDir C:\TPMS\dist -FromVersion 0.1.0 -ToVersion 0.2.0
```

`-SelfTest` runs 21 helper checks without touching the machine (`cargo xtask upgrade`
runs it first). `target/dist` may hold several MSIs after this: `cargo xtask sandbox`
(smoke test) requires exactly one MSI or the script's `-Msi`, while the upgrade script
takes explicit versions (or exactly two MSIs in the folder).

Both MSIs in the upgrade test contain the same current `tpms-app.exe`; only the MSI
`ProductVersion` differs (the app version is bumped at release), so this covers the
installer's upgrade, ARP replacement, downgrade refusal and user-data preservation
rather than a settings-schema migration between different app versions.

## Not yet covered

- The MSI and exe are not code-signed (a later release task, §16).
- No SBOM (cargo-cyclonedx) or tagged-release GitHub workflow yet;
  `THIRD-PARTY-LICENSES.html` is the licence notice required now.
- The Sandbox lifecycle run is a manual user step on a Pro/Enterprise host (passed
  2026-12-19 on the reference laptop; report in `target/dist/sandbox/`); the clean-VM
  command has not been exercised. Re-run it by hand for each release candidate.
- The upgrade/downgrade Sandbox run (P0-23) passed 2026-12-19 on the reference laptop
  (`target/dist/sandbox/upgrade/upgrade-test-report.txt`, 28 checks); its clean-VM form
  is unexercised. Re-run it per release candidate.
