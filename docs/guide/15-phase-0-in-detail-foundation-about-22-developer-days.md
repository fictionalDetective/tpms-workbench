## 15. Phase 0 in detail: foundation (about 22 developer-days)

### 15.1 Task table

|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P0-01|Install toolchain (MSVC build tools,<br>Rust, nextest, deny, about, wix,<br>FreeCAD, RenderDoc)|INF|0.5|none|`cargo nextest --version`and<br>`wix --version`work in a clean<br>terminal|
|P0-<br>02|Create public repo; add LICENSE,<br>NOTICE, README, CONTRIBUTING<br>(DCO), CODE_OF_CONDUCT,<br>SECURITY, GOVERNANCE,<br>templates|ARCH|0.5|none|Repo renders all files; templates<br>appear when opening an issue<br>or PR|
|P0-<br>03|Add<br>`rust-toolchain.toml`,<br>`rustfmt.toml`,<br>`clippy.toml`,<br>`.editorconfig`,<br>`.gitattributes`<br>(LF line endings for source)|INF|0.25|P0-02|`cargo fmt --check`passes on<br>an empty workspace|
|P0-<br>04|Configure<br>`deny.toml`license<br>allowlist, advisory and source<br>checks|INF|0.5|P0-03|`cargo deny check`passes;<br>adding a GPL dependency in a<br>test branch fails it|
|P0-<br>05|Write ADR-001 (Rust-first), ADR-<br>002 (license policy), ADR-003<br>(direct field tracing)|ARCH|1|P0-02|Three ADRs merged using a<br>shared template|
|P0-<br>06|Scaffold the 12-crate workspace<br>with placeholder<br>`lib.rs`/<br>`main.rs`<br>and SPDX headers|ARCH|0.5|P0-03|`cargo build --workspace`<br>passes|


|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P0-07|`xtask`skeleton with<br>`ci`,<br>`fmt`,<br>`lint`,<br>`test`subcommands|INF|1|P0-06|`cargo xtask ci`runs the full<br>local check|
|P0-<br>08|GitHub Actions CI on<br>`windows-`<br>`latest`with sccache and cargo<br>caching|INF|1|P0-07|A deliberate clippy warning fails<br>a PR; a clean PR passes in under<br>10 minutes warm|
|P0-<br>09|SPDX header checker (xtask<br>command)|INF|0.5|P0-07|A file without a header fails CI|
|P0-10|Dependency-direction test over<br>`cargo metadata`|ARCH|0.5|P0-06|Adding<br>`field`depending on<br>`engine`fails the test|
|P0-11|`tpms-app`: eframe window with<br>menu bar and status bar|UI|1|P0-06|Window opens, resizes, and<br>closes cleanly|
|P0-12|Dock layout (<br>`egui_dock`): viewport,<br>parameters, jobs, log panels; save<br>and restore layout|UI|1|P0-11|Layout survives restart|
|P0-13|Theme: design tokens (colors,<br>spacing, radii), bundled font,<br>light/dark following the OS|UI|1|P0-11|Both themes render all panels<br>legibly; tokens live in one<br>module|
|P0-14|Windows manifest (per-monitor-v2<br>DPI, long paths, UTF-8 code page),<br>icon, version resource|INF|0.5|P0-11|Text is crisp at 100%, 150%,<br>200% scaling on two monitors|
|P0-15|Static CRT via<br>`.cargo/config.toml`|INF|0.25|P0-11|Release exe launches on a<br>machine without the VC++<br>redistributable|
|P0-16|wgpu adapter selection with<br>software fallback and<br>`--cpu-only`<br>flag|GFX|1.5|P0-11|App starts on a GPU machine,<br>on a VM with no GPU, and with<br>the flag|
|P0-17|Diagnostics panel (adapter,<br>backend, limits, OS, build id) with<br>copy-to-clipboard|UI|1|P0-16|Output pasted into an issue<br>contains everything needed to<br>triage a GPU bug|
|P0-18|Logging (<br>`tracing`, rolling files in<br>`%LOCALAPPDATA%`), panic hook,<br>minidump writer|INF|1.5|P0-11|A forced panic leaves a log<br>entry and a<br>`.dmp`file|
|P0-19|Settings persistence<br>(<br>`directories`,<br>`serde`, versioned<br>file)|ARCH|0.5|P0-11|Settings survive restart; an<br>unknown future version fails<br>gracefully|
|P0-<br>20|WiX v4 installer: files, shortcuts,<br>`.tpms`association, MajorUpgrade,<br>uninstall|INF|3|P0-15|MSI installs per-machine,<br>appears in Apps and Features,<br>uninstalls cleanly|


