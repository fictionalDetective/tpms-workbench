// SPDX-License-Identifier: Apache-2.0

//! Diagnostics (P0-17): the facts needed to triage a GPU bug, gathered once at startup
//! and shown in the Help > Diagnostics window with a copy-to-clipboard report.
//!
//! The report is a pure function of a [`Snapshot`], so its contents are tested without a
//! window or a GPU. The live values come from wgpu's render state via [`Snapshot::capture`];
//! the build identity comes from `build.rs` through compile-time environment variables.
//!
//! Nothing personal is collected: no user name, machine name or absolute user path, so
//! the report is safe to paste into a public issue. The log and crash-dump locations are
//! shown as `%LOCALAPPDATA%` placeholders.

use std::fmt::{self, Write as _};
use std::num::NonZeroUsize;

use eframe::egui_wgpu::RenderState;
use eframe::wgpu::{AdapterInfo, DownlevelCapabilities, Features, Limits, ShaderModel};

use crate::adapter::{self, Preference, SoftwareReason};

/// Build identity compiled into the executable by `build.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    /// `CARGO_PKG_VERSION`.
    pub version: String,
    /// Short commit hash, with `-dirty` appended when the build tree had uncommitted
    /// changes; `unknown` when git was not available.
    pub commit: String,
    /// Cargo profile (`debug` or `release`).
    pub profile: String,
    /// Target triple the executable was compiled for.
    pub target: String,
    /// Build time in UTC seconds since the Unix epoch, if known.
    pub built_epoch: Option<u64>,
    /// `rustc --version` of the compiler that produced the build.
    pub rustc: String,
}

impl BuildInfo {
    /// The build identity of this executable, as emitted by `build.rs`.
    pub fn current() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            commit: env!("TPMS_BUILD_COMMIT").to_owned(),
            profile: env!("TPMS_BUILD_PROFILE").to_owned(),
            target: env!("TPMS_BUILD_TARGET").to_owned(),
            built_epoch: env!("TPMS_BUILD_EPOCH").parse().ok(),
            rustc: env!("TPMS_RUSTC").to_owned(),
        }
    }

    /// One token naming exactly this executable: `version+commit.profile`.
    pub fn build_id(&self) -> String {
        format!("{}+{}.{}", self.version, self.commit, self.profile)
    }

    /// Build time as an ISO-8601 UTC timestamp, or `None` when it was not recorded.
    pub fn built_utc(&self) -> Option<String> {
        self.built_epoch.map(format_utc)
    }
}

/// The operating system and CPU count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemInfo {
    /// OS type, version, edition and bitness (`os_info`).
    pub os: String,
    /// CPU architecture, e.g. `x86_64`.
    pub arch: String,
    /// Logical processors; `0` if the platform would not say.
    pub logical_cpus: usize,
}

impl SystemInfo {
    /// Read the system facts from the running machine.
    pub fn current() -> Self {
        let info = os_info::get();
        let arch = info
            .architecture()
            .map_or_else(|| std::env::consts::ARCH.to_owned(), str::to_owned);
        Self {
            os: info.to_string(),
            arch,
            logical_cpus: std::thread::available_parallelism().map_or(0, NonZeroUsize::get),
        }
    }
}

/// What the wgpu render state says about the GPU actually in use.
#[derive(Clone, Debug)]
pub struct GpuInfo {
    /// The adapter egui-wgpu selected for this session.
    pub adapter: AdapterInfo,
    /// Every adapter the wgpu instance enumerated, selected one included.
    pub available: Vec<AdapterInfo>,
    /// Limits negotiated for the device (not the adapter's maximum).
    pub limits: Limits,
    /// Features enabled on the device.
    pub features: Vec<String>,
    /// Downlevel shader model (`sm2`, `sm4` or `sm5`).
    pub shader_model: &'static str,
    /// Whether the adapter is fully WebGPU compliant.
    pub webgpu_compliant: bool,
    /// Downlevel flags the adapter reports.
    pub downlevel_flags: Vec<String>,
    /// Swap-chain target format, e.g. `Bgra8UnormSrgb`.
    pub surface_format: String,
}

