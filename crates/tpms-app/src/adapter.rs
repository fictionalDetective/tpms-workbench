// SPDX-License-Identifier: Apache-2.0

//! GPU adapter policy (P0-16): enumerate, choose and explain the wgpu adapter.
//!
//! The wgpu instance is created with the DX12 and Vulkan backends. Every adapter the
//! instance enumerates is logged, then one is chosen by [`choose`]:
//!
//! * [`Preference::Auto`] (the default) wants the high-performance adapter: discrete GPU
//!   first, then integrated, then virtual, then any other hardware. Only when no hardware
//!   adapter exists does it fall back to a software (CPU) adapter.
//! * [`Preference::LowPower`] prefers the integrated GPU (battery life on a laptop).
//! * [`Preference::Software`] forces the CPU rasterizer; `--cpu-only` selects it for one
//!   run without changing the saved preference.
//!
//! When two backends offer the same class of device, DX12 wins over Vulkan (the
//! OS-native API on the target platform); remaining ties go alphabetically by name so the
//! choice is stable from run to run.
//!
//! The preference is persisted in eframe's key/value file under [`PREFERENCE_KEY`]. It is
//! read from that file before `eframe::run_native`, because the adapter has to be chosen
//! before eframe constructs the app.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui_wgpu::{
    NativeAdapterSelectorMethod, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew,
};
use eframe::wgpu::{Adapter, Backend, Backends, DeviceType, PowerPreference, Surface};

/// Storage key for the renderer preference.
pub const PREFERENCE_KEY: &str = "adapter_preference_v1";

/// Command-line flag that forces software rendering for this run only.
pub const CPU_ONLY_FLAG: &str = "--cpu-only";
/// P0-22: render two frames in the real window, then close and exit 0 if a wgpu adapter
/// was open; any other outcome (no adapter, window error) exits non-zero. Reused by the
/// sandbox lifecycle script and every later phase's clean-machine test.
pub const SMOKE_TEST_FLAG: &str = "--smoke-test";

/// Backends the wgpu instance is created with (guide P0-16): DX12 and Vulkan.
pub const BACKENDS: Backends = Backends::DX12.union(Backends::VULKAN);

/// Which adapter the user wants the workbench to render with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preference {
    /// High-performance hardware adapter, with a software fallback.
    #[default]
    Auto,
    /// Integrated / low-power hardware adapter when one exists.
    LowPower,
    /// Software (CPU) rasterizer.
    Software,
}

impl Preference {
    /// Every choice, in menu order.
    pub const ALL: [Self; 3] = [Self::Auto, Self::LowPower, Self::Software];

    /// Menu label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic (high performance)",
            Self::LowPower => "Low power (integrated GPU)",
            Self::Software => "Software rendering (CPU)",
        }
    }

    /// Stable token for storage.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::LowPower => "low-power",
            Self::Software => "software",
        }
    }

    /// Parse a stored token; anything unknown means `auto`.
    pub fn from_token(token: &str) -> Self {
        match token {
            "low-power" => Self::LowPower,
            "software" => Self::Software,
            _ => Self::Auto,
        }
    }
}

/// What the command line asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// `--cpu-only` was passed: use the software adapter for this run.
    pub cpu_only: bool,
    /// `--smoke-test` was passed: paint two frames, close and exit 0 if an adapter opened.
    pub smoke_test: bool,
}

/// Parse the command line (without the program name). Unknown arguments are ignored.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Launch {
    let mut launch = Launch {
        cpu_only: false,
        smoke_test: false,
    };
    for arg in args {
        if arg == CPU_ONLY_FLAG {
            launch.cpu_only = true;
        } else if arg == SMOKE_TEST_FLAG {
            launch.smoke_test = true;
        }
    }
    launch
}

/// The preference for this run: the flag wins over the saved setting.
pub const fn effective(cpu_only: bool, saved: Preference) -> Preference {
    if cpu_only {
        Preference::Software
    } else {
        saved
    }
}

/// Why the session is rendering on the software (CPU) adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftwareReason {
    /// `--cpu-only` was passed on the command line.
    Flag,
    /// The saved renderer preference is [`Preference::Software`].
    Setting,
    /// No hardware adapter was available, so the software adapter was the only option.
    Fallback,
}

