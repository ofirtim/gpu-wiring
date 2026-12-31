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
        internal: name.starts_with("eDP"),
        status: if active { "connected" } else { "disconnected" }.into(),
        enabled: Some(active),
        dpms: Some(if active { "On" } else { "Off" }.into()),
        ..Default::default()
    }
}
fn system() -> Snapshot {
    Snapshot {
        schema: SCHEMA,
        system: System {
            vendor: "Example".into(),
            model: "Example Laptop".into(),
            ..Default::default()
        },
        gpus: vec![
            gpu("i", "Intel", "8086:9bc4", Role::Integrated, "i915"),
            gpu("n", "NVIDIA", "10de:24dc", Role::Discrete, "nvidia"),
        ],
        ports: vec![
            port("i", "eDP-1", true),
            port("n", "eDP-2", false),
            port("n", "HDMI-A-1", true),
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
    t.ports[0] = port("i", "eDP-1", false);
    t.ports[1] = port("n", "eDP-2", true);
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
    b.ports[1] = port("n", "eDP-2", true);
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
    b.ports[2].modes.push("1920x1080".into());
    assert!(compare::changed(&a, &b));
    assert!(compare::compare(&a, &b).unwrap().contains("1920x1080"));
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
