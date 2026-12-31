//! Passive policy evidence only. Firmware choices can be pending a reboot.
//! Never evaluate AML, load a driver, query the GPU vendor daemon or write a knob.
use crate::model::{Control, Snapshot};
use std::{fs, io::Read, path::Path};

const NVIDIA: &[&str] = &[
    "nvidia",
    "nvidia_modeset",
    "nvidia_drm",
    "nvidia_uvm",
    "nouveau",
];
const GRAPHICS_MODULES: &[&str] = &[
    "i915",
    "xe",
    "amdgpu",
    "radeon",
    "nvidia",
    "nvidia_modeset",
    "nvidia_drm",
    "nvidia_uvm",
    "nouveau",
    "vfio_pci",
    "simpledrm",
];
const AW: &str = "alienware-control";

fn record(s: &mut Snapshot, source: &str, name: &str, value: &str, choices: Vec<String>) {
    s.controls.push(Control {
        source: source.into(),
        name: name.into(),
        value: value.into(),
        choices,
    });
}

fn read(path: &Path, limit: u64) -> Option<String> {
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut raw = String::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut raw)
        .ok()?;
    (raw.len() as u64 <= limit).then(|| raw.trim().to_owned())
}

// Allow only discrete settings and enumerated values. Neither raw attribute names
// nor arbitrary firmware strings (e.g., asset tags and passwords) enter the log.
pub(crate) fn key(raw: &str) -> String {
    raw.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '/' | '(' | ')'))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(crate) fn firmware_name(raw: &str) -> Option<&'static str> {
    Some(match key(raw).as_str() {
        "hybridgraphics" | "enablehybridgraphics" | "hybridgraphicsmode" => "HybridGraphics",
        "hybridgraphicsadvancedoptimus"
        | "enablehybridgraphicsadvancedoptimus"
        | "hybridgraphicsadvancedoptimuswhenavailable"
        | "enablehybridgraphicsadvancedoptimuswhenavailable" => "HybridGraphicsAdvancedOptimus",
        "switchablegraphics" | "enableswitchablegraphics" => "SwitchableGraphics",
        "discretegraphicscontrollerdirectoutputmode"
        | "enablediscretegraphicscontrollerdirectoutputmode" => {
            "DiscreteGraphicsControllerDirectOutputMode"
        }
        "advancedoptimus" => "AdvancedOptimus",
        "optimus" => "Optimus",
        "graphicsdevice" | "graphicdevice" => "GraphicsDevice",
        "graphicsmode" | "graphicmode" => "GraphicsMode",
        "gpumode" => "GpuMode",
        "graphicsselection" => "GraphicsSelection",
        "graphicswitch" | "graphicsswitch" => "GraphicsSwitch",
        "graphicsmux" => "GraphicsMux",
        "muxswitch" | "gpumuxswitch" => "MuxSwitch",
        "gpumuxmode" => "gpu_mux_mode",
        "dgpudisable" | "disabledgpu" | "disablediscretegraphics" => "dgpu_disable",
        "egpuenable" => "egpu_enable",
        _ => return None,
    })
}

// Explicit mode names only. The wider value allowlist below also accepts
// ambiguous labels for debugging without translating them into mode claims.
pub(crate) enum Choice {
    Dedicated,
    Hybrid,
    Integrated,
}

pub(crate) fn named_choice(normalized: &str) -> Option<Choice> {
    match normalized {
        "discrete"
        | "discretegraphics"
        | "discreteonly"
        | "discretegraphicsonly"
        | "discretegpu"
        | "discretegpuonly"
        | "dgpu"
        | "dgpuonly"
        | "dedicated"
        | "dedicatedgraphics"
        | "dedicatedgraphicsonly"
        | "dedicatedonly"
        | "dedicatedgpu"
        | "dedicatedgpuonly"
        | "nvidiagpuonly" => Some(Choice::Dedicated),
        "hybrid" | "hybridgraphics" | "hybridmode" | "mshybrid" | "optimus" | "optimushybrid"
        | "nvidiaoptimus" => Some(Choice::Hybrid),
        "integrated"
        | "integratedgraphics"
        | "integratedonly"
        | "integratedgraphicsonly"
        | "integratedgpu"
        | "integratedgpuonly"
        | "igpu"
        | "igpuonly"
        | "uma"
        | "umaonly"
        | "umagraphics" => Some(Choice::Integrated),
        _ => None,
    }
}

