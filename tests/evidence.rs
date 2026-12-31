use gpu_wiring::{
    compare,
    diagnose::diagnose,
    model::{Control, Gpu, Port, Role, Snapshot, System, SCHEMA},
    output, research,
};
fn gpu(id: &str, vendor: &str, pci: &str, role: Role, driver: &str) -> Gpu {
    Gpu {
        id: id.into(),
        vendor: vendor.into(),
        pci_id: pci.into(),
        role,
        driver: Some(driver.into()),
        ..Default::default()
    }
}
fn port(gpu: &str, name: &str, active: bool) -> Port {
    Port {
        gpu: gpu.into(),
        name: name.into(),
        modes: vec!["1920x1080".into()],
        internal: name.starts_with("eDP"),
        status: if active { "connected" } else { "disconnected" }.into(),
        enabled: Some(active),
        dpms: Some(if active { "On" } else { "Off" }.into()),
    }
}
fn system() -> Snapshot {
    Snapshot {
        schema: SCHEMA,
        system: System {
            vendor: "Example".into(),
            model: "Example Laptop".into(),
            bios: "1.0".into(),
            ..Default::default()
        },
        gpus: vec![
            gpu(
                "0000:00:02.0",
                "Intel",
                "8086:9bc4",
                Role::Integrated,
                "i915",
            ),
            gpu(
                "0000:01:00.0",
                "NVIDIA",
                "10de:24dc",
                Role::Discrete,
                "nvidia",
            ),
        ],
        ports: vec![
            port("0000:00:02.0", "eDP-1", true),
            port("0000:01:00.0", "eDP-2", false),
            port("0000:01:00.0", "HDMI-A-1", true),
        ],
        ..Default::default()
    }
}
fn status(s: &Snapshot, mode: &str) -> String {
    let mut s = s.clone();
    diagnose(&mut s);
    s.modes.into_iter().find(|m| m.name == mode).unwrap().status
}
#[test]
fn routes_and_mux_are_distinct() {
    let mut s = system();
    research::assess(&mut s);
    assert!(s
        .findings
        .iter()
        .any(|f| f.code == "m17-reference.candidate"));
    assert_eq!(status(&s, "Dedicated"), "Candidate");
    assert_eq!(status(&s, "Hybrid"), "Observed");
    assert_eq!(status(&s, "Integrated"), "Unverified");
    let mut t = s.clone();
    t.ports[0] = port("0000:00:02.0", "eDP-1", false);
    t.ports[1] = port("0000:01:00.0", "eDP-2", true);
    assert_eq!(status(&t, "Dedicated"), "Observed");
    assert!(compare::compare(&s, &t)
        .unwrap()
        .contains("strong evidence"));
    t.system.model = "Different".into();
    assert!(compare::compare(&s, &t).is_err());
}
#[test]
fn external_gpu_is_not_internal_mux_evidence() {
    let mut s = system();
    s.gpus
        .push(gpu("egpu", "NVIDIA", "10de:2684", Role::Discrete, "nvidia"));
    s.ports[2].gpu = "egpu".into();
    research::assess(&mut s);
    assert!(s
        .findings
        .iter()
        .any(|f| f.code == "m17-reference.multiple"));
    assert!(!s
        .findings
        .iter()
        .any(|f| f.code == "m17-reference.candidate"));
}
#[test]
fn hdmi_only_or_acpi_output_selector_cannot_prove_mux() {
    let mut s = system();
    s.ports.remove(1);
    s.controls.push(Control {
        source: "firmware".into(),
        name: "DiscreteGraphicsControllerDirectOutputMode".into(),
        value: "Enabled".into(),
        ..Default::default()
    });
    assert_eq!(status(&s, "Dedicated"), "Unknown");
    s.ports.remove(0);
    assert_eq!(status(&s, "Hybrid"), "Unknown");
}
#[test]
fn idle_unbound_or_absent_is_not_confirmed_off() {
    let mut s = system();
    s.gpus[1].runtime_status = Some("suspended".into());
    s.gpus[1].power_state = Some("D3cold".into());
    s.ports.pop();
    assert_eq!(status(&s, "Integrated"), "Unverified");
    s.gpus[1].driver = None;
    assert_eq!(status(&s, "Hybrid"), "Unverified");
    s.gpus.pop();
    s.ports.pop();
    assert_eq!(status(&s, "Integrated"), "Panel observed");
}
#[test]
fn panel_ambiguity_or_standby_is_inconclusive() {
    let a = system();
    let mut b = a.clone();
    b.ports[1] = port("0000:01:00.0", "eDP-2", true);
    assert_eq!(status(&b, "Dedicated"), "Candidate");
    assert!(!compare::compare(&a, &b)
        .unwrap()
        .contains("strong evidence"));
    b.ports[1].dpms = Some("Off".into());
    assert_eq!(status(&b, "Hybrid"), "Observed");
    b.ports[0].enabled = None;
    assert_eq!(status(&b, "Hybrid"), "Unknown");
}
#[test]
fn drm_renumbering_is_ignored_but_monitor_modes_are_compared() {
    let a = system();
    let mut b = a.clone();
    b.gpus[1].card = Some("card22".into());
    assert!(!compare::changed(&a, &b));
    b.ports[2].modes.push("2560x1440".into());
    assert!(compare::changed(&a, &b));
    assert!(compare::compare(&a, &b).unwrap().contains("2560x1440"));
}
#[test]
fn minimal_share_report_omits_debug_firmware_and_paths() {
    let mut s = system();
    s.system.bios = "UNSHARED".into();
    s.debug.push("UNSHARED".into());
    s.findings.clear();
    s.note("info", "test", "UNSHARED");
    s.unix_time = 123456789;
    let text = output::share(&s);
    assert!(!text.contains("UNSHARED") && !text.contains("123456789"));
    assert!(text.contains("HDMI-A-1"));
}

