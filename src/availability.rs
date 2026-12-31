//! Separate the currently visible route from the evidence for other modes.
//! A hybrid panel establishes the iGPU display path, never persistent dGPU off.
use crate::{
    history::{ambiguous, graphics_driver, Seen},
    model::{Mode, Role, Snapshot},
    switches,
};

fn verdict(name: &str, status: &str, evidence: &str) -> Mode {
    Mode {
        name: name.into(),
        status: status.into(),
        evidence: evidence.into(),
    }
}

pub fn assess(s: &mut Snapshot, past: &[Seen]) {
    let fw = switches::detect(s);
    let has = |name, status| s.modes.iter().any(|m| m.name == name && m.status == status);
    let endpoint = |role| {
        s.ports
            .iter()
            .any(|p| p.internal && s.gpu(&p.gpu).is_some_and(|g| g.role == role))
    };
    let driver = |role| {
        s.gpus
            .iter()
            .any(|g| g.role == role && graphics_driver(g.driver.as_deref()))
    };
    let direct = has("Dedicated", "Observed");
    let hybrid = has("Hybrid", "Observed");
    let recorded = has("Integrated", "Recorded off");
    let integrated = hybrid
        || recorded
        || has("Integrated", "Panel observed")
        || has("Integrated", "Unverified");
    let had_igpu = past
        .iter()
        .any(|v| matches!(v, Seen::Hybrid | Seen::OffRecord | Seen::IntegratedPanel));
    let both_routes = (integrated || had_igpu) && (direct || past.contains(&Seen::Dedicated));
    let installed = s.controls.iter().any(|c| {
        c.source == "alienware-control" && c.name == "mux_module" && c.value == "installed"
    });
    // The same model can ship with fixed panels. This is at most a clue even
    // when the helper is installed and both drivers bind.
    let aw_clue = installed
        && s.system.model.eq_ignore_ascii_case("Alienware m17 R4")
        && driver(Role::Integrated)
        && driver(Role::Discrete)
        && s.gpus
            .iter()
            .any(|g| g.role == Role::Integrated && g.vendor == "Intel")
        && s.gpus
            .iter()
            .any(|g| g.role == Role::Discrete && g.vendor == "NVIDIA")
        && s.ports.iter().any(|p| {
            p.internal && p.active() && crate::history::max_resolution(p) == Some((1920, 1080))
        });
    let ambiguous = ambiguous(s);
    let dedicated = |status, why| verdict("Dedicated", status, why);
    let hybrid_mode = |status, why| verdict("Hybrid", status, why);
    let integrated_mode = |status, why| verdict("Integrated", status, why);
    let d = if direct {
        dedicated(
            "Observed",
            "The discrete GPU drives the internal panel now.",
        )
    } else if past.contains(&Seen::Dedicated) {
        dedicated(
            "Seen before",
            "A matching scan showed the discrete GPU driving the panel.",
        )
    } else if let Some(msg) = &fw.dedicated {
        dedicated("Advertised", msg)
    } else if fw.mux_hint {
        dedicated("Candidate","A switching control is visible. A working discrete panel route still needs confirmation.")
    } else if !ambiguous && endpoint(Role::Discrete) {
        dedicated(
            "Candidate",
            "A discrete GPU lists an internal connector. It may be unused.",
        )
    } else if !ambiguous && integrated && aw_clue {
        dedicated(
            "Candidate",
            "Both drivers and the m17 R4 MUX helper are installed. The panel route is untested.",
        )
    } else {
        dedicated(
            "Unknown",
            "No direct panel route established. External outputs alone cannot prove one.",
        )
    };
    let h = if hybrid {
        hybrid_mode("Observed","The integrated GPU drives the panel and a discrete graphics driver is bound. App offload is untested.")
    } else if past.contains(&Seen::Hybrid) {
        hybrid_mode(
            "Seen before",
            "A matching scan had an integrated panel and a discrete graphics driver together.",
        )
    } else if let Some(msg) = &fw.hybrid {
        hybrid_mode("Advertised", msg)
    } else if both_routes && driver(Role::Integrated) && driver(Role::Discrete) && !ambiguous {
        hybrid_mode("Likely","Both panel routes work. A scan with the integrated panel and discrete driver together would confirm Hybrid.")
    } else if fw.hybrid_hint {
        hybrid_mode("Candidate","A hybrid graphics setting is exposed. Its availability on this Linux installation is unverified.")
    } else if !ambiguous && direct && aw_clue {
        hybrid_mode("Candidate","Intel and NVIDIA drivers are bound. The m17 R4 MUX helper is installed but unloaded. The Intel panel path is unverified.")
    } else if !ambiguous
        && (both_routes
            || (direct && (endpoint(Role::Integrated) || fw.mux_hint))
            || (integrated
                && (fw.mux_hint
                    || endpoint(Role::Discrete)
                    || s.gpus.iter().any(|g| g.role == Role::Discrete))))
    {
        hybrid_mode("Candidate","Check for an integrated-driven panel and a bound discrete graphics driver in the same scan.")
    } else {
        hybrid_mode("Unknown","No conclusive evidence for an integrated panel working alongside a discrete graphics driver.")
    };
    let i = if recorded {
        integrated_mode("Recorded off","The Intel panel is active. Alienware Control recorded RTX power disabled during this wake period.")
    } else if past.contains(&Seen::OffRecord) {
        integrated_mode("Seen before","An earlier matching scan found an active Intel panel and an RTX-off record. This is historical power evidence.")
    } else if let Some(msg) = &fw.integrated {
        integrated_mode(
            "Advertised",
            &format!("{msg} Persistent discrete GPU shutdown is unverified."),
        )
    } else if fw.off_hint && (integrated || had_igpu) {
        integrated_mode("Candidate","An integrated panel route and a discrete GPU disable control were found. Sustained shutdown is unverified.")
    } else if integrated || had_igpu {
        integrated_mode("Candidate","The integrated GPU can drive the panel. A selectable integrated-only mode and sustained discrete GPU shutdown remain unverified.")
    } else if fw.off_hint {
        integrated_mode("Candidate","A discrete GPU disable control exists. The integrated panel route and physical shutdown are unverified.")
    } else {
        integrated_mode("Unknown","Need an integrated panel route and separate evidence that the discrete GPU can stay off.")
    };
    s.availability = vec![d, h, i];
}