pub(crate) fn firmware_value(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > 48
        || !raw
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b" -_/()".contains(&c))
    {
        return None;
    }
    let normalized = key(raw);
    if named_choice(&normalized).is_some() {
        return Some(raw.to_owned());
    }
    match normalized.as_str() {
        "0"
        | "1"
        | "2"
        | "3"
        | "on"
        | "off"
        | "true"
        | "false"
        | "disabled"
        | "enabled"
        | "disable"
        | "enable"
        | "auto"
        | "automatic"
        | "default"
        | "dynamic"
        | "dynamicgraphics"
        | "switchable"
        | "switchablegraphics"
        | "advancedoptimus"
        | "hybridgraphicsadvancedoptimus"
        | "intel"
        | "amd"
        | "nvidia"
        | "standard"
        | "eco"
        | "ultimate" => Some(raw.to_owned()),
        _ => None,
    }
}

fn firmware(root: &Path, s: &mut Snapshot) {
    let base = root.join("sys/class/firmware-attributes");
    for provider in fs::read_dir(&base).into_iter().flatten().take(32).flatten() {
        let dir = provider.path().join("attributes");
        for attr in fs::read_dir(dir).into_iter().flatten().take(2048).flatten() {
            let Some(name) = attr.file_name().to_str().and_then(firmware_name) else {
                continue;
            };
            let slot = attr.path();
            let value = read(&slot.join("current_value"), 128).and_then(|v| firmware_value(&v));
            let choices = read(&slot.join("possible_values"), 2048)
                .unwrap_or_default()
                .split([';', ',', '\n'])
                .filter_map(firmware_value)
                .take(16)
                .collect();
            if value.is_none() {
                s.debug.push(format!("Firmware setting {name} is exposed but unreadable or outside the accepted graphics vocabulary."));
            }
            record(
                s,
                "firmware",
                name,
                value.as_deref().unwrap_or("unknown"),
                choices,
            );
        }
    }
    // Legacy asus-wmi. New kernels expose these via asus-armoury above.
    for provider in ["asus-nb-wmi", "asus-wmi", "asus-armoury"] {
        for name in ["gpu_mux_mode", "dgpu_disable", "egpu_enable"] {
            let path = root.join("sys/devices/platform").join(provider).join(name);
            if let Some(v) = read(&path, 16).filter(|v| matches!(v.as_str(), "0" | "1")) {
                record(s, "platform", name, &v, vec![]);
            }
        }
    }
    if s.controls
        .iter()
        .any(|c| matches!(c.source.as_str(), "firmware" | "platform"))
    {
        s.note(
            "info",
            "firmware.graphics",
            "Graphics controls are exposed. Settings can be pending a reboot. A direct-output setting can affect external ports alone.",
        );
    } else {
        s.debug.push("No known graphics setting exposed through readable firmware attributes or platform files. BIOS-only switches can still exist.".into());
    }
}

