//! Model hints and observations are independent. No raw ACPI data is collected.
use crate::model::{Control, Role, Snapshot};

pub fn assess(s: &mut Snapshot) {
    let model = s.system.model.trim().to_ascii_lowercase();
    if matches!(
        model.as_str(),
        "alienware m15"
            | "alienware m17"
            | "alienware m15 r1"
            | "alienware m17 r1"
            | "alienware m15 r2"
            | "alienware m17 r2"
            | "alienware m15 r3"
            | "alienware m17 r3"
            | "alienware m15 r4"
            | "alienware m17 r4"
            | "alienware area-51m"
            | "alienware area-51m r2"
    ) {
        s.controls.push(Control {
            source: "catalog".into(),
            name: "graphics_amplifier".into(),
            value: "model listed by Dell".into(),
            choices: vec![],
        });
        s.note("info","amplifier.model","Dell lists this model for the Alienware Graphics Amplifier. Confirm the socket and attached hardware visually. An unused connector cannot establish panel routing.");
    }
    let panels: Vec<_> = s
        .ports
        .iter()
        .filter(|p| p.active() && p.internal)
        .collect();
    let intel = s
        .gpus
        .iter()
        .find(|g| g.role == Role::Integrated && g.vendor == "Intel");
    let Some(intel) = intel else { return };
    if panels.len() != 1 || panels[0].gpu != intel.id {
        return;
    }
    let intel_external = s.ports.iter().any(|p| !p.internal && p.gpu == intel.id);
    let rtx_hdmi = s.ports.iter().any(|p| {
        p.name.starts_with("HDMI-")
            && s.gpu(&p.gpu)
                .is_some_and(|g| g.role == Role::Discrete && g.vendor == "NVIDIA")
    });
    let alt_panel = s.ports.iter().any(|p| {
        p.internal
            && s.gpu(&p.gpu)
                .is_some_and(|g| g.role == Role::Discrete && g.vendor == "NVIDIA")
            && s.ports
                .iter()
                .any(|other| other.gpu == p.gpu && other.name.starts_with("HDMI-"))
    });
    if s.controls
        .iter()
        .any(|c| c.source == "owner" && c.name == "amplifier" && c.value == "connected")
    {
        s.note("warn","m17-reference.amplifier","An amplifier is connected. The discrete endpoints may belong to the external hardware.");
        return;
    }
    if s.gpus.iter().filter(|g| g.role == Role::Discrete).count() > 1 {
        s.note("warn","m17-reference.multiple","Multiple discrete GPUs are visible. Identify any eGPU or amplifier before drawing conclusions about the laptop sockets.");
        return;
    }
    let (kind,detail)=match (rtx_hdmi,intel_external,alt_panel){
        (true,false,true)=>("candidate","Like the m17 R4 Hybrid sample, Intel exposes only the panel, and NVIDIA exposes HDMI and an alternate panel endpoint. Compare a Dedicated boot to verify the switch."),
        (true,true,_)=>("partial","Intel drives the panel and NVIDIA exposes HDMI. Intel also lists external endpoints, a difference from the reference m17 R4."),
        (true,false,false)=>("partial","Intel drives the panel and NVIDIA lists HDMI. No alternate NVIDIA panel endpoint is visible. A MUX remains unproven."),
        (false,_,_)=>("unknown","Intel drives the panel. No NVIDIA HDMI endpoint is visible. Compare a Hybrid capture with both drivers loaded before identifying the wiring."),
    };
    s.note("info", &format!("m17-reference.{kind}"), detail);
}
