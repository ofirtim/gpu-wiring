//! Passive Linux PCI and DRM inventory. Never open device nodes, read EDIDs,
//! initiate hotplug detection or run vendor utilities that may wake an idle GPU.
use crate::model::{Gpu, Port, Role, Snapshot, System, SCHEMA};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn clean(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(128)
        .collect()
}

fn read(path: &Path, limit: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(limit).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn attr(dir: &Path, key: &str) -> Option<String> {
    read(&dir.join(key), 512)
        .map(|s| clean(&s))
        .filter(|s| !s.is_empty())
}

fn system(root: &Path) -> System {
    let dmi = root.join("sys/class/dmi/id");
    let session = if root == Path::new("/") {
        std::env::var("XDG_SESSION_TYPE")
            .ok()
            .filter(|s| matches!(s.as_str(), "wayland" | "x11" | "tty" | "mir"))
    } else {
        None
    };
    System {
        vendor: attr(&dmi, "sys_vendor").unwrap_or_default(),
        model: attr(&dmi, "product_name").unwrap_or_default(),
        bios: attr(&dmi, "bios_version").unwrap_or_default(),
        kernel: attr(root, "proc/sys/kernel/osrelease").unwrap_or_default(),
        session: session.unwrap_or_else(|| "unknown".into()),
    }
}

fn entries(dir: &Path, label: &str, s: &mut Snapshot) -> Vec<String> {
    let list = match fs::read_dir(dir) {
        Ok(it) => it,
        Err(e) => {
            s.note(
                "warn",
                "inventory-incomplete",
                format!(
                    "Cannot list {label} ({:?}). Hardware may be missing from this report.",
                    e.kind()
                ),
            );
            return Vec::new();
        }
    };
    let mut names = Vec::new();
    for (index, item) in list.enumerate() {
        if index == 8192 {
            s.note(
                "warn",
                "inventory-incomplete",
                format!("More than 8192 {label} entries. Some devices were skipped."),
            );
            break;
        }
        match item {
            Ok(file) => {
                if let Ok(n) = file.file_name().into_string() {
                    names.push(n)
                }
            }
            Err(e) => s
                .debug
                .push(format!("{label} entry unavailable ({:?})", e.kind())),
        }
    }
    names.sort();
    names
}

fn bdf(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 12
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b':',
            10 => *c == b'.',
            11 => matches!(c, b'0'..=b'7'),
            _ => c.is_ascii_hexdigit(),
        })
}

fn card(s: &str) -> bool {
    s.strip_prefix("card")
        .is_some_and(|n| !n.is_empty() && n.len() <= 5 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn hex(dir: &Path, key: &str) -> Option<u32> {
    let v = attr(dir, key)?;
    u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()
}

fn driver(dir: &Path) -> Option<String> {
    let target = fs::read_link(dir.join("driver")).ok()?;
    let name = target.file_name()?.to_str()?;
    (!name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)))
    .then(|| name.into())
}

fn gpu(dir: &Path, id: String) -> Gpu {
    let vendor = hex(dir, "vendor").filter(|v| *v <= 0xffff);
    let device = hex(dir, "device").filter(|v| *v <= 0xffff);
    let pci_id = match (vendor, device) {
        (Some(v), Some(d)) => format!("{v:04x}:{d:04x}"),
        _ => String::new(),
    };
    Gpu {
        id,
        pci_id,
        vendor: match vendor {
            Some(0x8086) => "Intel",
            Some(0x1002) => "AMD",
            Some(0x10de) => "NVIDIA",
            Some(0x1af4) => "Virtio",
            Some(0x15ad) => "VMware",
            Some(0x1b36) => "QEMU",
            Some(0x80ee) => "VirtualBox",
            _ => "Unknown",
        }
        .into(),
        driver: driver(dir),
        boot_vga: match attr(dir, "boot_vga").as_deref() {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        },
        runtime_status: attr(dir, "power/runtime_status"),
        power_state: attr(dir, "power_state"),
        ..Gpu::default()
    }
}

