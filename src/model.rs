use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub schema: u32,
    pub unix_time: u64,
    pub system: System,
    pub gpus: Vec<Gpu>,
    pub ports: Vec<Port>,
    pub controls: Vec<Control>,
    pub debug: Vec<String>,
    pub findings: Vec<Finding>,
    pub modes: Vec<Mode>,
    /// Evidence for modes available across boots, separate from the live snapshot.
    #[serde(default)]
    pub availability: Vec<Mode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct System {
    pub vendor: String,
    pub model: String,
    pub bios: String,
    pub kernel: String,
    pub session: String,
}
impl System {
    pub fn label(&self) -> String {
        let name = if self
            .model
            .to_ascii_lowercase()
            .starts_with(&self.vendor.to_ascii_lowercase())
        {
            self.model.clone()
        } else {
            format!("{} {}", self.vendor, self.model).trim().to_owned()
        };
        if name.is_empty() {
            "Unidentified system".into()
        } else {
            name
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Integrated,
    Discrete,
    #[default]
    Unknown,
    Virtual,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Gpu {
    pub id: String,           // PCI BDF or a fallback identifier
    pub card: Option<String>, // cardN
    pub vendor: String,       // e.g. NVIDIA, Intel, AMD
    pub pci_id: String,       // lowercase 10de:24dc without 0x
    pub name: String,
    pub role: Role,
    pub driver: Option<String>,
    pub boot_vga: Option<bool>,
    pub runtime_status: Option<String>,
    pub power_state: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Port {
    pub gpu: String,  // Gpu.id
    pub name: String, // eDP-1, HDMI-A-1, DP-1 ...
    pub internal: bool,
    pub status: String, // connected, disconnected, unknown
    pub enabled: Option<bool>,
    pub dpms: Option<String>,
    pub modes: Vec<String>, // advertised resolutions
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Control {
    pub source: String,
    pub name: String,
    pub value: String,
    pub choices: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Finding {
    pub level: String,
    pub code: String,
    pub text: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Mode {
    pub name: String,
    pub status: String,
    pub evidence: String,
}

impl Snapshot {
    pub fn note(&mut self, level: &str, code: &str, message: impl Into<String>) {
        self.findings.push(Finding {
            level: level.to_string(),
            code: code.to_string(),
            text: message.into(),
        });
    }
    pub fn gpu(&self, id: &str) -> Option<&Gpu> {
        self.gpus.iter().find(|g| g.id == id)
    }
}
impl Port {
    pub fn active(&self) -> bool {
        self.status == "connected"
            && self.enabled == Some(true)
            && !self.dpms.as_deref().is_some_and(|s| {
                !s.eq_ignore_ascii_case("on") && !s.eq_ignore_ascii_case("unknown")
            })
    }
}
