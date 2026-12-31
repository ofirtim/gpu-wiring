//! Keep what is observable separate from product documentation and policy.
use crate::model::{Mode, Port, Role, Snapshot};
use std::collections::BTreeSet;

fn role(s: &Snapshot, p: &Port) -> Role {
    s.gpu(&p.gpu).map_or(Role::Unknown, |g| g.role)
}

fn hint(s: &Snapshot) -> Option<&'static str> {
    let model = s.system.model.trim().to_ascii_lowercase();
    match model.strip_prefix("alienware ")?.trim() {
        "m15 r3" | "m17 r3" => Some("Owners report reboot switching on 144 Hz G-SYNC panels. A 300 Hz panel may be fixed to NVIDIA."),
        "m15 r4" | "m17 r4" => Some("Selected 144 Hz configurations support panel switching. Check the exact panel and firmware."),
        "m15 ryzen ed. r5" | "m15 ryzen edition r5" | "m15 r5" | "m15 r6" | "m15 r7" | "m15 r7 amd" | "m17 r5 amd" |
        "m16 r1" | "m16 r1 amd" | "m16 r2" | "m18 r1" | "m18 r1 amd" | "m18 r2" |
        "x14" | "x14 r1" | "x14 r2" | "x15 r1" | "x15 r2" | "x16 r1" | "x16 r2" | "x17 r1" | "x17 r2" |
        "16 area-51 aa16250" | "18 area-51 aa18250" | "16 aurora ac16250" | "16x aurora ac16251" =>
            Some("Some configurations support a display switch. Panel, firmware and OS support vary."),
        _ => None,
    }
}
fn add(s: &mut Snapshot, name: &str, status: &str, evidence: impl Into<String>) {
    s.modes.push(Mode {
        name: name.into(),
        status: status.into(),
        evidence: evidence.into(),
    });
}