// Keep a small set of PCI hints for systems without a local pci.ids file.
// Both amdgpu and xe can drive either GPU role. Boot VGA cannot distinguish
// them either, as firmware may boot on either side of a panel MUX.
const AMD_APUS: &[u16] = &[
    0x1114, 0x13c0, 0x1506, 0x150e, 0x1586, 0x15bf, 0x15c8, 0x15d8, 0x15dd, 0x15e7, 0x1636, 0x1638,
    0x164c, 0x164d, 0x164e, 0x164f, 0x1681, 0x1900, 0x1901, 0x1902, 0x98e4,
];
const AMD_NAVI: &[u16] = &[
    0x731f, 0x7340, 0x7360, 0x73bf, 0x73df, 0x73ef, 0x73f0, 0x73ff, 0x7422, 0x743f, 0x744c, 0x7480,
    0x7550,
];

fn classify(g: &Gpu) -> (Role, &'static str) {
    let driver = g.driver.as_deref().unwrap_or_default();
    if matches!(
        driver,
        "virtio_gpu"
            | "virtio-pci"
            | "vmwgfx"
            | "qxl"
            | "vkms"
            | "evdi"
            | "vboxvideo"
            | "hyperv_drm"
            | "simple-framebuffer"
            | "simpledrm"
            | "udl"
    ) || matches!(
        g.vendor.as_str(),
        "Virtio" | "VMware" | "QEMU" | "VirtualBox"
    ) {
        return (Role::Virtual, "virtual, USB or firmware framebuffer");
    }
    let Some((vendor, device)) = g.pci_id.split_once(':') else {
        return (Role::Unknown, "missing PCI identity");
    };
    let code = u16::from_str_radix(device, 16).unwrap_or_default();
    match vendor {
        "8086"
            if matches!(code, 0x4905..=0x4909 | 0x5690..=0x56ff | 0xe202..=0xe223)
                || g.name.starts_with("DG2 ")
                || g.name.starts_with("DG1 ")
                || g.name.starts_with("Battlemage ") =>
        {
            (Role::Discrete, "Intel discrete GPU family")
        }
        "8086" if g.id.ends_with(":00:02.0") => {
            (Role::Integrated, "Intel host graphics slot 00:02.0")
        }
        "1002" if AMD_APUS.contains(&code) => (Role::Integrated, "known AMD APU device ID"),
        "1002" if AMD_NAVI.contains(&code) || g.name.starts_with("Navi ") => {
            (Role::Discrete, "AMD Navi family")
        }
        "10de" if code >= 0x1000 || g.name.contains("GeForce RTX") => {
            (Role::Discrete, "modern NVIDIA PCI display device")
        }
        _ => (
            Role::Unknown,
            "no reliable integrated/discrete classification",
        ),
    }
}

// Only look up PCI vendor/device IDs. Subsystem identifiers and serial numbers
// are unnecessary for routing. An absent database must not hide a GPU.
fn label_gpus(root: &Path, s: &mut Snapshot) {
    let db = [
        "usr/share/hwdata/pci.ids",
        "usr/share/misc/pci.ids",
        "usr/share/pci.ids",
        "var/lib/pciutils/pci.ids",
    ]
    .iter()
    .find_map(|file| read(&root.join(file), 8 * 1024 * 1024));
    if let Some(db) = db {
        let mut vendor = "";
        let mut wanted = false;
        for line in db.lines() {
            if line.is_empty() || line.starts_with('#') || line.starts_with("\t\t") {
                continue;
            }
            if let Some(entry) = line.strip_prefix('\t') {
                if !wanted {
                    continue;
                }
                if let Some((dev, name)) = entry.split_once(char::is_whitespace) {
                    for g in &mut s.gpus {
                        if !g.pci_id.is_empty() && g.pci_id.split_once(':') == Some((vendor, dev)) {
                            g.name = clean(name);
                        }
                    }
                }
            } else {
                vendor = line.split_whitespace().next().unwrap_or("");
                wanted = vendor.len() == 4 && s.gpus.iter().any(|g| g.pci_id.starts_with(vendor));
            }
        }
    } else {
        s.debug
            .push("Local pci.ids unavailable. Reporting numeric GPU IDs.".into());
    }
    for g in &mut s.gpus {
        let (role, reason) = classify(g);
        g.role = role;
        s.debug
            .push(format!("{} ({}) -> {role:?} ({reason})", g.id, g.pci_id));
    }
}