impl GpuInfo {
    /// Snapshot the live render state.
    pub fn capture(state: &RenderState) -> Self {
        let adapter = state.adapter.get_info();
        let downlevel = state.adapter.get_downlevel_capabilities();
        let available = state
            .available_adapters
            .iter()
            .map(eframe::wgpu::Adapter::get_info)
            .collect();
        Self {
            adapter,
            available,
            limits: state.device.limits(),
            features: feature_names(state.device.features()),
            shader_model: shader_model_label(downlevel.shader_model),
            webgpu_compliant: downlevel.is_webgpu_compliant(),
            downlevel_flags: downlevel_flag_names(&downlevel),
            surface_format: format!("{:?}", state.target_format),
        }
    }
}

/// The renderer choices from startup, so the report can explain a software session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RendererInfo {
    /// Preference found in storage.
    pub saved: Preference,
    /// Preference the adapter was actually chosen with (`--cpu-only` included).
    pub active: Preference,
    /// Whether `--cpu-only` was passed for this run.
    pub cpu_only: bool,
}

/// Logging and crash-reporter state (P0-18), shown in the diagnostics report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoggingInfo {
    /// Log directory as a `%LOCALAPPDATA%` placeholder, or `-` without a data directory.
    pub log_dir: String,
    /// Whether the rolling log file is open.
    pub file_logging: bool,
    /// Active tracing filter directives (e.g. `info` or the value of `RUST_LOG`).
    pub filter: String,
    /// Crash dump directory as a `%LOCALAPPDATA%` placeholder, or `-`.
    pub crash_dir: String,
    /// Whether the out-of-process crash monitor is attached.
    pub crash_monitor: bool,
}

/// Where the versioned settings file lives and what was found there (P0-19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsInfo {
    /// Settings file path as an `%APPDATA%` placeholder, or `-`.
    pub file: String,
    /// One-line state from `settings::State::description`.
    pub state: String,
}

/// Everything the diagnostics window shows. Captured once, at startup.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Build identity.
    pub build: BuildInfo,
    /// OS and CPU count.
    pub system: SystemInfo,
    /// Renderer preference state.
    pub renderer: RendererInfo,
    /// Logging and crash-reporter state.
    pub logging: LoggingInfo,
    /// Settings file state.
    pub settings: SettingsInfo,
    /// GPU facts, or `None` when eframe created no wgpu render state.
    pub gpu: Option<GpuInfo>,
}

impl Snapshot {
    /// Capture the diagnostic facts. `state` is `&CreationContext::wgpu_render_state`.
    pub fn capture(
        state: Option<&RenderState>,
        renderer: RendererInfo,
        logging: LoggingInfo,
        settings: SettingsInfo,
    ) -> Self {
        Self {
            build: BuildInfo::current(),
            system: SystemInfo::current(),
            renderer,
            logging,
            settings,
            gpu: state.map(GpuInfo::capture),
        }
    }

    /// Why this session is on the software adapter, if it is.
    pub fn software_reason(&self) -> Option<SoftwareReason> {
        let gpu = self.gpu.as_ref()?;
        adapter::software_reason(
            self.renderer.active,
            gpu.adapter.device_type,
            self.renderer.cpu_only,
        )
    }

    /// The plain-text report shown in the window and put on the clipboard.
    pub fn report(&self) -> String {
        let mut out = String::from("TPMS Workbench diagnostics\n==========================\n\n");
        write_build(&mut out, &self.build);
        write_system(&mut out, &self.system);
        write_renderer(&mut out, self.renderer, self.software_reason());
        write_logging(&mut out, &self.logging);
        write_settings(&mut out, &self.settings);
        match &self.gpu {
            Some(gpu) => write_gpu(&mut out, gpu),
            None => out.push_str("GPU\n  not available (no wgpu render state)\n"),
        }
        out
    }
}

