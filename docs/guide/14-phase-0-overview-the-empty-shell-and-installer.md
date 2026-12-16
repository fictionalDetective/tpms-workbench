## 14. Phase 0 overview: the empty shell and installer

Goal: prove the whole delivery chain before writing any real geometry.

1. **egui shell.** In `tpms-app` , use `eframe` with the wgpu backend. Show a window with a menu bar, a dock area ( `egui_dock` ), and an empty 3D viewport panel. Add a dark/light theme that follows the system setting.

2. **Windows manifest.** Embed an application manifest (via `build.rs` and `embedresource` or `winres` ) declaring per-monitor-v2 DPI awareness and a proper icon.

3. **Static CRT.** In `.cargo/config.toml` :

```
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

4. **GPU fallback.** At startup, request a wgpu adapter. If none is found, or the user passes `--cpu-only` , fall back to the software adapter and show a clear banner. Log adapter

name, backend, and limits to a diagnostics panel.

5. **Logging and crashes.** Initialise `tracing` with a rolling log file in `%LOCALAPPDATA%\TPMSWorkbench\logs` . Add a panic hook that writes a minidump

( `crash-handler` or `minidumper` ). No telemetry.

6. **Installer.** Write the WiX source in `installer/` :

   - Per-machine install to `%ProgramFiles%\TPMS Workbench` . Start Menu shortcut and `.tpms` file association.


   - A stable `UpgradeCode` GUID that never changes, so upgrades work. Uninstall removes binaries and asks about user data.

   - Add `cargo xtask dist` to build the release binary, stage files, run WiX, and also produce a portable ZIP.

7. **Test the lifecycle** in Windows Sandbox or a clean VM: install, launch, upgrade from an older build, uninstall. Script this so CI can run it later.

**Checkpoint (exit criteria for Phase 0):** an unsigned MSI installs, the app opens with a docked layout and diagnostics panel, upgrades in place, and uninstalls cleanly on Windows 10 and 11.