fn add_card(dir: &Path, name: &str, s: &mut Snapshot) {
    let device = dir.join(name).join("device");
    let target = device
        .canonicalize()
        .ok()
        .or_else(|| fs::read_link(&device).ok());
    // A virtio DRM card can be a child of the PCI device.
    let slot = target.as_deref().and_then(|p| {
        p.ancestors()
            .take(2)
            .filter_map(|p| p.file_name()?.to_str())
            .find(|x| bdf(x))
    });
    let id = slot.unwrap_or(name).to_ascii_lowercase();
    if let Some(g) = s.gpus.iter_mut().find(|g| g.id == id && g.card.is_none()) {
        g.card = Some(name.into());
        return;
    }
    // Platform/virtual DRM device, unavailable PCI tree, or another DRM
    // node sharing the parent. Keep the card rather than assuming it is Intel.
    let fallback = if s.gpu(&id).is_some() {
        name.into()
    } else {
        id
    };
    let mut g = gpu(&device, fallback);
    g.card = Some(name.into());
    if g.pci_id.is_empty() {
        s.debug.push(format!(
            "{name}: no PCI device identity, keeping DRM card as a separate endpoint"
        ));
    }
    s.gpus.push(g);
}

fn port(dir: &Path, name: &str, id: String) -> Port {
    let status = match attr(dir, "status").as_deref() {
        Some("connected") => "connected",
        Some("disconnected") => "disconnected",
        _ => "unknown",
    };
    let enabled = match attr(dir, "enabled").as_deref() {
        Some("enabled") => Some(true),
        Some("disabled") => Some(false),
        _ => None,
    };
    let mut modes = Vec::new();
    if let Some(data) = read(&dir.join("modes"), 4096) {
        for line in data.lines().take(256) {
            let line = clean(line);
            if !line.is_empty() && !modes.contains(&line) {
                modes.push(line)
            }
            if modes.len() == 32 {
                break;
            }
        }
    }
    Port {
        gpu: id,
        name: name.into(),
        status: status.into(),
        enabled,
        internal: matches!(name.split('-').next(), Some("eDP" | "LVDS" | "DSI")),
        dpms: attr(dir, "dpms"),
        modes,
    }
}