fn write_build(out: &mut String, build: &BuildInfo) {
    out.push_str("Build\n");
    field(out, "version", &build.version);
    field(out, "build id", build.build_id());
    field(out, "commit", &build.commit);
    field(out, "profile", &build.profile);
    field(out, "target", &build.target);
    field(
        out,
        "built",
        build.built_utc().as_deref().unwrap_or("unknown"),
    );
    field(out, "rustc", &build.rustc);
    out.push('\n');
}

fn write_system(out: &mut String, system: &SystemInfo) {
    out.push_str("System\n");
    field(out, "os", &system.os);
    field(out, "architecture", &system.arch);
    field(out, "logical cpus", system.logical_cpus);
    out.push('\n');
}

fn write_renderer(
    out: &mut String,
    renderer: RendererInfo,
    software_reason: Option<SoftwareReason>,
) {
    out.push_str("Renderer\n");
    field(out, "saved preference", renderer.saved.token());
    field(out, "active preference", renderer.active.token());
    field(
        out,
        "--cpu-only",
        if renderer.cpu_only { "yes" } else { "no" },
    );
    field(
        out,
        "software reason",
        software_reason.map_or("-", SoftwareReason::phrase),
    );
    out.push('\n');
}

fn write_logging(out: &mut String, info: &LoggingInfo) {
    out.push_str("Logging\n");
    let files = if info.file_logging {
        format!(
            "enabled (daily rolling, {} files kept)",
            crate::logging::LOG_FILES_KEPT
        )
    } else {
        "disabled".to_owned()
    };
    field(out, "file", files);
    field(out, "directory", &info.log_dir);
    field(out, "filter", &info.filter);
    let monitor = if info.crash_monitor {
        format!("attached (dumps in {})", info.crash_dir)
    } else {
        "not attached".to_owned()
    };
    field(out, "crash monitor", monitor);
    out.push('\n');
}

fn write_settings(out: &mut String, info: &SettingsInfo) {
    out.push_str("Settings\n");
    field(out, "file", &info.file);
    field(out, "state", &info.state);
    out.push('\n');
}

fn write_gpu(out: &mut String, gpu: &GpuInfo) {
    let info = &gpu.adapter;
    out.push_str("GPU\n");
    field(out, "adapter", &info.name);
    field(out, "backend", adapter::backend_label(info.backend));
    field(
        out,
        "device type",
        adapter::device_type_label(info.device_type),
    );
    field(out, "vendor", format!("{:#06x}", info.vendor));
    field(out, "device", format!("{:#06x}", info.device));
    field(out, "driver", or_dash(&info.driver));
    field(out, "driver info", or_dash(&info.driver_info));
    field(out, "pci bus", or_dash(&info.device_pci_bus_id));
    field(
        out,
        "subgroup size",
        format!("{}..{}", info.subgroup_min_size, info.subgroup_max_size),
    );
    field(out, "surface format", &gpu.surface_format);
    field(out, "shader model", gpu.shader_model);
    field(
        out,
        "webgpu compliant",
        if gpu.webgpu_compliant { "yes" } else { "no" },
    );
    out.push('\n');

    let _ = writeln!(out, "Adapters enumerated ({})", gpu.available.len());
    for (index, candidate) in gpu.available.iter().enumerate() {
        let selected = if *candidate == gpu.adapter {
            " <- selected"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "  [{index}] {} | {} | {}{selected}",
            candidate.name,
            adapter::backend_label(candidate.backend),
            adapter::device_type_label(candidate.device_type),
        );
    }
    out.push('\n');

    let _ = writeln!(out, "Device features enabled ({})", gpu.features.len());
    write_list(out, &gpu.features);
    out.push('\n');

    let _ = writeln!(out, "Downlevel flags ({})", gpu.downlevel_flags.len());
    write_list(out, &gpu.downlevel_flags);
    out.push('\n');

    // The limits the device was created with, not the adapter's advertised maximum:
    // these are the numbers that will actually reject a shader or a binding.
    out.push_str("Device limits (negotiated)\n");
    write_limits(out, &gpu.limits);
}

