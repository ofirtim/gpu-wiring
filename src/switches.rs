//! Advertised graphics options and weak control hints. No mode is observed
//! here. Only an active DRM route or a separate power record can show that.
use crate::{
    controls::{firmware_name, firmware_value, key, named_choice, Choice},
    model::Snapshot,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Switches {
    /// Explicit mode names in a graphics selector's possible_values.
    pub dedicated: Option<String>,
    pub hybrid: Option<String>,
    pub integrated: Option<String>,
    /// A panel-routing control, generic MUX helper or switching selector.
    pub mux_hint: bool,
    /// A setting or value specific to hybrid graphics.
    pub hybrid_hint: bool,
    /// A separate control for disabling discrete graphics.
    pub off_hint: bool,
}

pub fn detect(s: &Snapshot) -> Switches {
    let mut result = Switches::default();
    for c in &s.controls {
        if c.source == "alienware-control" && c.name == "mux_module" && c.value == "loaded" {
            result.mux_hint = true;
            continue;
        }
        if !matches!(c.source.as_str(), "firmware" | "platform") {
            continue;
        }
        let Some(name) = firmware_name(&c.name) else {
            continue;
        };
        let current = firmware_value(&c.value);
        let choices = || c.choices.iter().filter_map(|v| firmware_value(v));
        if current.is_none() && choices().next().is_none() {
            continue;
        }
        match name {
            "dgpu_disable" => {
                result.off_hint = true;
                continue;
            }
            "HybridGraphics"
            | "HybridGraphicsAdvancedOptimus"
            | "SwitchableGraphics"
            | "AdvancedOptimus" => {
                result.mux_hint = true;
                result.hybrid_hint = true;
            }
            // Plain Optimus can work with a fixed integrated display path.
            "Optimus" => result.hybrid_hint = true,
            "GraphicsSwitch" | "GraphicsMux" | "MuxSwitch" | "gpu_mux_mode" => {
                result.mux_hint = true;
            }
            "GraphicsDevice" | "GraphicsMode" | "GpuMode" | "GraphicsSelection" => {}
            // External-only routing and eGPU controls cannot identify panel paths.
            _ => continue,
        }
        if current.is_some_and(|value| matches!(named_choice(&key(&value)), Some(Choice::Hybrid))) {
            result.hybrid_hint = true;
        }
        if c.source != "firmware" {
            continue;
        }
        // A named option may still be locked or pending a reboot. Ignore
        // numeric values, current_value alone and vendor-specific preset names.
        let mut discrete = false;
        let mut integrated_route = false;
        for value in choices() {
            let slot = match named_choice(&key(&value)) {
                Some(Choice::Dedicated) => {
                    discrete = true;
                    &mut result.dedicated
                }
                Some(Choice::Hybrid) => {
                    integrated_route = true;
                    result.hybrid_hint = true;
                    &mut result.hybrid
                }
                Some(Choice::Integrated) => {
                    integrated_route = true;
                    &mut result.integrated
                }
                None => continue,
            };
            slot.get_or_insert_with(|| format!("Firmware lists {value} under {name}."));
        }
        result.mux_hint |= discrete && integrated_route;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Control;

    fn control(source: &str, name: &str, value: &str, choices: &[&str]) -> Snapshot {
        Snapshot {
            controls: vec![Control {
                source: source.into(),
                name: name.into(),
                value: value.into(),
                choices: choices.iter().map(|s| s.to_string()).collect(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn named_firmware_choices_are_separate_from_current_and_power() {
        let s = control(
            "firmware",
            "Graphics Mode",
            "Auto",
            &["dGPU Only", "MSHybrid", "UMA Only"],
        );
        let v = detect(&s);
        assert!(v.dedicated.unwrap().contains("dGPU Only"));
        assert!(v.hybrid.unwrap().contains("MSHybrid"));
        assert!(v.integrated.unwrap().contains("UMA Only"));
        assert!(v.mux_hint && v.hybrid_hint && !v.off_hint);
        let current = detect(&control("firmware", "GraphicsDevice", "Hybrid", &[]));
        assert_eq!(
            current,
            Switches {
                hybrid_hint: true,
                ..Default::default()
            }
        );
    }

    #[test]
    fn binary_switches_and_presets_are_hints_only() {
        for name in [
            "HybridGraphics",
            "Enable Hybrid Graphics / Advanced Optimus (when available)",
        ] {
            let s = control("firmware", name, "Disabled", &["Enabled", "Disabled"]);
            assert_eq!(
                detect(&s),
                Switches {
                    mux_hint: true,
                    hybrid_hint: true,
                    ..Default::default()
                }
            );
        }
        let s = control("platform", "gpu_mux_mode", "1", &[]);
        assert_eq!(
            detect(&s),
            Switches {
                mux_hint: true,
                ..Default::default()
            }
        );
        let s = control("firmware", "Optimus", "Enabled", &["Enabled", "Disabled"]);
        assert_eq!(
            detect(&s),
            Switches {
                hybrid_hint: true,
                ..Default::default()
            }
        );
        let s = control("platform", "dgpu_disable", "0", &[]);
        assert_eq!(
            detect(&s),
            Switches {
                off_hint: true,
                ..Default::default()
            }
        );
        let s = control(
            "firmware",
            "GpuMode",
            "Auto",
            &["0", "1", "Eco", "Ultimate", "Standard"],
        );
        assert_eq!(detect(&s), Switches::default());
    }

    #[test]
    fn ignore_external_selectors_and_unreadable_or_untrusted_settings() {
        for (source, name) in [
            ("firmware", "DiscreteGraphicsControllerDirectOutputMode"),
            ("firmware", "egpu_enable"),
            ("firmware", "PrimaryDisplay"),
            ("owner", "GraphicsDevice"),
            ("boot", "HybridGraphics"),
        ] {
            let s = control(
                source,
                name,
                "Hybrid",
                &["Hybrid", "Dedicated", "Integrated"],
            );
            assert_eq!(detect(&s), Switches::default());
        }
        let s = control("firmware", "HybridGraphics", "unknown", &["private"]);
        assert_eq!(detect(&s), Switches::default());
    }

    #[test]
    fn installation_alone_cannot_establish_a_panel_switch() {
        let mut s = control("alienware-control", "mux_module", "installed", &[]);
        assert_eq!(detect(&s), Switches::default());
        s.controls[0].value = "loaded".into();
        assert_eq!(
            detect(&s),
            Switches {
                mux_hint: true,
                ..Default::default()
            }
        );
    }
}