// A module blacklist is a boot policy, not an inventory or a power sensor.
// Return true only for the complete in-kernel exclusion used by AW Control.
fn kernel(root: &Path, s: &mut Snapshot) -> bool {
    let mut blocked = false;
    if let Some(cmdline) = read(&root.join("proc/cmdline"), 65536) {
        for arg in cmdline.split_ascii_whitespace().take_while(|a| *a != "--") {
            if arg == "nomodeset" {
                record(s, "kernel", "nomodeset", "yes", vec![]);
                s.note(
                    "warn",
                    "kernel.nomodeset",
                    "Boot policy disables kernel mode setting. Display connectors may be missing.",
                );
                continue;
            }
            let Some((name, raw)) = arg.split_once('=') else {
                continue;
            };
            // Report requested KMS policy separately from the live module value.
            // Boot flags can be ignored or overridden and the module may be absent.
            if let Some(module) = name.strip_suffix(".modeset") {
                let module = module.replace('-', "_");
                if GRAPHICS_MODULES.contains(&module.as_str())
                    && matches!(raw, "1" | "0" | "-1" | "Y" | "N" | "y" | "n")
                {
                    record(s, "boot", &format!("{module}.modeset"), raw, vec![]);
                }
                continue;
            }
            if !matches!(
                name,
                "module_blacklist" | "modprobe.blacklist" | "rd.driver.blacklist" | "rdblacklist"
            ) {
                continue;
            }
            let modules: Vec<_> = GRAPHICS_MODULES
                .iter()
                .copied()
                .filter(|driver| raw.split(',').any(|m| m.replace('-', "_") == *driver))
                .collect();
            if !modules.is_empty() {
                if name == "module_blacklist" && NVIDIA.iter().all(|d| modules.contains(d)) {
                    blocked = true;
                }
                record(s, "kernel", name, &modules.join(","), vec![]);
                s.note(
                    "info",
                    "kernel.blacklist",
                    format!("Boot arguments list graphics modules to exclude via {name}. A hidden GPU may still be installed."),
                );
            }
        }
    } else {
        s.debug
            .push("Kernel boot policy unavailable. No command-line contents recorded.".into());
    }
    let dir = root.join("sys/module");
    for driver in GRAPHICS_MODULES {
        let path = dir.join(driver);
        if !path.is_dir() {
            continue;
        }
        record(s, "kernel", driver, "loaded", vec![]);
        let modeset = path.join("parameters/modeset");
        if let Some(value) = read(&modeset, 16)
            .filter(|v| matches!(v.as_str(), "0" | "1" | "-1" | "Y" | "N" | "y" | "n"))
        {
            record(s, "kernel", &format!("{driver}.modeset"), &value, vec![]);
            if matches!(value.as_str(), "N" | "n" | "0") {
                s.note(
                    "warn",
                    "kernel.modeset_disabled",
                    format!(
                        "{driver} mode setting is disabled. Its DRM connectors may be missing."
                    ),
                );
            }
        } else if modeset.exists() {
            s.debug.push(format!(
                "{driver} mode setting is not readable. No privileged probe attempted."
            ));
        }
    }
    blocked
}

// Match the AW Control marker protocol. The difference between the boot and
// monotonic clocks advances during sleep. Discard interrupted samples.
#[cfg(target_os = "linux")]
fn sleep_ms() -> Option<u64> {
    use rustix::time::{clock_gettime, ClockId};
    let ns = |id| {
        let t = clock_gettime(id);
        t.tv_sec as i128 * 1_000_000_000 + t.tv_nsec as i128
    };
    let before = ns(ClockId::Monotonic);
    let boot = ns(ClockId::Boottime);
    let after = ns(ClockId::Monotonic);
    if !(0..5_000_000).contains(&(after - before)) || boot < before {
        return None;
    }
    ((boot - before) / 1_000_000).try_into().ok()
}

#[cfg(not(target_os = "linux"))]
fn sleep_ms() -> Option<u64> {
    None
}

// An unloaded panel helper can still be indexed for the running kernel.
// Check only the actual module entry, never dependency names or other kernels.
fn mux_indexed(root: &Path) -> bool {
    let Some(release) = read(&root.join("proc/sys/kernel/osrelease"), 128) else {
        return false;
    };
    if matches!(release.as_str(), "" | "." | "..")
        || !release
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
    {
        return false;
    }
    let Some((dir, index)) = ["lib/modules", "usr/lib/modules"]
        .into_iter()
        .find_map(|base| {
            let dir = root.join(base).join(&release);
            read(&dir.join("modules.dep"), 8 * 1024 * 1024).map(|index| (dir, index))
        })
    else {
        return false;
    };
    index.lines().any(|line| {
        let Some((entry, _)) = line.split_once(':') else {
            return false;
        };
        let module = entry.rsplit('/').next().unwrap_or_default();
        let Some((name, ext)) = module.split_once(".ko") else {
            return false;
        };
        matches!(name, "alienware_mux" | "alienware-mux")
            && matches!(ext, "" | ".gz" | ".xz" | ".zst")
            && Path::new(entry)
                .components()
                .all(|p| matches!(p, std::path::Component::Normal(_)))
            && dir.join(entry).is_file()
    })
}

