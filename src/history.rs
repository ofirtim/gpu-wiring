//! Small per-user memory of directly observed layouts. Never cache an inference,
//! imported prose, the user's paths, raw reports or a machine identifier.
use crate::model::{Role, Snapshot};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Seen {
    Dedicated,
    Hybrid,
    IntegratedPanel,
    OffRecord,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    vendor: String,
    model: String,
    bios: String,
    panel_pixels: (u16, u16),
    integrated: Option<String>,
    discrete: Option<String>,
    layout: Seen,
}

pub fn ambiguous(s: &Snapshot) -> bool {
    let count = |role| s.gpus.iter().filter(|g| g.role == role).count();
    count(Role::Discrete) > 1
        || count(Role::Integrated) > 1
        || count(Role::Unknown) > 0
        || s.controls
            .iter()
            .any(|c| c.source == "owner" && c.name == "amplifier" && c.value == "connected")
}

pub(crate) fn graphics_driver(name: Option<&str>) -> bool {
    matches!(
        name,
        Some("nvidia" | "nouveau" | "i915" | "xe" | "amdgpu" | "radeon")
    )
}

fn pci_key(s: &Snapshot, role: Role) -> Option<String> {
    let g = s.gpus.iter().find(|g| g.role == role)?;
    let valid = |v: &str, split: &[usize]| {
        v.bytes().enumerate().all(|(i, b)| {
            if split.contains(&i) {
                b == b':'
            } else if i == 10 {
                b == b'.'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    };
    (g.id.len() == 12 && g.pci_id.len() == 9 && valid(&g.id, &[4, 7]) && valid(&g.pci_id, &[4]))
        .then(|| format!("{} {}", g.id, g.pci_id))
}

pub(crate) fn max_resolution(p: &crate::model::Port) -> Option<(u16, u16)> {
    p.modes
        .iter()
        .filter_map(|m| {
            let (w, h) = m.split_once('x')?;
            Some((w.parse::<u16>().ok()?, h.parse::<u16>().ok()?))
        })
        .filter(|(w, h)| *w > 0 && *h > 0)
        .max_by_key(|&(w, h)| u32::from(w) * u32::from(h))
}

impl Record {
    pub fn observe(s: &Snapshot) -> Option<Self> {
        let sys = &s.system;
        if ambiguous(s)
            || [&sys.vendor, &sys.model, &sys.bios]
                .iter()
                .any(|v| v.trim().is_empty() || v.len() > 128 || v.chars().any(char::is_control))
        {
            return None;
        }
        let mut panels = s.ports.iter().filter(|p| p.internal && p.active());
        let p = panels.next()?;
        if panels.next().is_some() {
            return None;
        }
        let panel_pixels = max_resolution(p)?;
        let integrated = pci_key(s, Role::Integrated);
        let discrete = pci_key(s, Role::Discrete);
        if s.gpus.iter().any(|g| {
            (g.role == Role::Integrated && integrated.is_none())
                || (g.role == Role::Discrete && discrete.is_none())
        }) {
            return None;
        }
        let driver = s
            .gpus
            .iter()
            .any(|g| g.role == Role::Discrete && graphics_driver(g.driver.as_deref()));
        // Reconstruct from raw observations, even for pre-availability reports.
        // Never learn from a saved "Candidate", "Likely" or rendered verdict.
        let layout = match s.gpu(&p.gpu)?.role {
            Role::Discrete if discrete.is_some() => Seen::Dedicated,
            Role::Integrated if integrated.is_some() => {
                if driver && discrete.is_some() {
                    Seen::Hybrid
                } else if sys.model.eq_ignore_ascii_case("Alienware m17 R4")
                    && p.gpu == "0000:00:02.0"
                    && s.gpu(&p.gpu)?.pci_id.starts_with("8086:")
                    && !s
                        .gpus
                        .iter()
                        .any(|g| g.role == Role::Discrete || g.pci_id.starts_with("10de:"))
                    && s.controls.iter().any(|c| {
                        c.source == "alienware-control"
                            && c.name == "rtx_off_record"
                            && c.value == "fresh"
                    })
                {
                    Seen::OffRecord
                } else {
                    Seen::IntegratedPanel
                }
            }
            _ => return None,
        };
        Some(Self {
            vendor: sys.vendor.clone(),
            model: sys.model.clone(),
            bios: sys.bios.clone(),
            panel_pixels,
            integrated,
            discrete,
            layout,
        })
    }

    pub(crate) fn matches(&self, b: &Self) -> bool {
        // A powered-down dGPU may disappear. Require at least one shared GPU
        // and reject a mismatch for any GPU present on both boots.
        let common = |a: &Option<String>, b: &Option<String>| a.is_some() && b.is_some();
        self.vendor == b.vendor
            && self.model == b.model
            && self.bios == b.bios
            && self.panel_pixels == b.panel_pixels
            && (common(&self.integrated, &b.integrated) || common(&self.discrete, &b.discrete))
            && (!common(&self.integrated, &b.integrated) || self.integrated == b.integrated)
            && (!common(&self.discrete, &b.discrete) || self.discrete == b.discrete)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    records: Vec<Record>,
}
impl History {
    /// Incorporate an explicitly supplied comparison only after checking it
    /// against the live probe. Earlier evidence is never a current power signal.
    pub fn apply(&mut self, s: &mut Snapshot, previous: Option<&Snapshot>) -> bool {
        let Some(now) = Record::observe(s) else {
            s.debug.push("Automatic history matching skipped. Need one active panel, known PCI identities and unambiguous hardware.".into());
            return false;
        };
        if let Some(prior) = previous.and_then(Record::observe) {
            if now.matches(&prior) {
                self.remember(prior);
            } else {
                s.debug.push("The comparison report does not match this hardware and firmware closely enough to infer capabilities.".into());
            }
        }
        let past = self.matches(&now);
        s.debug.push(format!("Earlier compatible layouts: {past:?}. A model, BIOS, panel resolution and shared PCI address and ID must agree. No unique machine identifier is collected."));
        crate::availability::assess(s, &past);
        if (now.layout == Seen::Dedicated && past.iter().any(|m| *m != Seen::Dedicated))
            || (now.layout != Seen::Dedicated && past.contains(&Seen::Dedicated))
        {
            s.note("info","mux.history","Matching captures show both integrated and discrete panel ownership. On the same physical panel this is strong evidence of a working MUX.");
        }
        self.remember(now);
        true
    }
    /// Retain at most one compatible observation per layout.
    fn remember(&mut self, record: Record) {
        self.records
            .retain(|old| old.layout != record.layout && old.matches(&record));
        self.records.push(record);
    }
    fn matches(&self, current: &Record) -> Vec<Seen> {
        self.records
            .iter()
            .filter(|r| r.matches(current))
            .map(|r| r.layout)
            .collect()
    }
    pub fn directory() -> Option<PathBuf> {
        let base = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".local/state"))
            })?;
        Some(base.join("gpu-wiring"))
    }
    pub fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("routes-v1.json");
        if !dir.try_exists()? {
            return Ok(Self::default());
        }
        private_directory(dir)?;
        let info = match fs::symlink_metadata(&path) {
            Ok(v) => v,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        if !info.is_file() || info.permissions().mode() & 0o077 != 0 || info.len() > 8192 {
            return Err(io::Error::other("unexpected history file"));
        }
        let mut buf = Vec::new();
        fs::File::open(path)?.take(8193).read_to_end(&mut buf)?;
        let h: Self = serde_json::from_slice(&buf)?;
        if h.records.len() > 4 || buf.len() > 8192 {
            return Err(io::Error::other("invalid history size"));
        }
        Ok(h)
    }
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(dir)?;
        private_directory(dir)?;
        let tmp = dir.join(format!(".routes-{}.tmp", std::process::id()));
        let mut file = crate::output::file(&tmp)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec(self)?)?;
            file.sync_all()?;
            fs::rename(&tmp, dir.join("routes-v1.json"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

fn private_directory(dir: &Path) -> io::Result<()> {
    let info = fs::symlink_metadata(dir)?;
    if !info.is_dir() || info.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::other("expected a private history directory"));
    }
    Ok(())
}