impl SoftwareReason {
    /// Why software rendering is active, as a clause for the banner.
    pub const fn phrase(self) -> &'static str {
        match self {
            Self::Flag => "--cpu-only was passed",
            Self::Setting => "the Renderer preference is Software",
            Self::Fallback => "no GPU adapter is available",
        }
    }
}

/// The reason the selected adapter is software, given what was asked for.
///
/// A CPU adapter under `Auto` or `LowPower` can only mean no hardware adapter existed.
pub fn software_reason(
    requested: Preference,
    device_type: DeviceType,
    cpu_only: bool,
) -> Option<SoftwareReason> {
    if device_type != DeviceType::Cpu {
        return None;
    }
    Some(if cpu_only {
        SoftwareReason::Flag
    } else if requested == Preference::Software {
        SoftwareReason::Setting
    } else {
        SoftwareReason::Fallback
    })
}

/// Text of the non-blocking software-rendering banner. The "Software rendering" lead is
/// a separate strong label, so the body starts with the adapter.
pub fn software_banner_text(
    reason: SoftwareReason,
    adapter_name: &str,
    backend: Backend,
) -> String {
    format!(
        "Using {adapter_name} ({}): {}. 3D views will be slow.",
        backend_label(backend),
        reason.phrase()
    )
}

/// Display name of a backend.
pub const fn backend_label(backend: Backend) -> &'static str {
    match backend {
        Backend::Dx12 => "DX12",
        Backend::Vulkan => "Vulkan",
        Backend::Metal => "Metal",
        Backend::Gl => "OpenGL",
        Backend::BrowserWebGpu => "WebGPU",
        Backend::Noop => "noop",
    }
}

/// Display name of a device type.
pub const fn device_type_label(device_type: DeviceType) -> &'static str {
    match device_type {
        DeviceType::DiscreteGpu => "discrete GPU",
        DeviceType::IntegratedGpu => "integrated GPU",
        DeviceType::VirtualGpu => "virtual GPU",
        DeviceType::Other => "other adapter",
        DeviceType::Cpu => "CPU (software)",
    }
}

/// The parts of `wgpu::AdapterInfo` the policy reads, plus whether the adapter can
/// present to the window surface. Detached from wgpu so [`choose`] can be tested without
/// a GPU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Adapter name, e.g. `NVIDIA GeForce MX250`.
    pub name: String,
    /// Graphics API.
    pub backend: Backend,
    /// Hardware class.
    pub device_type: DeviceType,
    /// Driver version string reported by the backend.
    pub driver: String,
    /// Whether the adapter can present to the window's surface.
    pub compatible: bool,
}

impl Offer {
    /// Summarise an enumerated adapter. `compatible` is the surface verdict.
    fn from_adapter(adapter: &Adapter, compatible: bool) -> Self {
        let info = adapter.get_info();
        Self {
            name: info.name,
            backend: info.backend,
            device_type: info.device_type,
            driver: info.driver,
            compatible,
        }
    }

    /// One-line description: name, backend, device type and driver.
    pub fn describe(&self) -> String {
        let driver = if self.driver.is_empty() {
            "unknown"
        } else {
            self.driver.as_str()
        };
        format!(
            "{} | {} | {} | driver {driver}",
            self.name,
            backend_label(self.backend),
            device_type_label(self.device_type)
        )
    }
}

/// Index into `offers` of the adapter to use, or `None` when nothing qualifies.
///
/// Software (`DeviceType::Cpu`) adapters are chosen only for [`Preference::Software`] or
/// as the automatic fallback when no hardware adapter exists. Offers that cannot present
/// to the surface are never chosen.
pub fn choose(offers: &[Offer], preference: Preference) -> Option<usize> {
    match preference {
        Preference::Software => pick(offers, Preference::Software),
        Preference::Auto | Preference::LowPower => {
            pick(offers, preference).or_else(|| pick(offers, Preference::Software))
        }
    }
}