fn mux_installed(root: &Path, s: &Snapshot) -> bool {
    if ![&s.system.vendor, &s.system.model].iter().any(|name| {
        name.split_whitespace()
            .next()
            .is_some_and(|v| v.eq_ignore_ascii_case("alienware"))
    }) {
        return false;
    }
    if root == Path::new("/") {
        // The installed driver index is a static hint for one CLI invocation.
        // Live module presence is checked again on every timed sample.
        static INSTALLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *INSTALLED.get_or_init(|| mux_indexed(root))
    } else {
        mux_indexed(root)
    }
}

fn alienware(root: &Path, s: &mut Snapshot, blocked: bool, sleep: Option<u64>) {
    if root.join("sys/module/alienware_mux").is_dir() {
        record(s, AW, "mux_module", "loaded", vec![]);
    } else if mux_installed(root, s) {
        record(s, AW, "mux_module", "installed", vec![]);
        s.debug.push("The running kernel has an installed alienware_mux module. It is unloaded and hardware compatibility is unverified.".into());
    }
    let pending = root.join("run/alienware-graphics-mux-pending");
    if pending.is_file() {
        record(s, AW, "mux_pending", "yes", vec![]);
        s.note(
            "info",
            "aw.pending",
            "Alienware Control has a pending panel-switch marker. The current scan reflects the running session only.",
        );
    }
    let marker = root.join("run/alienware-rail-signal-off");
    let live = root.join("run/alienware-graphics-integrated").is_file();
    if !live
        && !marker.is_file()
        && !s
            .controls
            .iter()
            .any(|c| c.source == AW && c.value != "installed")
    {
        return;
    }
    if blocked || live {
        record(s, AW, "integrated_policy", "requested", vec![]);
    }
    if !marker.is_file() {
        return;
    }
    let stamp = read(&marker, 32).and_then(|v| v.parse::<u64>().ok());
    let pci = root.join("sys/bus/pci/devices");
    let present = ["0000:01:00.0", "0000:01:00.1"].map(|id| pci.join(id).try_exists().ok());
    let mut panels = s.ports.iter().filter(|p| p.internal && p.active());
    let intel = panels
        .next()
        .and_then(|p| s.gpu(&p.gpu))
        .is_some_and(|g| g.id == "0000:00:02.0" && g.pci_id.starts_with("8086:"))
        && panels.next().is_none();
    let (value, description) = if present.contains(&Some(true)) {
        (
            "conflict",
            "An RTX-off marker exists but a target PCI function is present. Power is unverified.",
        )
    } else if stamp.zip(sleep).is_some_and(|(a, b)| a.abs_diff(b) > 5) {
        (
            "stale",
            "The saved RTX power check does not match the current sleep clock. Power is unverified.",
        )
    } else if stamp.is_some()
        && sleep.is_some()
        && (blocked || live)
        && intel
        && s.system.model.eq_ignore_ascii_case("Alienware m17 R4")
        && pci.join("0000:00:02.0").is_dir()
        && present == [Some(false), Some(false)]
        && !s.controls.iter().any(|c| {
            c.source == "kernel" && NVIDIA.contains(&c.name.as_str()) && c.value == "loaded"
        })
    {
        (
            "fresh",
            "Alienware Control recorded the RTX power-enable signal off in this wake period. The RTX and HDMI audio devices are absent. Current wattage is unknown.",
        )
    } else {
        (
            "unverified",
            "The saved Alienware Control power check could not be validated. Power is unverified.",
        )
    };
    record(s, AW, "rtx_off_record", value, vec![]);
    s.note(
        if value == "fresh" { "info" } else { "warn" },
        "aw.rtx_off_record",
        description,
    );
}