use gpu_wiring::history::History;

fn dedicated() -> Snapshot {
    let mut s = system();
    s.ports = vec![
        port("0000:01:00.0", "eDP-1", true),
        port("0000:01:00.0", "HDMI-A-1", true),
    ];
    s
}
fn m17(s: &mut Snapshot) {
    s.system.vendor = "Alienware".into();
    s.system.model = "Alienware m17 R4".into();
}
fn integrated() -> Snapshot {
    let mut s = system();
    m17(&mut s);
    s.gpus.truncate(1);
    s.ports.truncate(1);
    s.controls
        .push(control("alienware-control", "rtx_off_record", "fresh"));
    s
}
fn control(source: &str, name: &str, value: &str) -> Control {
    Control {
        source: source.into(),
        name: name.into(),
        value: value.into(),
        choices: vec![],
    }
}
fn availability(s: &Snapshot, name: &str) -> String {
    s.availability
        .iter()
        .find(|m| m.name == name)
        .unwrap()
        .status
        .clone()
}
#[test]
fn one_boot_distinguishes_hybrid_from_power_off_and_fixed_graphics() {
    let mut h = system();
    h.ports.remove(1);
    diagnose(&mut h);
    assert_eq!(availability(&h, "Dedicated"), "Unknown");
    assert_eq!(availability(&h, "Hybrid"), "Observed");
    assert_eq!(availability(&h, "Integrated"), "Candidate");
    assert!(h.availability[2].evidence.contains("unverified"));
    let mut d = dedicated();
    diagnose(&mut d);
    assert_eq!(availability(&d, "Hybrid"), "Unknown");
    assert_eq!(availability(&d, "Integrated"), "Unknown");
    let mut amp = system();
    amp.controls
        .push(control("owner", "amplifier", "connected"));
    diagnose(&mut amp);
    assert_ne!(availability(&amp, "Hybrid"), "Observed");
    assert!(!History::default().apply(&mut amp, None));
}
#[test]
fn explicit_choices_beat_hints_but_cannot_override_observations() {
    let mut s = dedicated();
    let mut fw = control("firmware", "GraphicsMode", "Auto");
    fw.choices = vec!["Dedicated".into(), "MSHybrid".into(), "iGPU Only".into()];
    s.controls.push(fw);
    diagnose(&mut s);
    assert_eq!(availability(&s, "Dedicated"), "Observed");
    assert_eq!(availability(&s, "Hybrid"), "Advertised");
    assert_eq!(availability(&s, "Integrated"), "Advertised");
    assert!(s.availability[2].evidence.contains("unverified"));
    let mut other = dedicated();
    other
        .controls
        .push(control("firmware", "EnableHybridGraphics", "Disabled"));
    diagnose(&mut other);
    assert_eq!(availability(&other, "Hybrid"), "Candidate");
    assert_eq!(availability(&other, "Integrated"), "Unknown");
}
#[test]
fn helper_requires_a_compatible_model_drivers_and_panel() {
    let mut d = dedicated();
    d.controls
        .push(control("alienware-control", "mux_module", "installed"));
    let check = |mut s: Snapshot| {
        diagnose(&mut s);
        availability(&s, "Hybrid")
    };
    assert_eq!(check(d.clone()), "Unknown");
    m17(&mut d);
    assert_eq!(check(d.clone()), "Candidate");
    let mut other = d.clone();
    other.gpus[1].driver = None;
    assert_eq!(check(other), "Unknown");
    d.ports[0].modes.push("3840x2160".into());
    assert_eq!(check(d), "Unknown");
}
#[test]
fn prior_routes_survive_a_restart_without_becoming_current() {
    let mut history = History::default();
    let mut first = integrated();
    diagnose(&mut first);
    assert!(history.apply(&mut first, None));
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("state");
    history.save(&dir).unwrap();
    let mut h = History::load(&dir).unwrap();
    let mut d = dedicated();
    m17(&mut d);
    diagnose(&mut d);
    h.apply(&mut d, None);
    assert_eq!(availability(&d, "Dedicated"), "Observed");
    assert_eq!(availability(&d, "Hybrid"), "Likely");
    assert_eq!(availability(&d, "Integrated"), "Seen before");
    assert_eq!(d.modes[2].status, "Unknown");
    assert!(d.findings.iter().any(|f| f.code == "mux.history"));
    let mut hybrid = system();
    m17(&mut hybrid);
    diagnose(&mut hybrid);
    h.apply(&mut hybrid, None);
    assert_eq!(availability(&hybrid, "Hybrid"), "Observed");
    assert_eq!(availability(&hybrid, "Dedicated"), "Seen before");
    let mut again = dedicated();
    m17(&mut again);
    diagnose(&mut again);
    h.apply(&mut again, None);
    assert_eq!(availability(&again, "Hybrid"), "Seen before");
    assert_eq!(availability(&again, "Integrated"), "Seen before");
}
#[test]
fn ignore_stale_markers_and_imported_text() {
    let mut old = integrated();
    old.controls[0].value = "stale".into();
    let mut json = serde_json::to_value(&old).unwrap();
    json.as_object_mut().unwrap().remove("availability");
    json["modes"] =
        serde_json::json!([{"name":"Integrated","status":"Recorded off","evidence":"forged"}]);
    let old = serde_json::from_value::<Snapshot>(json).unwrap();
    let mut d = dedicated();
    m17(&mut d);
    diagnose(&mut d);
    History::default().apply(&mut d, Some(&old));
    assert_eq!(availability(&d, "Integrated"), "Candidate");
    assert_eq!(availability(&d, "Hybrid"), "Likely");
    assert!(!output::summary(&d, true).contains("forged"));
}
#[test]
fn history_and_explicit_comparison_reject_conflicts_consistently() {
    let mut d = dedicated();
    m17(&mut d);
    diagnose(&mut d);
    for case in 0..7 {
        let mut old = integrated();
        match case {
            0 => old.system.bios = "another".into(),
            1 => old.ports[0].modes.push("3840x2160".into()),
            2 => old.gpus[0].pci_id = "8086:1234".into(),
            3 => old.ports[0].modes.clear(),
            4 => old
                .controls
                .push(control("owner", "amplifier", "connected")),
            5 => old.ports.push(old.ports[0].clone()),
            _ => old.gpus[0].id = "0000:00:03.0".into(),
        }
        let mut now = d.clone();
        History::default().apply(&mut now, Some(&old));
        assert_eq!(availability(&now, "Integrated"), "Unknown");
        assert!(!compare::compare(&old, &now)
            .unwrap()
            .contains("strong evidence"));
    }
}
#[test]
fn history_is_minimal_private_and_ignores_symlinks() {
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    let mut s = integrated();
    s.debug.push("DO_NOT_COPY".into());
    s.system.session = "DO_NOT_COPY".into();
    s.unix_time = 123456789;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("private");
    let path = dir.join("routes-v1.json");
    let mut history = History::default();
    history.apply(&mut s, None);
    history.save(&dir).unwrap();
    for p in [&dir, &path] {
        assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o077, 0);
    }
    let data = fs::read_to_string(&path).unwrap();
    assert!(!data.contains("DO_NOT_COPY") && !data.contains("123456789"));
    let link = tmp.path().join("link");
    symlink(&dir, &link).unwrap();
    assert!(History::load(&link).is_err());
    assert!(history.save(&link).is_err());
    let other = dir.join("other");
    fs::rename(&path, &other).unwrap();
    symlink(&other, &path).unwrap();
    assert!(History::load(&dir).is_err());
}
