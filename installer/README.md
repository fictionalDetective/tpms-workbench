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
  an `open` verb running `tpms-app.exe "%1"`. The app ignores arguments it does not know
  (`--cpu-only` is the only one it reads), so opening an associated file starts the app.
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

## Not yet covered

- The MSI and exe are not code-signed (a later release task, §16).
- No SBOM (cargo-cyclonedx) or tagged-release GitHub workflow yet;
  `THIRD-PARTY-LICENSES.html` is the licence notice required now.