pub fn collect(root: &Path, s: &mut Snapshot) {
    firmware(root, s);
    let blocked = kernel(root, s);
    // A copied sysroot must never be compared to this host's boot clock.
    let sleep = if root == Path::new("/") {
        sleep_ms()
    } else {
        None
    };
    alienware(root, s, blocked, sleep);
    s.controls
        .sort_by(|a, b| (&a.source, &a.name, &a.value).cmp(&(&b.source, &b.name, &b.value)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Gpu, Port};
    use tempfile::tempdir;

    fn put(root: &Path, name: &str, value: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }
    fn value<'a>(s: &'a Snapshot, name: &str) -> Option<&'a str> {
        s.controls
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.value.as_str())
    }

    #[test]
    fn separate_boot_policy_from_effective_kms() {
        let tmp = tempdir().unwrap();
        put(
            tmp.path(),
            "proc/cmdline",
            "nvidia-drm.modeset=1 i915.modeset=PRIVATE",
        );
        put(tmp.path(), "sys/module/nvidia_drm/parameters/modeset", "N");
        let mut s = Snapshot::default();
        collect(tmp.path(), &mut s);
        for (source, value) in [("boot", "1"), ("kernel", "N")] {
            assert!(s
                .controls
                .iter()
                .any(|c| c.source == source && c.name == "nvidia_drm.modeset" && c.value == value));
        }
        assert!(!serde_json::to_string(&s).unwrap().contains("PRIVATE"));
    }

    #[test]
    fn graphics_allowlist_only() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        let fw = root.join("sys/class/firmware-attributes/dell-wmi-sysman/attributes");
        put(&fw, "HybridGraphics/current_value", "Enabled");
        put(
            &fw,
            "HybridGraphics/possible_values",
            "Enabled;Disabled;PRIVATE;\n",
        );
        put(&fw, "AdminPassword/current_value", "PRIVATE");
        put(&fw, "GraphicsDevice/current_value", "PRIVATE\x1b[2J");
        put(
            root,
            "sys/class/firmware-attributes/asus-armoury/attributes/gpu_mux_mode/current_value",
            "1",
        );
        put(root, "sys/devices/platform/asus-nb-wmi/dgpu_disable", "0");
        put(root, "sys/module/nvidia_drm/parameters/modeset", "N");
        put(
            root,
            "proc/cmdline",
            "root=PRIVATE quiet module_blacklist=nouveau,nvidia-drm,PRIVATE -- nomodeset",
        );
        let mut s = Snapshot::default();
        collect(root, &mut s);
        assert_eq!(value(&s, "module_blacklist"), Some("nvidia_drm,nouveau"));
        assert_eq!(value(&s, "nomodeset"), None);
        assert_eq!(value(&s, "HybridGraphics"), Some("Enabled"));
        assert_eq!(
            s.controls
                .iter()
                .find(|c| c.name == "HybridGraphics")
                .unwrap()
                .choices,
            ["Enabled", "Disabled"]
        );
        assert_eq!(value(&s, "gpu_mux_mode"), Some("1"));
        assert_eq!(value(&s, "dgpu_disable"), Some("0"));
        assert_eq!(value(&s, "nvidia_drm.modeset"), Some("N"));
        assert_eq!(value(&s, "GraphicsDevice"), Some("unknown"));
        assert!(!serde_json::to_string(&s).unwrap().contains("PRIVATE"));
        assert!(s.modes.is_empty());
    }
    fn intel() -> Snapshot {
        let mut s = Snapshot::default();
        s.system.model = "Alienware m17 R4".into();
        s.gpus.push(Gpu {
            id: "0000:00:02.0".into(),
            pci_id: "8086:9bc4".into(),
            ..Gpu::default()
        });
        s.ports.push(Port {
            gpu: "0000:00:02.0".into(),
            internal: true,
            status: "connected".into(),
            enabled: Some(true),
            ..Port::default()
        });
        s
    }

    #[test]
    fn aw_marker_requires_matching_sleep_clock_and_absent_pci_functions() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("sys/bus/pci/devices/0000:00:02.0")).unwrap();
        put(root, "run/alienware-rail-signal-off", "1400\n");
        put(root, "run/alienware-graphics-mux-pending", "dedicated");
        for (blocked, sleep, expected) in [
            (true, Some(1405), "fresh"),
            (true, Some(1406), "stale"),
            (true, None, "unverified"),
            (false, Some(1400), "unverified"),
        ] {
            let mut s = intel();
            alienware(root, &mut s, blocked, sleep);
            assert_eq!(value(&s, "rtx_off_record"), Some(expected));
            assert_eq!(value(&s, "mux_pending"), Some("yes"));
            assert!(s.ports[0].active());
        }
        fs::create_dir_all(root.join("sys/bus/pci/devices/0000:01:00.1")).unwrap();
        let mut s = intel();
        alienware(root, &mut s, true, Some(1400));
        assert_eq!(value(&s, "rtx_off_record"), Some("conflict"));
    }

    #[test]
    fn copied_or_invalid_rail_record_cannot_assert_power() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        put(root, "run/alienware-rail-signal-off", "not-a-timestamp");
        put(
            root,
            "proc/cmdline",
            "module_blacklist=nvidia,nvidia_drm,nvidia_modeset,nvidia_uvm,nouveau",
        );
        let mut s = intel();
        collect(root, &mut s);
        assert_eq!(value(&s, "integrated_policy"), Some("requested"));
        assert_eq!(value(&s, "rtx_off_record"), Some("unverified"));
    }
    #[test]
    fn no_controls_does_not_imply_fixed_wiring() {
        let tmp = tempdir().unwrap();
        let mut s = Snapshot::default();
        collect(tmp.path(), &mut s);
        assert!(s.controls.is_empty() && s.modes.is_empty());
        assert!(!s.debug.is_empty());
    }

    #[test]
    fn mux_lookup_requires_the_index_and_module_for_this_kernel() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let scan = || {
            let mut s = intel();
            collect(root, &mut s);
            value(&s, "mux_module").map(String::from)
        };
        let module = "updates/dkms/alienware_mux.ko.zst";
        let dir = root.join("usr/lib/modules/7.4-test+1");
        put(root, "proc/sys/kernel/osrelease", "7.4-other");
        put(&dir, "modules.dep", &format!("{module}:\n"));
        put(&dir, module, "");
        assert_eq!(scan(), None);
        put(root, "proc/sys/kernel/osrelease", "7.4-test+1\n");
        assert_eq!(scan().as_deref(), Some("installed"));
        let mut other = Snapshot::default();
        collect(root, &mut other);
        assert_eq!(value(&other, "mux_module"), None);
        put(
            &dir,
            "modules.dep",
            &format!("other.ko: {module}\n{module}.bak:\n"),
        );
        put(&dir, &format!("{module}.bak"), "");
        assert_eq!(scan(), None);
        put(&dir, "modules.dep", "updates/alienware-mux.ko.xz:\n");
        assert_eq!(scan(), None);
        put(&dir, "updates/alienware-mux.ko.xz", "");
        assert_eq!(scan().as_deref(), Some("installed"));
        fs::create_dir_all(root.join("sys/module/alienware_mux")).unwrap();
        assert_eq!(scan().as_deref(), Some("loaded"));
    }

    #[test]
    fn module_lookup_stays_within_release_paths() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let modules = root.join("lib/modules");
        put(&modules, "7-test/modules.dep", "../alienware_mux.ko:\n");
        put(&modules, "alienware_mux.ko", "");
        put(root, "proc/sys/kernel/osrelease", "7-test");
        assert!(!mux_indexed(root));
        put(&modules, "modules.dep", "alienware_mux.ko:\n");
        for name in [".", "..", "7-test/..", "", "/"] {
            put(root, "proc/sys/kernel/osrelease", name);
            assert!(!mux_indexed(root));
        }
    }

    #[test]
    fn firmware_selector_exposes_only_recognized_graphics_options() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let setting =
            root.join("sys/class/firmware-attributes/dell-wmi-sysman/attributes/GraphicsMode");
        put(&setting, "current_value", "Hybrid");
        put(
            &setting,
            "possible_values",
            "Discrete Graphics Only;Hybrid;Integrated Graphics Only;PRIVATE;\n",
        );
        let mut s = Snapshot::default();
        collect(root, &mut s);
        let hints = crate::switches::detect(&s);
        assert!(hints.hybrid.is_some() && hints.integrated.is_some() && hints.dedicated.is_some());
        assert!(!serde_json::to_string(&s).unwrap().contains("PRIVATE"));
    }
}