pub fn diagnose(s: &mut Snapshot) {
    let igpu = s.gpus.iter().any(|g| g.role == Role::Integrated);
    let dgpu = s.gpus.iter().any(|g| g.role == Role::Discrete);
    let has_nv = s.gpus.iter().any(|g| g.pci_id.starts_with("10de:"));
    let internal: Vec<_> = s
        .ports
        .iter()
        .filter(|p| p.internal && p.active())
        .collect();
    let panel = if internal.len() == 1 {
        role(s, internal[0])
    } else {
        Role::Unknown
    };
    let d_endpoint = s
        .ports
        .iter()
        .any(|p| p.internal && role(s, p) == Role::Discrete);
    let i_endpoint = s
        .ports
        .iter()
        .any(|p| p.internal && role(s, p) == Role::Integrated);
    let d_output = s
        .ports
        .iter()
        .any(|p| !p.internal && p.active() && role(s, p) == Role::Discrete);
    let driver = s.gpus.iter().any(|g| {
        g.role == Role::Discrete
            && matches!(
                g.driver.as_deref(),
                Some("amdgpu" | "nvidia" | "nouveau" | "i915" | "xe" | "radeon")
            )
    });
    let known_control = s.controls.iter().any(|c| {
        let k = c.name.to_ascii_lowercase().replace([' ', '_', '-'], "");
        (c.source == "alienware-control" && c.name == "mux_module" && c.value == "loaded")
            || matches!(c.source.as_str(), "firmware" | "platform")
                && (k.starts_with("hybridgraphics")
                    || k.starts_with("enablehybridgraphics")
                    || matches!(
                        k.as_str(),
                        "gpumuxmode"
                            | "graphicsmux"
                            | "gpumode"
                            | "muxswitch"
                            | "advancedoptimus"
                            | "switchablegraphics"
                            | "graphicsmode"
                            | "graphicsswitch"
                    ))
    });
    let fresh = s.controls.iter().any(|c| {
        c.source == "alienware-control" && c.name == "rtx_off_record" && c.value == "fresh"
    });
    let n = internal.len();
    s.debug.push(format!("Routing evidence: {n} enabled internal connector(s), panel role {panel:?}, integrated endpoint {i_endpoint}, discrete endpoint {d_endpoint}, switch setting {known_control}, fresh RTX record {fresh}."));
    if let Some(detail) = hint(s) {
        s.note(
            "info",
            "catalog",
            format!("Model clue only. {detail} See the Alienware panel guide."),
        );
    }
    if n == 0 {
        s.note("warn","panel-unobserved","No active internal panel was identified. Open the lid, enable the laptop screen and scan from the running desktop. External screens alone cannot determine panel routing.");
    }
    if n > 1 {
        s.note("warn","panel-ambiguous","More than one internal endpoint is active. A single panel owner cannot be established.");
    }
    if n == 1 && panel == Role::Unknown {
        s.note("warn","unknown-panel-gpu","The internal connector is mapped, but its controller could not be classified. Check the driver and PCI identity.");
    }
    if !dgpu {
        s.note("info","no-discrete-visible","No confirmed discrete GPU is currently visible. It could be powered down, hidden, absent or unclassified. One scan cannot rule it out.");
    }
    if igpu && dgpu && i_endpoint && d_endpoint {
        s.note("info","dual-panel-endpoints","Both GPUs expose internal display endpoints. A spare endpoint may be unused. Compare two boots with the same panel to establish an actual route change.");
    }
    if panel == Role::Integrated && d_output {
        s.note("info","split-display","An external screen is active on the discrete GPU while the panel is on integrated graphics. The external screen can keep that GPU awake.");
    }
    let mut alerts = Vec::new();
    let mut external = BTreeSet::new();
    for p in s.ports.iter().filter(|p| !p.internal) {
        if p.status == "connected" && !p.active() {
            alerts.push(format!("{} on {} detects a display but active output is unconfirmed. Check display settings, dock and cable.",p.name,p.gpu));
        }
        if role(s, p) == Role::Discrete {
            external.insert(format!("{} on {}", p.name, p.gpu));
        }
    }
    for a in alerts {
        s.note("warn", "connected-inactive", a);
    }
    if !external.is_empty() {
        s.note("info","external-route",format!("Discrete endpoints: {}. These paths may be lost if that GPU is disabled. Confirm the physical socket with one monitor at a time.", external.into_iter().collect::<Vec<_>>().join(", ")));
    }
    if known_control {
        s.note("info","firmware-hint","A switching control or module is visible. Check another boot to verify that this panel changes controllers.");
    }
    if panel == Role::Discrete {
        add(s,"Dedicated","Observed","The enabled internal panel is driven directly by a discrete GPU. A fixed connection can look identical to a switched one.");
    } else if d_endpoint || known_control {
        add(s,"Dedicated","Candidate","A panel endpoint, switching control or MUX module suggests a direct route. Confirm it with a discrete-driven panel scan.");
    } else {
        add(s,"Dedicated","Unknown","No discrete panel path was established. A discrete HDMI port or GPU alone is insufficient.");
    }
    if panel == Role::Integrated && driver {
        add(s,"Hybrid","Observed","The integrated GPU drives the panel alongside a discrete graphics driver. App rendering and offload support need separate evidence.");
    } else if panel == Role::Integrated && dgpu {
        add(s,"Hybrid","Unverified","The panel uses integrated graphics. A discrete device is visible but no usable graphics driver was identified.");
    } else if (panel == Role::Discrete && (i_endpoint || known_control))
        || (panel == Role::Integrated && known_control && fresh)
    {
        add(s,"Hybrid","Candidate","Check for an integrated-driven panel with a discrete graphics driver after a supported mode change.");
    } else {
        add(
            s,
            "Hybrid",
            "Unknown",
            "Need an active integrated panel and a discrete GPU with a graphics driver.",
        );
    }
    if panel == Role::Integrated && fresh && !has_nv && !dgpu {
        add(s,"Integrated","Recorded off","Intel drives the panel. Alienware Control recorded RTX power disabled in the current wake period. Wattage is unknown.");
    } else if panel == Role::Integrated
        && !dgpu
        && s.gpus
            .iter()
            .all(|g| matches!(g.role, Role::Integrated | Role::Virtual))
    {
        add(s,"Integrated","Panel observed","The integrated panel works and no discrete GPU is visible. Physical shutdown and a selectable Intel/AMD-only mode remain unverified.");
    } else if panel == Role::Integrated {
        add(s,"Integrated","Unverified","An integrated panel is active. A visible or unclassified GPU, even when idle, does not prove a persistent discrete GPU lockout.");
    } else {
        add(
            s,
            "Integrated",
            "Unknown",
            "Need a working integrated panel route and separate evidence of discrete GPU shutdown.",
        );
    }
    s.note("info","next-step","Save a baseline with the panel on. Attach a monitor to one socket and rescan. Compare two reports to see route changes. Use only modes already supported by your laptop.");
}