/// `  label: value` on its own line.
fn field(out: &mut String, label: &str, value: impl fmt::Display) {
    let _ = writeln!(out, "  {label}: {value}");
}

/// Empty strings would read like a bug in the report; show a dash instead.
fn or_dash(value: &str) -> &str {
    if value.is_empty() { "-" } else { value }
}

/// Comma-separated list, wrapped at 78 columns and indented by two spaces.
fn write_list(out: &mut String, items: &[String]) {
    const WIDTH: usize = 78;
    let mut line = String::from("  ");
    for item in items {
        let separator = if line.len() > 2 { 2 } else { 0 };
        if line.len() + separator + item.len() > WIDTH && line.len() > 2 {
            let _ = writeln!(out, "{line}");
            line = String::from("  ");
        }
        if line.len() > 2 {
            line.push_str(", ");
        }
        line.push_str(item);
    }
    if line.len() > 2 {
        let _ = writeln!(out, "{line}");
    } else {
        out.push_str("  (none)\n");
    }
}

/// The limits that matter when a shader, texture or compute pass is rejected. Not every
/// field of `wgpu::Limits`: the long tail of ray-tracing and binding-array limits is left
/// out to keep the report readable.
fn write_limits(out: &mut String, limits: &Limits) {
    // One macro invocation per limit: the field name is both the label and the member, so
    // the two can never drift apart, and the list stays one line per limit.
    macro_rules! limits {
        ($($name:ident),+ $(,)?) => {
            $(field(out, stringify!($name), limits.$name);)+
        };
    }
    limits!(
        max_texture_dimension_1d,
        max_texture_dimension_2d,
        max_texture_dimension_3d,
        max_texture_array_layers,
        max_bind_groups,
        max_bindings_per_bind_group,
        max_dynamic_uniform_buffers_per_pipeline_layout,
        max_dynamic_storage_buffers_per_pipeline_layout,
        max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage,
        max_uniform_buffer_binding_size,
        max_storage_buffer_binding_size,
        max_buffer_size,
        max_vertex_buffers,
        max_vertex_attributes,
        max_vertex_buffer_array_stride,
        max_color_attachments,
        max_compute_workgroup_storage_size,
        max_compute_invocations_per_workgroup,
        max_compute_workgroup_size_x,
        max_compute_workgroup_size_y,
        max_compute_workgroup_size_z,
        max_compute_workgroups_per_dimension,
        min_uniform_buffer_offset_alignment,
        min_storage_buffer_offset_alignment,
    );
}

fn feature_names(features: Features) -> Vec<String> {
    features
        .iter_names()
        .map(|(name, _)| name.to_owned())
        .collect()
}

fn downlevel_flag_names(downlevel: &DownlevelCapabilities) -> Vec<String> {
    downlevel
        .flags
        .iter_names()
        .map(|(name, _)| name.to_owned())
        .collect()
}

const fn shader_model_label(model: ShaderModel) -> &'static str {
    match model {
        ShaderModel::Sm2 => "sm2",
        ShaderModel::Sm4 => "sm4",
        ShaderModel::Sm5 => "sm5",
    }
}

/// `epoch_secs` as `YYYY-MM-DDTHH:MM:SSZ`. Pure, so the civil-date conversion is tested
/// against known timestamps.
pub(crate) fn format_utc(epoch_secs: u64) -> String {
    let days = i64::try_from(epoch_secs / 86_400).unwrap_or(i64::MAX);
    let time = epoch_secs % 86_400;
    let (hours, minutes, seconds) = (time / 3_600, (time % 3_600) / 60, time % 60);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}Z")
}