pub fn scan(root: &Path) -> Snapshot {
    let mut s = Snapshot {
        schema: SCHEMA,
        system: system(root),
        unix_time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        ..Snapshot::default()
    };
    let pci = root.join("sys/bus/pci/devices");
    for id in entries(&pci, "PCI devices", &mut s)
        .iter()
        .filter(|id| bdf(id))
    {
        let path = pci.join(id);
        match hex(&path, "class") {
            Some(v) if v >> 16 == 3 => s.gpus.push(gpu(&path, id.to_ascii_lowercase())),
            None => s
                .debug
                .push(format!("{id}: PCI class unavailable, skipped")),
            _ => (),
        }
    }
    let drm = root.join("sys/class/drm");
    let nodes = entries(&drm, "DRM cards", &mut s);
    for name in nodes.iter().filter(|n| card(n)) {
        add_card(&drm, name, &mut s)
    }
    label_gpus(root, &mut s);
    for entry in &nodes {
        let Some((c, name)) = entry.split_once('-') else {
            continue;
        };
        if !card(c)
            || name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            continue;
        }
        let Some(g) = s.gpus.iter().find(|g| g.card.as_deref() == Some(c)) else {
            s.note(
                "warn",
                "orphan-connector",
                format!("{entry} has no visible DRM card. Recheck after hotplug settles."),
            );
            continue;
        };
        let p = port(&drm.join(entry), name, g.id.clone());
        if p.status == "unknown" || (p.status == "connected" && p.enabled.is_none()) {
            s.note(
                "warn",
                "port-state-unknown",
                format!("{entry}: status or enablement unavailable. Cannot establish scanout."),
            );
        }
        s.debug.push(format!(
            "{entry} -> {} ({}, enabled={:?}, DPMS={})",
            p.gpu,
            p.status,
            p.enabled,
            p.dpms.as_deref().unwrap_or("unknown")
        ));
        s.ports.push(p);
    }
    s.ports
        .sort_by(|a, b| (&a.gpu, &a.name).cmp(&(&b.gpu, &b.name)));
    s.gpus.sort_by(|a, b| a.id.cmp(&b.id));
    for i in 0..s.gpus.len() {
        let g = &s.gpus[i];
        if g.card.is_none() {
            let message = if g.driver.is_none() {
                "No bound PCI driver or DRM card is visible."
            } else {
                "Driver present but no DRM card is visible."
            };
            s.note(
                "warn",
                "no-drm-card",
                format!(
                    "{}: {message} Connector routing is unavailable for this GPU.",
                    g.id
                ),
            );
        }
    }
    if s.gpus.is_empty() {
        s.note(
            "warn",
            "no-gpus",
            "No visible PCI display devices or DRM cards. Check access to sysfs.",
        )
    }
    if s.ports.is_empty() {
        s.note("warn","no-ports","No DRM connectors reported. The session might be headless, virtualized or missing a display driver.")
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn write(dir: &Path, key: &str, value: &str) {
        let path = dir.join(key);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }

    fn pci(root: &Path, slot: &str, id: &str, driver: Option<&str>) -> PathBuf {
        let dir = root.join("sys/bus/pci/devices").join(slot);
        let (vendor, device) = id.split_once(':').unwrap();
        write(&dir, "class", "0x030000\n");
        write(&dir, "vendor", &format!("0x{vendor}\n"));
        write(&dir, "device", &format!("0x{device}\n"));
        if let Some(driver) = driver {
            let path = root.join("sys/bus/pci/drivers").join(driver);
            fs::create_dir_all(&path).unwrap();
            symlink(path, dir.join("driver")).unwrap();
        }
        dir
    }

    fn bind(root: &Path, name: &str, device: &Path) {
        let dir = root.join("sys/class/drm").join(name);
        fs::create_dir_all(&dir).unwrap();
        symlink(device, dir.join("device")).unwrap();
    }

    fn connector(root: &Path, name: &str, status: &str, enabled: &str) -> PathBuf {
        let dir = root.join("sys/class/drm").join(name);
        write(&dir, "status", status);
        write(&dir, "enabled", enabled);
        dir
    }

    #[test]
    fn mixed_outputs_are_associated_by_pci_slot_instead_of_card_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let intel = pci(root, "0000:00:02.0", "8086:9bc4", Some("i915"));
        let nvidia = pci(root, "0000:01:00.0", "10de:24dc", Some("nvidia"));
        let audio = pci(root, "0000:01:00.1", "10de:228b", Some("snd_hda_intel"));
        write(&audio, "class", "0x040300");
        write(&nvidia, "class", "0x030200");
        write(&nvidia, "boot_vga", "1");
        write(&nvidia, "power_state", "D0");
        write(&nvidia, "power/runtime_status", "active");
        write(root,"usr/share/hwdata/pci.ids","10de  NVIDIA\n\t24dc  GA104M [GeForce RTX 3080 Mobile]\n\t\t1234 5678  unrelated subsystem\n8086  Intel\n\t9bc4  UHD Graphics\n");
        bind(root, "card12", &intel);
        bind(root, "card0", &nvidia);
        let panel = connector(root, "card12-eDP-1", "connected\n", "enabled");
        write(&panel, "modes", "1920x1080\n1920x1080\n1280x720\n");
        connector(root, "card0-eDP-2", "disconnected", "disabled");
        connector(root, "card0-HDMI-A-1", "connected", "enabled");
        connector(root, "card0-DP-2", "connected", "disabled");
        let s = scan(root);
        assert_eq!(s.gpus.len(), 2);
        let igpu = &s.gpus[0];
        let dgpu = &s.gpus[1];
        assert_eq!(igpu.role, Role::Integrated);
        assert_eq!(igpu.card.as_deref(), Some("card12"));
        assert_eq!(dgpu.role, Role::Discrete);
        assert_eq!(dgpu.name, "GA104M [GeForce RTX 3080 Mobile]");
        assert_eq!(dgpu.pci_id, "10de:24dc");
        assert_eq!(dgpu.boot_vga, Some(true));
        assert_eq!(dgpu.runtime_status.as_deref(), Some("active"));
        assert_eq!(dgpu.power_state.as_deref(), Some("D0"));
        assert_eq!(s.ports.len(), 4);
        let panel = s.ports.iter().find(|p| p.active() && p.internal).unwrap();
        assert_eq!(panel.gpu, igpu.id);
        assert_eq!(panel.modes, ["1920x1080", "1280x720"]);
        let external = s.ports.iter().find(|p| p.active() && !p.internal).unwrap();
        assert_eq!(external.name, "HDMI-A-1");
        assert_eq!(external.gpu, dgpu.id);
        assert_eq!(s.ports.iter().filter(|p| p.active()).count(), 2);
    }

    #[test]
    fn amd_and_intel_roles_do_not_depend_on_the_vendor_or_boot_flag_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let gpu = pci(root, "0000:03:00.0", "1002:1681", Some("amdgpu"));
        write(&gpu, "boot_vga", "0");
        pci(root, "0000:06:00.0", "1002:73df", Some("amdgpu"));
        pci(root, "0000:07:00.0", "1002:ffff", None);
        pci(root, "0000:08:00.0", "8086:5690", Some("xe"));
        pci(root, "0000:09:00.0", "8086:ffff", None);
        let s = scan(root);
        assert_eq!(
            s.gpus.iter().map(|g| g.role).collect::<Vec<_>>(),
            [
                Role::Integrated,
                Role::Discrete,
                Role::Unknown,
                Role::Discrete,
                Role::Unknown
            ]
        );
    }

    #[test]
    fn unbound_gpu_and_virtual_drm_cards_remain_visible() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        pci(root, "0000:01:00.0", "10de:24dc", None);
        let virt = root.join("sys/devices/platform/vkms");
        fs::create_dir_all(&virt).unwrap();
        symlink("../../drivers/vkms", virt.join("driver")).unwrap();
        bind(root, "card7", &virt);
        connector(root, "card7-Virtual-1", "connected", "enabled");
        let s = scan(root);
        assert_eq!(s.gpus.len(), 2);
        assert!(s.gpus[0].driver.is_none() && s.gpus[0].card.is_none());
        assert!(s.findings.iter().any(|n| n.code == "no-drm-card"));
        assert_eq!(s.gpus[1].role, Role::Virtual);
        assert_eq!(s.ports[0].gpu, s.gpus[1].id);
        assert!(!s.ports[0].internal);
    }

    #[test]
    fn missing_or_inconsistent_state_does_not_invent_active_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let empty = scan(root);
        assert!(empty.gpus.is_empty() && empty.ports.is_empty());
        assert!(empty
            .findings
            .iter()
            .any(|n| n.code == "inventory-incomplete"));
        let intel = pci(root, "0000:00:02.0", "8086:9bc4", Some("i915"));
        bind(root, "card0", &intel);
        let display = connector(root, "card0-LVDS-1", "connected", "enabled");
        write(&display, "dpms", "Off");
        connector(root, "card0-DSI-1", "connected", "???");
        connector(root, "card0-HDMI-A-1", "unknown", "enabled");
        connector(root, "card8-HDMI-A-1", "connected", "enabled");
        let s = scan(root);
        assert_eq!(s.ports.len(), 3);
        assert_eq!(s.ports.iter().filter(|p| p.internal).count(), 2);
        assert!(!s.ports.iter().any(Port::active));
        assert!(s.findings.iter().any(|n| n.code == "orphan-connector"));
        assert!(s.findings.iter().any(|n| n.code == "port-state-unknown"));
    }

    #[test]
    fn report_is_bounded_and_excludes_private_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dmi = root.join("sys/class/dmi/id");
        write(&dmi, "sys_vendor", "Vendor");
        write(&dmi, "product_name", "My\x1b[0mLaptop\n");
        write(&dmi, "bios_version", &"a".repeat(5000));
        write(&dmi, "product_serial", "SECRET");
        write(&dmi, "product_uuid", "SECRET");
        write(root, "proc/cmdline", "SECRET");
        write(root, "proc/sys/kernel/osrelease", "6.1-test");
        let gpu = pci(root, "0000:00:02.0", "8086:9bc4", Some("i915"));
        bind(root, "card0", &gpu);
        let panel = connector(root, "card0-eDP-1", "connected", "enabled");
        write(&panel, "edid", "SECRET");
        let s = scan(root);
        assert_eq!(s.system.session, "unknown");
        assert_eq!(s.system.vendor, "Vendor");
        assert_eq!(s.system.kernel, "6.1-test");
        assert_eq!(s.system.bios.len(), 128);
        assert!(!s.system.model.contains('\x1b'));
        assert!(!serde_json::to_string(&s).unwrap().contains("SECRET"));
    }
}