/// Best eligible offer under `preference` alone (no fallback).
fn pick(offers: &[Offer], preference: Preference) -> Option<usize> {
    let eligible = |device_type: DeviceType| match preference {
        Preference::Software => device_type == DeviceType::Cpu,
        Preference::Auto | Preference::LowPower => device_type != DeviceType::Cpu,
    };
    offers
        .iter()
        .enumerate()
        .filter(|(_, offer)| offer.compatible && eligible(offer.device_type))
        .min_by(|(_, a), (_, b)| {
            class_rank(preference, b.device_type)
                .cmp(&class_rank(preference, a.device_type))
                .then_with(|| backend_rank(b.backend).cmp(&backend_rank(a.backend)))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.driver.cmp(&b.driver))
        })
        .map(|(index, _)| index)
}

/// Device-class preference: higher wins.
const fn class_rank(preference: Preference, device_type: DeviceType) -> u8 {
    match (preference, device_type) {
        (Preference::Auto, DeviceType::DiscreteGpu)
        | (Preference::LowPower, DeviceType::IntegratedGpu) => 4,
        (Preference::Auto, DeviceType::IntegratedGpu)
        | (Preference::LowPower, DeviceType::DiscreteGpu) => 3,
        (_, DeviceType::VirtualGpu) => 2,
        (_, DeviceType::Other) => 1,
        // Hardware adapters are not eligible under Software; `pick` filters them out.
        (_, DeviceType::Cpu) | (Preference::Software, _) => 0,
    }
}

/// Backend tie-break: DX12 (OS-native) over Vulkan over anything else.
const fn backend_rank(backend: Backend) -> u8 {
    match backend {
        Backend::Dx12 => 2,
        Backend::Vulkan => 1,
        _ => 0,
    }
}

/// Build the eframe wgpu configuration for `preference`: DX12 and Vulkan backends, and
/// [`select`] as the adapter selector.
pub fn wgpu_configuration(preference: Preference) -> WgpuConfiguration {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    let mut descriptor = setup.instance_descriptor;
    descriptor.backends = BACKENDS;
    setup.instance_descriptor = descriptor;
    // Only consulted on the web; on native the selector decides. Kept consistent anyway.
    setup.power_preference = match preference {
        Preference::Auto => PowerPreference::HighPerformance,
        Preference::LowPower => PowerPreference::LowPower,
        Preference::Software => PowerPreference::None,
    };
    let selector: NativeAdapterSelectorMethod =
        Arc::new(move |adapters, surface| select(adapters, surface, preference));
    setup.native_adapter_selector = Some(selector);

    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..WgpuConfiguration::default()
    }
}

/// The selector handed to egui-wgpu: log every enumerated adapter, then apply
/// [`choose`]. Runs once per process, when the first surface is created.
fn select(
    adapters: &[Adapter],
    surface: Option<&Surface<'_>>,
    preference: Preference,
) -> Result<Adapter, String> {
    log(&format!("instance backends: {BACKENDS:?}"));
    log(&format!("enumerated {} adapter(s):", adapters.len()));
    let offers: Vec<Offer> = adapters
        .iter()
        .enumerate()
        .map(|(index, adapter)| {
            let compatible = surface.is_none_or(|surface| adapter.is_surface_supported(surface));
            let offer = Offer::from_adapter(adapter, compatible);
            let verdict = if compatible {
                "can present"
            } else {
                "cannot present"
            };
            log(&format!("  #{index} {} | {verdict}", offer.describe()));
            offer
        })
        .collect();

    if surface.is_some() && !offers.iter().any(|offer| offer.compatible) {
        let message = format!(
            "none of the {} enumerated adapter(s) can present to the window",
            offers.len()
        );
        log(&format!("selection failed: {message}"));
        return Err(message);
    }

    let Some(index) = choose(&offers, preference) else {
        let message = match preference {
            Preference::Software => format!(
                "software rendering was requested but no CPU adapter was enumerated (backends: {BACKENDS:?})"
            ),
            Preference::Auto | Preference::LowPower => "no wgpu adapter was enumerated".to_owned(),
        };
        log(&format!("selection failed: {message}"));
        return Err(message);
    };
    log(&format!(
        "preference {preference:?}: selected #{index} {}",
        offers[index].describe()
    ));
    Ok(adapters[index].clone())
}