/// Days since 1970-01-01 to a proleptic Gregorian `(year, month, day)`; Howard Hinnant's
/// `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 { year + 1 } else { year },
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::wgpu::{Backend, DeviceType};

    fn adapter(name: &str, backend: Backend, device_type: DeviceType, driver: &str) -> AdapterInfo {
        AdapterInfo {
            name: name.to_owned(),
            vendor: 0x10de,
            device: 0x1c94,
            device_type,
            device_pci_bus_id: "0000:01:00.0".to_owned(),
            driver: driver.to_owned(),
            driver_info: String::new(),
            backend,
            subgroup_min_size: 32,
            subgroup_max_size: 32,
            transient_saves_memory: None,
            limit_bucket: None,
        }
    }

    fn gpu(adapter: AdapterInfo, available: Vec<AdapterInfo>) -> GpuInfo {
        GpuInfo {
            adapter,
            available,
            limits: Limits {
                max_texture_dimension_2d: 16_384,
                max_buffer_size: 268_435_456,
                max_compute_invocations_per_workgroup: 1_024,
                ..Limits::default()
            },
            features: vec![
                "DEPTH_CLIP_CONTROL".to_owned(),
                "TIMESTAMP_QUERY".to_owned(),
            ],
            shader_model: "sm5",
            webgpu_compliant: true,
            downlevel_flags: vec![
                "COMPUTE_SHADERS".to_owned(),
                "FRAGMENT_WRITABLE_STORAGE".to_owned(),
            ],
            surface_format: "Bgra8UnormSrgb".to_owned(),
        }
    }

    fn logging_info() -> LoggingInfo {
        LoggingInfo {
            log_dir: "%LOCALAPPDATA%\\TPMSWorkbench\\logs".to_owned(),
            file_logging: true,
            filter: "info".to_owned(),
            crash_dir: "%LOCALAPPDATA%\\TPMSWorkbench\\crashes".to_owned(),
            crash_monitor: true,
        }
    }

    fn settings_info() -> SettingsInfo {
        SettingsInfo {
            file: "%APPDATA%\\TPMSWorkbench\\config\\settings.json".to_owned(),
            state: "loaded (version 1)".to_owned(),
        }
    }

    fn snapshot(gpu: Option<GpuInfo>, renderer: RendererInfo) -> Snapshot {
        Snapshot {
            build: BuildInfo {
                version: "0.0.0".to_owned(),
                commit: "8934628".to_owned(),
                profile: "debug".to_owned(),
                target: "x86_64-pc-windows-msvc".to_owned(),
                built_epoch: Some(1_797_469_323),
                rustc: "rustc 1.100.1 (abc 2026-12-01)".to_owned(),
            },
            system: SystemInfo {
                os: "Windows 11 (26100) (Windows 11 Home) [64-bit]".to_owned(),
                arch: "x86_64".to_owned(),
                logical_cpus: 8,
            },
            renderer,
            logging: logging_info(),
            settings: settings_info(),
            gpu,
        }
    }

    fn hardware_renderer() -> RendererInfo {
        RendererInfo {
            saved: Preference::Auto,
            active: Preference::Auto,
            cpu_only: false,
        }
    }

    #[test]
    fn utc_timestamps_convert_known_instants() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_797_469_323), "2026-12-17T01:02:03Z");
        assert_eq!(format_utc(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc(2_147_483_647), "2038-01-19T03:14:07Z");
        assert_eq!(format_utc(86_399), "1970-01-01T23:59:59Z");
    }

    #[test]
    fn the_build_id_names_version_commit_and_profile() {
        let build = BuildInfo {
            version: "1.2.3".to_owned(),
            commit: "abc1234-dirty".to_owned(),
            profile: "release".to_owned(),
            target: "x86_64-pc-windows-msvc".to_owned(),
            built_epoch: None,
            rustc: "rustc 1.100.1".to_owned(),
        };
        assert_eq!(build.build_id(), "1.2.3+abc1234-dirty.release");
        assert_eq!(build.built_utc(), None);
    }

    #[test]
    fn this_build_carries_the_metadata_from_the_build_script() {
        let build = BuildInfo::current();
        assert_eq!(build.version, env!("CARGO_PKG_VERSION"));
        assert_ne!(build.commit, "", "commit must at least be 'unknown'");
        assert!(
            build.profile == "debug" || build.profile == "release",
            "profile was {:?}",
            build.profile
        );
        assert!(build.target.contains("windows") || build.target.contains("unknown"));
        assert_ne!(build.rustc, "");
        assert!(build.built_utc().is_some(), "build epoch should parse");
        assert!(build.built_utc().unwrap().ends_with('Z'));
    }

    #[test]
    fn the_system_snapshot_is_populated() {
        let system = SystemInfo::current();
        assert_ne!(system.os, "", "os must be named");
        assert_ne!(system.arch, "", "arch must be named");
        assert!(system.logical_cpus >= 1, "cpus was {}", system.logical_cpus);
    }

    /// The reference GPU: a discrete DX12 adapter with one other adapter enumerated.
    fn triage_gpu() -> GpuInfo {
        gpu(
            adapter(
                "NVIDIA GeForce MX250",
                Backend::Dx12,
                DeviceType::DiscreteGpu,
                "32.0.15.8278",
            ),
            vec![
                adapter(
                    "Intel(R) UHD Graphics",
                    Backend::Vulkan,
                    DeviceType::IntegratedGpu,
                    "Intel",
                ),
                adapter(
                    "NVIDIA GeForce MX250",
                    Backend::Dx12,
                    DeviceType::DiscreteGpu,
                    "32.0.15.8278",
                ),
            ],
        )
    }

    fn triage_report() -> String {
        snapshot(Some(triage_gpu()), hardware_renderer()).report()
    }

    /// Assert that each `label: value` appears on its own line in the report.
    fn assert_fields(report: &str, fields: &[&str]) {
        let lines: Vec<&str> = report.lines().collect();
        for expected in fields {
            assert!(
                lines.contains(&format!("  {expected}").as_str()),
                "missing {expected:?} in:\n{report}"
            );
        }
    }

    #[test]
    fn the_report_names_the_build_system_renderer_and_adapter() {
        let report = triage_report();
        assert_fields(
            &report,
            &[
                "version: 0.0.0",
                "build id: 0.0.0+8934628.debug",
                "commit: 8934628",
                "profile: debug",
                "target: x86_64-pc-windows-msvc",
                "built: 2026-12-17T01:02:03Z",
                "rustc: rustc 1.100.1 (abc 2026-12-01)",
                "os: Windows 11 (26100) (Windows 11 Home) [64-bit]",
                "architecture: x86_64",
                "logical cpus: 8",
            ],
        );
        assert_fields(
            &report,
            &[
                "saved preference: auto",
                "active preference: auto",
                "--cpu-only: no",
                "software reason: -",
                "adapter: NVIDIA GeForce MX250",
                "backend: DX12",
                "device type: discrete GPU",
                "vendor: 0x10de",
                "device: 0x1c94",
                "driver: 32.0.15.8278",
                "driver info: -",
                "pci bus: 0000:01:00.0",
                "subgroup size: 32..32",
                "surface format: Bgra8UnormSrgb",
                "shader model: sm5",
                "webgpu compliant: yes",
            ],
        );
    }

    #[test]
    fn the_report_lists_adapters_features_flags_and_limits() {
        let report = triage_report();
        // Adapter list with the chosen one marked.
        assert!(report.contains("Adapters enumerated (2)\n"), "{report}");
        assert!(
            report.contains("  [0] Intel(R) UHD Graphics | Vulkan | integrated GPU\n"),
            "{report}"
        );
        assert!(
            report.contains("  [1] NVIDIA GeForce MX250 | DX12 | discrete GPU <- selected\n"),
            "{report}"
        );
        // Features and downlevel flags.
        assert!(report.contains("Device features enabled (2)\n"), "{report}");
        assert!(
            report.contains("DEPTH_CLIP_CONTROL, TIMESTAMP_QUERY"),
            "{report}"
        );
        assert!(report.contains("Downlevel flags (2)\n"), "{report}");
        assert!(
            report.contains("COMPUTE_SHADERS, FRAGMENT_WRITABLE_STORAGE"),
            "{report}"
        );
        // Limits: the overridden values, plus proof the whole default list is present.
        assert!(report.contains("Device limits (negotiated)\n"), "{report}");
        assert_fields(
            &report,
            &[
                "max_texture_dimension_2d: 16384",
                "max_buffer_size: 268435456",
                "max_compute_invocations_per_workgroup: 1024",
            ],
        );
        for name in [
            "max_texture_dimension_1d",
            "max_texture_dimension_3d",
            "max_texture_array_layers",
            "max_bind_groups",
            "max_bindings_per_bind_group",
            "max_dynamic_uniform_buffers_per_pipeline_layout",
            "max_dynamic_storage_buffers_per_pipeline_layout",
            "max_sampled_textures_per_shader_stage",
            "max_samplers_per_shader_stage",
            "max_storage_buffers_per_shader_stage",
            "max_storage_textures_per_shader_stage",
            "max_uniform_buffers_per_shader_stage",
            "max_uniform_buffer_binding_size",
            "max_storage_buffer_binding_size",
            "max_vertex_buffers",
            "max_vertex_attributes",
            "max_vertex_buffer_array_stride",
            "max_color_attachments",
            "max_compute_workgroup_storage_size",
            "max_compute_workgroup_size_x",
            "max_compute_workgroup_size_y",
            "max_compute_workgroup_size_z",
            "max_compute_workgroups_per_dimension",
            "min_uniform_buffer_offset_alignment",
            "min_storage_buffer_offset_alignment",
        ] {
            assert!(
                report.contains(&format!("  {name}: ")),
                "missing limit {name} in:\n{report}"
            );
        }
    }

    #[test]
    fn a_software_session_explains_itself_in_the_report() {
        let warp = adapter(
            "Microsoft Basic Render Driver",
            Backend::Dx12,
            DeviceType::Cpu,
            "10.0",
        );
        let gpu = gpu(warp.clone(), vec![warp]);

        let flag = snapshot(
            Some(gpu.clone()),
            RendererInfo {
                saved: Preference::Auto,
                active: Preference::Software,
                cpu_only: true,
            },
        );
        assert_eq!(flag.software_reason(), Some(SoftwareReason::Flag));
        let report = flag.report();
        assert!(report.contains("  --cpu-only: yes"), "{report}");
        assert!(
            report.contains("  software reason: --cpu-only was passed"),
            "{report}"
        );
        assert!(report.contains("  device type: CPU (software)"), "{report}");

        let setting = snapshot(
            Some(gpu.clone()),
            RendererInfo {
                saved: Preference::Software,
                active: Preference::Software,
                cpu_only: false,
            },
        );
        assert_eq!(setting.software_reason(), Some(SoftwareReason::Setting));
        assert!(
            setting
                .report()
                .contains("  software reason: the Renderer preference is Software"),
            "{}",
            setting.report()
        );

        let fallback = snapshot(
            Some(gpu),
            RendererInfo {
                saved: Preference::LowPower,
                active: Preference::LowPower,
                cpu_only: false,
            },
        );
        assert_eq!(fallback.software_reason(), Some(SoftwareReason::Fallback));
        assert!(
            fallback
                .report()
                .contains("  software reason: no GPU adapter is available"),
            "{}",
            fallback.report()
        );
    }

    #[test]
    fn empty_optional_values_show_a_dash() {
        let bare = adapter("Some Adapter", Backend::Vulkan, DeviceType::Other, "");
        let mut bare = bare;
        bare.device_pci_bus_id.clear();
        let gpu = gpu(bare, Vec::new());
        let report = snapshot(Some(gpu), hardware_renderer()).report();
        assert!(report.contains("  driver: -\n"), "{report}");
        assert!(report.contains("  driver info: -\n"), "{report}");
        assert!(report.contains("  pci bus: -\n"), "{report}");
        assert!(report.contains("Adapters enumerated (0)"), "{report}");
    }

    #[test]
    fn a_missing_render_state_is_reported_not_hidden() {
        let report = snapshot(None, hardware_renderer()).report();
        assert!(
            report.contains("GPU\n  not available (no wgpu render state)\n"),
            "{report}"
        );
        assert_eq!(snapshot(None, hardware_renderer()).software_reason(), None);
    }

    #[test]
    fn empty_lists_say_none_and_long_lists_wrap() {
        let mut out = String::new();
        write_list(&mut out, &[]);
        assert_eq!(out, "  (none)\n");

        let items: Vec<String> = (0..12).map(|i| format!("FEATURE_NAME_{i:02}")).collect();
        let mut out = String::new();
        write_list(&mut out, &items);
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines.len() > 1, "long lists must wrap: {out}");
        for line in &lines {
            assert!(line.starts_with("  "), "{line:?}");
            assert!(line.len() <= 78, "line too long ({}): {line:?}", line.len());
        }
        let recombined: Vec<&str> = lines
            .iter()
            .flat_map(|line| line.trim().split(", "))
            .collect();
        let expected: Vec<&str> = items.iter().map(String::as_str).collect();
        assert_eq!(recombined, expected);
    }

    #[test]
    fn the_report_shows_logging_and_crash_reporter_state() {
        let report = triage_report();
        assert_fields(
            &report,
            &[
                "file: enabled (daily rolling, 7 files kept)",
                "directory: %LOCALAPPDATA%\\TPMSWorkbench\\logs",
                "filter: info",
                "crash monitor: attached (dumps in %LOCALAPPDATA%\\TPMSWorkbench\\crashes)",
            ],
        );
        // Logging and Settings sit between Renderer and GPU so triage reads top to bottom.
        let logging_at = report.find("Logging\n").expect("Logging section");
        let renderer_at = report.find("Renderer\n").expect("Renderer section");
        let settings_at = report.find("Settings\n").expect("Settings section");
        let gpu_at = report.find("GPU\n").expect("GPU section");
        assert!(
            renderer_at < logging_at && logging_at < settings_at && settings_at < gpu_at,
            "{report}"
        );
    }

    #[test]
    fn the_report_shows_the_settings_file_and_its_state() {
        let report = triage_report();
        assert_fields(
            &report,
            &[
                "file: %APPDATA%\\TPMSWorkbench\\config\\settings.json",
                "state: loaded (version 1)",
            ],
        );
        let mut snap = snapshot(None, hardware_renderer());
        snap.settings = SettingsInfo {
            file: "-".to_owned(),
            state: "no settings directory; settings are not saved".to_owned(),
        };
        let report = snap.report();
        assert_fields(
            &report,
            &[
                "file: -",
                "state: no settings directory; settings are not saved",
            ],
        );
    }

    #[test]
    fn disabled_logging_and_a_missing_monitor_are_reported_plainly() {
        let mut snap = snapshot(None, hardware_renderer());
        snap.logging = LoggingInfo {
            log_dir: "-".to_owned(),
            file_logging: false,
            filter: "tpms_app=debug".to_owned(),
            crash_dir: "-".to_owned(),
            crash_monitor: false,
        };
        let report = snap.report();
        assert_fields(
            &report,
            &[
                "file: disabled",
                "directory: -",
                "filter: tpms_app=debug",
                "crash monitor: not attached",
            ],
        );
    }

    #[test]
    fn the_report_collects_no_personal_data() {
        // The static parts of the report must not contain user paths or names. A Windows
        // user profile path contains `\Users\<name>\AppData\...`; both the log and the
        // settings locations are shown as `%LOCALAPPDATA%` / `%APPDATA%` placeholders.
        let report = snapshot(None, hardware_renderer()).report();
        let lower = report.to_lowercase();
        for forbidden in ["c:\\", "\\users\\", "appdata\\local", "rohan"] {
            assert!(
                !lower.contains(forbidden),
                "report contains {forbidden:?}:\n{report}"
            );
        }
        assert!(
            report.contains("%LOCALAPPDATA%\\TPMSWorkbench\\logs"),
            "{report}"
        );
        assert!(
            report.contains("%APPDATA%\\TPMSWorkbench\\config\\settings.json"),
            "{report}"
        );
    }
}
