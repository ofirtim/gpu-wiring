//! Diff connector observations using hardware identity rather than card numbers.
use crate::history::Record;
use crate::model::{Port, Role, Snapshot};
use std::collections::{BTreeMap, BTreeSet};

fn panel(s: &Snapshot) -> Option<(&Port, &crate::model::Gpu)> {
    let mut panels = s.ports.iter().filter(|p| p.internal && p.active());
    let port = panels.next()?;
    if panels.next().is_some() {
        return None;
    }
    Some((port, s.gpu(&port.gpu)?))
}
fn states(s: &Snapshot) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for g in &s.gpus {
        map.insert(
            format!("GPU {} {}", g.id, g.pci_id),
            format!(
                "{} · driver {} · {} · {}",
                g.vendor,
                g.driver.as_deref().unwrap_or("?"),
                g.runtime_status.as_deref().unwrap_or("?"),
                g.power_state.as_deref().unwrap_or("?")
            ),
        );
    }
    for p in &s.ports {
        let key = format!("{} / {}", p.gpu, p.name);
        if !p.modes.is_empty() {
            map.insert(format!("{key} advertised resolutions"), p.modes.join(", "));
        }
        map.insert(
            key,
            if p.active() {
                "active".into()
            } else {
                format!(
                    "{} (enabled {:?}, DPMS {})",
                    p.status,
                    p.enabled,
                    p.dpms.as_deref().unwrap_or("?")
                )
            },
        );
    }
    for c in &s.controls {
        let mut val = c.value.clone();
        if !c.choices.is_empty() {
            val += &format!(" (choices: {})", c.choices.join(", "));
        }
        map.entry(format!("{} / {}", c.source, c.name))
            .and_modify(|v| {
                v.push_str(" + ");
                v.push_str(&val);
            })
            .or_insert(val);
    }
    for (key, v) in [
        ("BIOS", &s.system.bios),
        ("Kernel", &s.system.kernel),
        ("Session", &s.system.session),
    ] {
        map.insert(key.into(), v.clone());
    }
    map
}

pub fn changed(a: &Snapshot, b: &Snapshot) -> bool {
    states(a) != states(b)
}

pub fn compare(a: &Snapshot, b: &Snapshot) -> Result<String, String> {
    if a.system.vendor != b.system.vendor || a.system.model != b.system.model {
        return Err("Different system models. Compare two snapshots from the same laptop.".into());
    }
    let mut out = format!(
        "GPU Wiring • {} • {} → {} (Unix time)\n",
        a.system.label(),
        a.unix_time,
        b.unix_time
    );
    if let (Some((p, g)), Some((q, h))) = (panel(a), panel(b)) {
        out += &format!(
            "Panel: {} {} ({}) → {} {} ({})\n",
            g.vendor, p.name, g.id, h.vendor, q.name, h.id
        );
        if matches!(
            (g.role, h.role),
            (Role::Integrated, Role::Discrete) | (Role::Discrete, Role::Integrated)
        ) && g.pci_id != h.pci_id
            && Record::observe(a)
                .zip(Record::observe(b))
                .is_some_and(|(left, right)| left.matches(&right))
        {
            out+="Panel controller changed between integrated and discrete. On the same laptop and panel this is strong evidence of a working display MUX.\n";
        } else {
            out += "No conclusive integrated/discrete route change. This does not exclude a MUX.\n";
        }
    } else {
        out += "Need one active internal display in both snapshots to evaluate a panel switch.\n";
    }
    let l = states(a);
    let r = states(b);
    let mut changes = 0;
    for k in l.keys().chain(r.keys()).collect::<BTreeSet<_>>() {
        if l.get(k) != r.get(k) {
            out += &format!(
                "  {k}: {} → {}\n",
                l.get(k).map(String::as_str).unwrap_or("not seen"),
                r.get(k).map(String::as_str).unwrap_or("not seen")
            );
            changes += 1;
        }
    }
    if changes == 0 {
        out += "No connector, driver, policy or power differences detected.\n";
    }
    out += "Mode evidence in each snapshot (without history)\n";
    for key in ["Dedicated", "Hybrid", "Integrated"] {
        let status = |s: &Snapshot| {
            s.modes
                .iter()
                .find(|m| m.name == key)
                .map(|m| m.status.clone())
                .unwrap_or_else(|| "Unknown".to_string())
        };
        out += &format!("  {key}: {} → {}\n", status(a), status(b));
    }
    out+="Socket names can change across boots. Confirm one physical connection at a time. No serial numbers are used to match these reports.\n";
    Ok(out)
}

/// Only summarize positive observations. Unknowns must never become negatives.
pub fn overview(list: &[Snapshot]) -> String {
    let mut out = String::new();
    for (mode, target) in [
        ("Dedicated", "Observed"),
        ("Hybrid", "Observed"),
        ("Integrated", "Recorded off"),
    ] {
        let seen = list
            .iter()
            .any(|s| s.modes.iter().any(|m| m.name == mode && m.status == target));
        out += &format!("  {mode}: {}\n", if seen { target } else { "inconclusive" });
    }
    out
}