|ID|Task|Role|Days|Depends<br>on|Done when|
|---|---|---|---|---|---|
|P0-21|`cargo xtask dist`: release build,<br>stage files, build MSI and portable<br>ZIP, write checksums|INF|1.5|P0-20|One command produces both<br>artifacts with SHA-256 files|
|P0-<br>22|Windows Sandbox (or VM) lifecycle<br>script: install, launch smoke test,<br>uninstall|INF|1.5|P0-21|Script exits 0 on a clean<br>machine and reports each step|
|P0-23|Upgrade test: install build N, then<br>N+1, check settings preserved|INF|1|P0-22|Script passes; downgrade<br>attempt shows the expected<br>message|
|P0-|mdBook skeleton, deployed to|DOC|1|P0-05|Public docs site builds from|
|24|GitHub Pages; link ADRs||||`main`|


### 15.2 Notes on the non-obvious tasks

**P0-16 adapter selection.** Create the wgpu instance with the DX12 and Vulkan backends enabled. Enumerate all adapters and log each one (name, backend, device type, driver). Request the high-performance adapter by default (on hybrid-GPU laptops this is the discrete card). If the only adapters are software ( `DeviceType::Cpu` ), or none exist, show a non-blocking banner and run the CPU path. Let the user override the choice in settings, and persist it. Test on at least: an NVIDIA machine, an AMD or Intel machine, and a VM without a GPU.

**P0-18 crash handling.** The robust pattern is out-of-process: the app launches a tiny monitor process (itself, with a flag), and the crash handler in the app sends a minidump request to the monitor over a local channel, because writing a dump from inside a crashing process is unreliable. Evaluate the `crash-handler` and `minidumper` crates for this. Dumps stay on disk; any upload is opt-in and off by default. Also install a panic hook that logs the backtrace and the panic location before the process exits.

**P0-20 installer structure.** Keep the first version small:

- One feature, one component group containing the executable, license files, and `THIRD-PARTY-LICENSES.html` .

- A fixed `UpgradeCode` GUID generated once and stored in `installer/README.md` . Changing it later breaks upgrades.

- A `MajorUpgrade` element so a newer version replaces an older one, with a clear message if a user tries to install an older one.


- A ProgId for `.tpms` with the open command, a Start Menu shortcut, and an uninstall entry.

- Install to Program Files (64-bit). A per-user variant can come later.

- Never write to the install directory at runtime; all mutable data goes to `%LOCALAPPDATA%` and `%APPDATA%` .

**P0-22 clean-machine testing.** Windows Sandbox needs Windows Pro or Enterprise with the feature enabled. A `.wsb` file maps a host folder into the sandbox and runs a PowerShell script at logon: install the MSI silently ( `msiexec /i ... /qn /l*v install.log` ), launch the app with a `--smoke-test` flag that opens the GPU context, renders one frame, and exits with code 0, then uninstall and check the install folder is gone. Add `--smoke-test` to the app in this task, because you will reuse it in every later phase. If Sandbox is not available, use a Hyper-V VM with a clean checkpoint you roll back to.

### 15.3 Schedule

**One developer, about 5 weeks:** week 1 (P0-01 to P0-10), week 2 (P0-11 to P0-17), week 3 (P0-18, P0-19, start P0-20), week 4 (finish P0-20, P0-21), week 5 (P0-22 to P0-24 plus slack). **Three developers, about 2.5 weeks:** INF takes the P0-01 to P0-10 chain and then the installer; UI takes P0-11 to P0-13 and P0-17; GFX takes P0-14 to P0-16 and P0-18, and helps with testing.

### 15.4 Phase 0 exit checklist

1. A signed or unsigned MSI built from a tagged commit installs on clean Windows 10 and Windows 11.

2. The app opens with the dock layout and diagnostics panel, on a GPU machine and a no-GPU VM.

3. The upgrade test and the uninstall test pass in the scripted sandbox run.

4. CI enforces format, lint, tests, license gate, SPDX headers, and dependency direction.

5. Three ADRs are merged and the docs site is live.

6. A new contributor can clone the repo and run `cargo xtask ci` successfully by following the README alone (ask someone to try).