/// Startup log line, routed into the rolling log file (P0-18).
fn log(line: &str) {
    tracing::info!(target: "adapter", "{line}");
}

/// eframe's key/value file for `app_id` (`<data dir>/app.ron`), if the platform has one.
fn storage_file(app_id: &str) -> Option<PathBuf> {
    eframe::storage_dir(app_id).map(|dir| dir.join("app.ron"))
}

/// Read the saved renderer preference from eframe's key/value file. Any problem - no
/// file yet, older format, bad token - means [`Preference::Auto`].
pub fn load_preference(app_id: &str) -> Preference {
    storage_file(app_id).map_or(Preference::Auto, |path| load_preference_from(&path))
}

/// Parse eframe's stored map and pick out [`PREFERENCE_KEY`] if present.
fn preference_from_ron(text: &str) -> Option<Preference> {
    let map: HashMap<String, String> = ron::from_str(text).ok()?;
    map.get(PREFERENCE_KEY)
        .map(|token| Preference::from_token(token))
}

/// [`load_preference`] for an explicit file path.
fn load_preference_from(path: &Path) -> Preference {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| preference_from_ron(&text))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(name: &str, backend: Backend, device_type: DeviceType) -> Offer {
        Offer {
            name: name.to_owned(),
            backend,
            device_type,
            driver: "1.2.3".to_owned(),
            compatible: true,
        }
    }

    /// The five adapters this hybrid-GPU laptop enumerates (Intel UHD + NVIDIA MX250 +
    /// DX12 WARP), as recorded in the P0-16 probe.
    fn hybrid_laptop() -> Vec<Offer> {
        vec![
            offer(
                "Intel(R) UHD Graphics",
                Backend::Vulkan,
                DeviceType::IntegratedGpu,
            ),
            offer(
                "NVIDIA GeForce MX250",
                Backend::Vulkan,
                DeviceType::DiscreteGpu,
            ),
            offer(
                "Intel(R) UHD Graphics",
                Backend::Dx12,
                DeviceType::IntegratedGpu,
            ),
            offer(
                "NVIDIA GeForce MX250",
                Backend::Dx12,
                DeviceType::DiscreteGpu,
            ),
            offer(
                "Microsoft Basic Render Driver",
                Backend::Dx12,
                DeviceType::Cpu,
            ),
        ]
    }

    #[test]
    fn preference_round_trips_through_its_token() {
        for preference in Preference::ALL {
            assert_eq!(
                Preference::from_token(preference.token()),
                preference,
                "{preference:?}"
            );
        }
        assert_eq!(Preference::from_token("nonsense"), Preference::Auto);
        assert_eq!(Preference::from_token(""), Preference::Auto);
    }

    #[test]
    fn the_cpu_only_flag_is_recognised_among_other_arguments() {
        let flag = |args: &[&str]| parse_args(args.iter().map(|s| (*s).to_owned()));
        assert!(flag(&["--cpu-only"]).cpu_only);
        assert!(flag(&["--other", "--cpu-only"]).cpu_only);
        assert!(!flag(&[]).cpu_only);
        assert!(!flag(&["--cpu-only=yes"]).cpu_only);
        assert!(!flag(&["cpu-only"]).cpu_only);
    }

    #[test]
    fn the_smoke_test_flag_is_recognised_among_other_arguments() {
        let flag = |args: &[&str]| parse_args(args.iter().map(|s| (*s).to_owned()));
        assert!(flag(&["--smoke-test"]).smoke_test);
        assert!(!flag(&["--smoke-test"]).cpu_only);
        assert!(flag(&["--cpu-only", "--smoke-test"]).smoke_test);
        assert!(flag(&["--cpu-only", "--smoke-test"]).cpu_only);
        assert!(!flag(&[]).smoke_test);
        assert!(!flag(&["--smoke-test=1"]).smoke_test);
        assert!(!flag(&["smoke-test"]).smoke_test);
    }

    #[test]
    fn the_flag_overrides_the_saved_preference_for_one_run() {
        assert_eq!(effective(true, Preference::Auto), Preference::Software);
        assert_eq!(effective(true, Preference::LowPower), Preference::Software);
        assert_eq!(effective(false, Preference::LowPower), Preference::LowPower);
        assert_eq!(effective(false, Preference::Auto), Preference::Auto);
    }

    #[test]
    fn auto_picks_the_discrete_gpu_on_dx12_on_a_hybrid_laptop() {
        let offers = hybrid_laptop();
        let index = choose(&offers, Preference::Auto).expect("a choice");
        assert_eq!(offers[index].name, "NVIDIA GeForce MX250");
        assert_eq!(offers[index].backend, Backend::Dx12);
        assert_eq!(offers[index].device_type, DeviceType::DiscreteGpu);
    }

    #[test]
    fn low_power_prefers_the_integrated_gpu_on_dx12() {
        let offers = hybrid_laptop();
        let index = choose(&offers, Preference::LowPower).expect("a choice");
        assert_eq!(offers[index].name, "Intel(R) UHD Graphics");
        assert_eq!(offers[index].backend, Backend::Dx12);
        assert_eq!(offers[index].device_type, DeviceType::IntegratedGpu);
    }

    #[test]
    fn software_picks_the_cpu_adapter() {
        let offers = hybrid_laptop();
        let index = choose(&offers, Preference::Software).expect("a choice");
        assert_eq!(offers[index].name, "Microsoft Basic Render Driver");
        assert_eq!(offers[index].device_type, DeviceType::Cpu);
    }

    #[test]
    fn software_never_picks_a_hardware_adapter() {
        let offers = vec![
            offer(
                "NVIDIA GeForce MX250",
                Backend::Dx12,
                DeviceType::DiscreteGpu,
            ),
            offer(
                "Intel(R) UHD Graphics",
                Backend::Dx12,
                DeviceType::IntegratedGpu,
            ),
        ];
        assert_eq!(choose(&offers, Preference::Software), None);
    }

    #[test]
    fn automatic_falls_back_to_software_when_no_hardware_adapter_exists() {
        let offers = vec![offer(
            "Microsoft Basic Render Driver",
            Backend::Dx12,
            DeviceType::Cpu,
        )];
        for preference in [Preference::Auto, Preference::LowPower] {
            let index = choose(&offers, preference).expect("software fallback");
            assert_eq!(offers[index].device_type, DeviceType::Cpu, "{preference:?}");
        }
    }

    #[test]
    fn automatic_ignores_software_while_a_hardware_adapter_exists() {
        let offers = vec![
            offer(
                "Microsoft Basic Render Driver",
                Backend::Dx12,
                DeviceType::Cpu,
            ),
            offer("VMware SVGA 3D", Backend::Dx12, DeviceType::VirtualGpu),
        ];
        let index = choose(&offers, Preference::Auto).expect("a choice");
        assert_eq!(offers[index].name, "VMware SVGA 3D");
    }

    #[test]
    fn an_empty_enumeration_selects_nothing() {
        for preference in Preference::ALL {
            assert_eq!(choose(&[], preference), None, "{preference:?}");
        }
    }

    #[test]
    fn adapters_that_cannot_present_are_skipped() {
        let mut offers = hybrid_laptop();
        // The discrete GPU cannot present to the window: the integrated one is next.
        for offer in &mut offers {
            if offer.device_type == DeviceType::DiscreteGpu {
                offer.compatible = false;
            }
        }
        let index = choose(&offers, Preference::Auto).expect("a choice");
        assert_eq!(offers[index].name, "Intel(R) UHD Graphics");
        // Even the software fallback respects compatibility.
        let mut only_cpu = vec![offer(
            "Microsoft Basic Render Driver",
            Backend::Dx12,
            DeviceType::Cpu,
        )];
        only_cpu[0].compatible = false;
        assert_eq!(choose(&only_cpu, Preference::Auto), None);
    }

    #[test]
    fn the_choice_is_stable_when_names_tie() {
        let offers = vec![
            offer("Same Name", Backend::Vulkan, DeviceType::DiscreteGpu),
            offer("Same Name", Backend::Dx12, DeviceType::DiscreteGpu),
            offer("Another Name", Backend::Dx12, DeviceType::DiscreteGpu),
        ];
        let index = choose(&offers, Preference::Auto).expect("a choice");
        assert_eq!(offers[index].name, "Another Name");
        assert_eq!(offers[index].backend, Backend::Dx12);
    }

    #[test]
    fn describe_names_backend_device_type_and_driver() {
        let offer = offer(
            "NVIDIA GeForce MX250",
            Backend::Dx12,
            DeviceType::DiscreteGpu,
        );
        let line = offer.describe();
        assert!(line.contains("NVIDIA GeForce MX250"), "{line}");
        assert!(line.contains("DX12"), "{line}");
        assert!(line.contains("discrete GPU"), "{line}");
        assert!(line.contains("1.2.3"), "{line}");
        let no_driver = Offer {
            driver: String::new(),
            ..offer
        };
        assert!(no_driver.describe().contains("driver unknown"));
    }

    #[test]
    fn the_software_reason_tells_flag_setting_and_fallback_apart() {
        assert_eq!(
            software_reason(Preference::Software, DeviceType::Cpu, true),
            Some(SoftwareReason::Flag)
        );
        assert_eq!(
            software_reason(Preference::Software, DeviceType::Cpu, false),
            Some(SoftwareReason::Setting)
        );
        assert_eq!(
            software_reason(Preference::Auto, DeviceType::Cpu, false),
            Some(SoftwareReason::Fallback)
        );
        assert_eq!(
            software_reason(Preference::LowPower, DeviceType::Cpu, false),
            Some(SoftwareReason::Fallback)
        );
        assert_eq!(
            software_reason(Preference::Auto, DeviceType::DiscreteGpu, false),
            None
        );
    }

    #[test]
    fn the_banner_text_names_the_reason_adapter_and_backend() {
        let text = software_banner_text(
            SoftwareReason::Fallback,
            "Microsoft Basic Render Driver",
            Backend::Dx12,
        );
        assert!(
            text.contains("Using Microsoft Basic Render Driver"),
            "{text}"
        );
        assert!(text.contains("(DX12)"), "{text}");
        assert!(text.contains("no GPU adapter is available"), "{text}");
        assert!(text.contains("3D views will be slow"), "{text}");
        let flag = software_banner_text(
            SoftwareReason::Flag,
            "Microsoft Basic Render Driver",
            Backend::Dx12,
        );
        assert!(flag.contains("--cpu-only was passed"), "{flag}");
        let setting = software_banner_text(
            SoftwareReason::Setting,
            "Microsoft Basic Render Driver",
            Backend::Dx12,
        );
        assert!(
            setting.contains("Renderer preference is Software"),
            "{setting}"
        );
    }

    #[test]
    fn the_saved_preference_is_read_from_eframes_ron_map() {
        // Same shape as eframe's app.ron: a RON map of string to escaped string.
        let text = "{\n    \"dock_state_v1\": \"{\\\"focused_surface\\\":null}\",\n    \"adapter_preference_v1\": \"low-power\",\n}\n";
        assert_eq!(preference_from_ron(text), Some(Preference::LowPower));
        assert_eq!(
            preference_from_ron("{\"adapter_preference_v1\": \"software\"}"),
            Some(Preference::Software)
        );
        assert_eq!(
            preference_from_ron("{\"adapter_preference_v1\": \"nonsense\"}"),
            Some(Preference::Auto)
        );
        assert_eq!(
            preference_from_ron("{\"theme_preference_v1\": \"dark\"}"),
            None
        );
        assert_eq!(preference_from_ron("not ron at all"), None);
        assert_eq!(preference_from_ron(""), None);
    }

    #[test]
    fn the_saved_preference_is_read_from_a_file_and_falls_back_quietly() {
        let path = std::env::temp_dir().join(format!(
            "tpms-workbench-adapter-test-{}.ron",
            std::process::id()
        ));
        fs::write(&path, "{\"adapter_preference_v1\": \"software\",}").unwrap();
        assert_eq!(load_preference_from(&path), Preference::Software);
        fs::remove_file(&path).unwrap();
        assert_eq!(load_preference_from(&path), Preference::Auto);
    }
}
