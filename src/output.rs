use crate::{
    html,
    model::{Snapshot, SCHEMA},
};
use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

pub fn summary(s: &Snapshot, debug: bool) -> String {
    let mut out = format!(
        "GPU Wiring {}  •  {}  •  Linux {}  •  {}\n",
        env!("CARGO_PKG_VERSION"),
        s.system.label(),
        s.system.kernel,
        s.system.session
    );
    let _ = writeln!(
        out,
        "Firmware {}  |  Unix time {}\n\nDISPLAY ROUTES",
        s.system.bios, s.unix_time
    );
    if s.ports.is_empty() {
        out += "  No DRM connectors visible.\n";
    }
    let mut ports: Vec<_> = s.ports.iter().collect();
    ports.sort_by_key(|p| (!p.internal, !p.active(), p.status != "connected"));
    for p in ports {
        let typ = if p.internal { "Panel" } else { "Port" };
        let state = if p.active() {
            "active"
        } else if p.status == "connected" {
            "connected, activity uncertain"
        } else {
            &p.status
        };
        let vendor = s.gpu(&p.gpu).map_or("Unknown", |g| g.vendor.as_str());
        let _ = writeln!(
            out,
            "  {typ} {:<12} ← {vendor} {}  [{state}]",
            p.name, p.gpu
        );
    }
    out += "\nMODE EVIDENCE\n";
    for m in &s.modes {
        let _ = writeln!(out, "  {:<11} {:<17} {}", m.name, m.status, m.evidence);
    }
    out += "\nCONTROLLERS\n";
    for g in &s.gpus {
        let _ = writeln!(
            out,
            "  {} · {} {} ({:?}, {})\n    {} · driver {} · runtime {} · PCI state {}",
            g.id,
            g.vendor,
            g.name,
            g.role,
            g.pci_id,
            g.card.as_deref().unwrap_or("no DRM card"),
            g.driver.as_deref().unwrap_or("not seen"),
            g.runtime_status.as_deref().unwrap_or("?"),
            g.power_state.as_deref().unwrap_or("?")
        );
    }
    out += "\nFINDINGS\n";
    for f in &s.findings {
        let _ = writeln!(out, "  [{}] {}  {}", f.level, f.code, f.text);
    }
    if debug {
        out += "\nDEBUG · EVIDENCE\n";
        for c in &s.controls {
            let _ = writeln!(
                out,
                "  {} / {} = {}  choices {:?}",
                c.source, c.name, c.value, c.choices
            );
        }
        for p in &s.ports {
            let _ = writeln!(
                out,
                "  {} / {} status={} enabled={:?} dpms={:?} advertised={:?}",
                p.gpu, p.name, p.status, p.enabled, p.dpms, p.modes
            );
        }
        for l in &s.debug {
            let _ = writeln!(out, "  {l}");
        }
    }
    out
}
/// A minimal, reviewable owner report. Never include imported text, session
/// timings, process details, BIOS revision, boot flags or a monitor identifier.
pub fn share(s: &Snapshot) -> String {
    let mut out = format!(
        "GPU Wiring {} · {}\n",
        env!("CARGO_PKG_VERSION"),
        s.system.label()
    );
    for (n, g) in s.gpus.iter().enumerate() {
        let _ = writeln!(
            out,
            "GPU {} · {} · {} · {:?} · {}",
            n + 1,
            g.vendor,
            g.pci_id,
            g.role,
            g.driver.as_deref().unwrap_or("no driver seen")
        );
        for p in s.ports.iter().filter(|p| p.gpu == g.id) {
            let state = if p.active() {
                "active"
            } else if p.status == "connected" {
                "detected, activity uncertain"
            } else {
                &p.status
            };
            let _ = writeln!(out, "  {} · {state}", p.name);
        }
    }
    for m in &s.modes {
        let _ = writeln!(out, "{} · {}", m.name, m.status);
    }
    for c in s.controls.iter().filter(|c| c.source == "owner") {
        let _ = writeln!(out, "Owner label {} · {}", c.name, c.value);
    }
    out+="Review before sharing. Add the physical socket, panel refresh rate and selected firmware mode if known.\n";
    out
}

pub fn create(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(dir)
}
pub fn file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}
pub fn save(dir: &Path, s: &Snapshot, export_html: bool) -> io::Result<()> {
    let files = [
        ("summary.txt", summary(s, false)),
        ("share.txt", share(s)),
        ("debug.log", summary(s, true)),
        ("report.json", serde_json::to_string_pretty(s)?),
    ];
    for (name, data) in files {
        file(&dir.join(name))?.write_all(data.as_bytes())?;
    }
    if export_html {
        file(&dir.join("report.html"))?.write_all(html::render(s).as_bytes())?;
    }
    Ok(())
}
pub fn load(path: &Path) -> Result<Snapshot, String> {
    let path = if path.is_dir() {
        path.join("report.json")
    } else {
        path.into()
    };
    let f = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = Vec::new();
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Expected a regular JSON file.".into());
    }
    f.take(4_194_305)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > 4_194_304 {
        return Err("Report exceeds 4 MiB.".into());
    }
    let s: Snapshot = serde_json::from_slice(&buf).map_err(|e| format!("Invalid report: {e}"))?;
    if s.schema != SCHEMA {
        return Err("Unsupported report version.".into());
    }
    if s.gpus.len() > 256
        || s.ports.len() > 2048
        || s.controls.len() > 2048
        || s.ports.iter().any(|p| s.gpu(&p.gpu).is_none())
    {
        return Err("Invalid or oversized inventory.".into());
    }
    Ok(s)
}
