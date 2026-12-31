//! A self-contained report. Snapshot content is used only in escaped text nodes.
use crate::{
    model::{Gpu, Mode, Role, Snapshot},
    output::current_route,
};
use std::fmt::Write;

const HEAD: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>GPU Wiring · Linux display diagnostics</title>
<style>
:root{color-scheme:dark;--bg:#0e1216;--panel:#161c21;--ink:#f1f6f7;--soft:#b6c5cd;--line:#344149;--teal:#6af2d2;--amber:#ffca84;--wire:#53707a}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--ink);font:1rem/1.55 system-ui,sans-serif;overflow-wrap:anywhere}
main,header,footer{width:min(70rem,92%);margin:auto}
header,nav,.bar,.facts,.summary,.tagline{display:flex;align-items:center;flex-wrap:wrap;gap:.65rem 1.2rem}
header,.bar,.summary{justify-content:space-between}
header{padding:1.25rem 0;border-bottom:1px solid var(--line)}
.brand{letter-spacing:.08em;font-weight:780}
.brand::before{content:"";display:inline-block;background:var(--teal);width:.5rem;height:1rem;transform:skew(-25deg);box-shadow:.75rem 0 0 var(--teal);margin-right:1.4rem;vertical-align:-.1em}
a,summary{color:var(--teal);text-underline-offset:.25rem}
nav{font-size:.88rem}
a:hover,summary:hover{color:var(--ink)}
:focus-visible{outline:3px solid var(--amber);outline-offset:.25rem}
small,.note,dt,.facts,footer{color:var(--soft);font-size:.875rem}
code,.label,.chip,.tagline{font-family:ui-monospace,"DejaVu Sans Mono",monospace}
.tagline,.label{color:var(--teal);text-transform:uppercase;letter-spacing:.1em;font-size:.78rem;font-weight:700}
section{margin:2rem 0;scroll-margin-top:1rem}
h1,h2,h3,p,dd,dl{margin:0}
h1,h2,h3{line-height:1.25}
h1{font-size:clamp(1.85rem,4.4vw,3.3rem);letter-spacing:-.045em;margin:.4rem 0 .6rem}
h2{font-size:1.35rem;letter-spacing:-.02em;margin-bottom:.75rem}
h3{font-size:1rem}
p{max-width:82ch}
.summary{margin:2.4rem 0 1.9rem;gap:1rem}
.summary>div{min-width:0}
.counts{display:flex;gap:1.4rem;flex-wrap:wrap}
.counts dd{font-weight:720;font-size:1.9rem;line-height:1.2;font-variant-numeric:tabular-nums}
.counts dt{font-size:.8rem}
.paper,article{background:var(--panel);border:1px solid var(--line);border-radius:.85rem}
article,.entry,.path,.paper>summary,.paper>.body{padding:1rem 1.2rem}
.paper article{border:none;border-radius:0;background:transparent}
.entry+.entry,.path+.path,.body{border-top:1px solid var(--line)}
.path{display:grid;grid-template-columns:minmax(0,1fr) minmax(3rem,1fr) minmax(0,1.2fr);gap:1rem;align-items:center}
.path strong,.path small{display:block}
.path strong{font-size:1.04rem}
.path .wire{position:relative;height:0;border-top:2px dashed var(--wire)}
.live .wire{border-top:2px solid var(--teal)}
.live .wire:after,.live .wire:before{content:"";width:.56rem;height:.56rem;background:var(--teal);border-radius:50%;position:absolute;top:0;transform:translateY(-60%)}
.live .wire:after{right:0}
.live .label,.live strong:first-child{color:var(--teal)}
details{font-size:.9rem}
.path details{grid-column:1/-1}
summary{cursor:pointer}
details p,.entry p,article p{margin-top:.45rem}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,18rem),1fr));gap:.8rem}
.bar>*{min-width:0}
.chip{font-size:.79rem;color:var(--teal);padding:.15rem .55rem;border:1px solid var(--line);border-radius:.4rem}
.uncertain{color:var(--soft)}
.warn{color:var(--amber)}
.metrics{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,10rem),1fr));gap:.7rem 1rem;margin-top:.9rem}
.metrics dd{font-size:.95rem}
.note{margin:.6rem 0}
.trace{white-space:pre-wrap;margin:.2rem 0;font: .86rem/1.6 ui-monospace,monospace}
footer{border-top:1px solid var(--line);padding:1.4rem 0 2.4rem}
@media(max-width:40rem){
.path{grid-template-columns:minmax(0,1fr);gap:.35rem}
.path .wire{border:0;border-left:2px dashed var(--wire);height:1.2rem;margin-left:.45rem}
.live .wire{border-left:2px solid var(--teal)}
.live .wire:after,.live .wire:before{display:none}
.summary{margin-top:1.4rem}
}
@media print{
:root{color-scheme:light;--bg:white;--ink:#000;--panel:#fff;--soft:#323232;--line:#bbb;--teal:#06564c;--amber:#834300}
nav{display:none}
.path,article,.entry{break-inside:avoid}
h2{break-after:avoid}
}
</style>
</head>
<body>
<header><div class="brand">GPU WIRING</div><nav aria-label="Report sections"><a href="#routes">Routes</a><a href="#modes">Modes</a><a href="#hardware">Hardware</a><a href="#checks">Checks</a><a href="#debug">Debug</a></nav></header>
<main>
"##;

// Strip control characters and directional overrides in labels from hardware or saved reports.
fn text(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => (),
            _ if c.is_control() => escaped.push(' '),
            _ => escaped.push(c),
        }
    }
    escaped
}

fn value(s: &str) -> String {
    if s.trim().is_empty() {
        "Unknown".to_owned()
    } else {
        text(s)
    }
}

fn role(g: &Gpu) -> &'static str {
    match g.role {
        Role::Integrated => "Integrated",
        Role::Discrete => "Discrete",
        Role::Virtual => "Virtual",
        Role::Unknown => "Unknown role",
    }
}

fn fields(out: &mut String, pairs: &[(&str, &str)]) -> std::fmt::Result {
    out.push_str("<dl class=metrics>");
    for (label, data) in pairs {
        write!(out, "<div><dt>{label}</dt><dd>{}</dd></div>", value(data))?;
    }
    out.push_str("</dl>");
    Ok(())
}

fn yes_no(state: Option<bool>) -> &'static str {
    match state {
        Some(true) => "Yes",
        Some(false) => "No",
        None => "Unknown",
    }
}

fn routes(out: &mut String, s: &Snapshot) -> std::fmt::Result {
    out.push_str("<section id=routes><h2>Display routes</h2><p class=note>Each connector is paired with the controller Linux reports for it. A game can render on a different GPU. One physical panel can appear under two controllers.</p><div class=paper>");
    if s.ports.is_empty() {
        out.push_str("<p class=entry>No display connectors were visible in this scan. Check driver binding and access to the graphics devices.</p>");
    }
    let mut ports: Vec<_> = s.ports.iter().collect();
    ports.sort_by_key(|p| (!p.active(), p.status != "connected", !p.internal));
    for p in ports {
        let (class, state) = if p.active() {
            ("path live", "Active".to_owned())
        } else {
            ("path", value(&p.status))
        };
        let kind = if p.internal {
            "Internal panel"
        } else {
            "Connector"
        };
        let name = value(&p.name);
        write!(
            out,
            "<div class=\"{class}\"><div><strong>{kind} · {name}</strong>\
                     <small>{state}</small></div><span class=wire aria-hidden=true></span>"
        )?;
        if let Some(g) = s.gpu(&p.gpu) {
            write!(
                out,
                "<div><strong>{} · {}</strong><small>Controller <code>{}</code> · {}</small></div>",
                value(&g.vendor),
                role(g),
                value(&g.id),
                value(&g.name)
            )?;
        } else {
            write!(
                out,
                "<div><strong>Unresolved controller</strong><small>{}</small></div>",
                value(&p.gpu)
            )?;
        }
        write!(out, "<details><summary>{name} details</summary>")?;
        fields(
            out,
            &[
                ("Link status", &p.status),
                ("Enabled", yes_no(p.enabled)),
                ("DPMS", p.dpms.as_deref().unwrap_or_default()),
            ],
        )?;
        if !p.modes.is_empty() {
            write!(
                out,
                "<p>Advertised resolutions</p><code>{}</code>",
                text(&p.modes.join(" · "))
            )?;
        }
        out.push_str("</details></div>");
    }
    out.push_str("</div><p class=note>Solid lines mark active routes. Dashed lines show other endpoints, including unused and unconfirmed routes. Connecting a display and scanning again can identify which physical socket corresponds to a connector.</p></section>");
    Ok(())
}

fn hardware(out: &mut String, s: &Snapshot) -> std::fmt::Result {
    out.push_str("<section id=hardware><h2>Controllers</h2><div class=grid>");
    if s.gpus.is_empty() {
        out.push_str("<p>No controllers were visible in this scan.</p>");
    }
    for g in &s.gpus {
        write!(
            out,
            "<article><div class=bar><h3>{}</h3><span class=chip>{}</span></div><p>{}</p>",
            value(&g.vendor),
            role(g),
            value(&g.name)
        )?;
        fields(
            out,
            &[
                ("Device", &g.id),
                ("PCI ID", &g.pci_id),
                ("DRM card", g.card.as_deref().unwrap_or("Unreported")),
                ("Driver", g.driver.as_deref().unwrap_or("Unreported")),
                ("Runtime", g.runtime_status.as_deref().unwrap_or_default()),
                ("PCI power", g.power_state.as_deref().unwrap_or_default()),
                ("Boot VGA", yes_no(g.boot_vga)),
            ],
        )?;
        out.push_str("</article>");
    }
    out.push_str("</div><p class=note>Runtime suspension can end when an application requests the GPU. An absent device alone cannot establish electrical power state.</p></section><section><h2>Reported controls</h2>");
    if s.controls.is_empty() {
        out.push_str("<p>No readable graphics controls were recorded.</p>");
    } else {
        out.push_str("<div class=paper>");
        for c in &s.controls {
            write!(
                out,
                "<div class=entry><div class=bar><h3>{}</h3><code>{}</code></div>\
                <small>Source · {}</small>",
                value(&c.name),
                value(&c.value),
                value(&c.source)
            )?;
            if !c.choices.is_empty() {
                write!(
                    out,
                    "<p>Reported choices · {}</p>",
                    text(&c.choices.join(" / "))
                )?;
            }
            out.push_str("</div>");
        }
        out.push_str("</div>");
    }
    out.push_str("</section>");
    Ok(())
}

fn modes(out: &mut String, items: &[Mode]) -> std::fmt::Result {
    out.push_str("<div class=grid>");
    if items.is_empty() {
        out.push_str("<p>No mode assessments were recorded.</p>");
    }
    for m in items {
        let class = match m.status.as_str() {
            "Observed" | "Recorded off" => "chip",
            "Seen before" | "Advertised" | "Likely" | "Candidate" | "Panel observed" => "chip warn",
            _ => "chip uncertain",
        };
        write!(
            out,
            "<article><div class=bar><h3>{}</h3><span class=\"{class}\">{}</span></div>\
            <p>{}</p></article>",
            value(&m.name),
            value(&m.status),
            value(&m.evidence)
        )?;
    }
    out.push_str("</div>");
    Ok(())
}

fn body(out: &mut String, s: &Snapshot) -> std::fmt::Result {
    let sys = &s.system;
    let active = s.ports.iter().filter(|p| p.active()).count();
    write!(
        out,
        "<div class=summary><div><div class=tagline>Linux · Read-only snapshot</div>\
        <h1>{}</h1><div class=facts><span>{}</span><span>BIOS {}</span>\
        <span>Kernel {}</span><span>Session · {}</span></div></div>",
        value(&sys.model),
        value(&sys.vendor),
        value(&sys.bios),
        value(&sys.kernel),
        value(&sys.session)
    )?;
    write!(
        out,
        "<dl class=counts><div><dt>Controllers</dt><dd>{}</dd></div>\
        <div><dt>Connectors</dt><dd>{}</dd></div>\
        <div><dt>Active routes</dt><dd>{active}</dd></div></dl></div>",
        s.gpus.len(),
        s.ports.len()
    )?;
    routes(out, s)?;
    out.push_str("<section id=modes>");
    if s.availability.is_empty() {
        out.push_str("<h2>Graphics modes</h2>");
        modes(out, &s.modes)?;
    } else {
        write!(
            out,
            "<h2>Mode availability</h2><p class=note><strong>This scan</strong> · {}</p>",
            current_route(s)
        )?;
        modes(out, &s.availability)?;
        if !s.modes.is_empty() {
            out.push_str(
                "<details><summary class=note>Mode evidence from this scan alone</summary>",
            );
            modes(out, &s.modes)?;
            out.push_str("</details>");
        }
    }
    out.push_str("</section>");
    hardware(out, s)?;
    out.push_str("<section id=checks><h2>Diagnostic checks</h2><div class=paper>");
    if s.findings.is_empty() {
        out.push_str("<p class=entry>No findings recorded.</p>");
    }
    for f in &s.findings {
        let class = match f.level.to_ascii_lowercase().as_str() {
            "warning" | "warn" | "error" | "critical" => "chip warn",
            _ => "chip",
        };
        write!(
            out,
            "<article class=entry><div class=bar><h3><code>{}</code></h3>\
            <span class=\"{class}\">{}</span></div><p>{}</p></article>",
            value(&f.code),
            value(&f.level),
            value(&f.text)
        )?;
    }
    write!(
        out,
        "</div></section><section id=debug><h2>Debug log</h2>\
        <details class=paper><summary>Scan details · {}</summary><div class=body>",
        s.debug.len()
    )?;
    for line in &s.debug {
        write!(out, "<div class=trace>{}</div>", text(line))?;
    }
    write!(
        out,
        "</div></details><p class=note>Snapshot schema {} · Unix time {} seconds</p></section></main>",
        s.schema, s.unix_time
    )?;
    out.push_str("<footer><strong>Offline report</strong><p>This page sends no data. Review device details, firmware versions and the debug log before sharing. Collapsed sections are included in the file.</p></footer></body></html>\n");
    Ok(())
}

pub fn render(s: &Snapshot) -> String {
    let mut out = String::from(HEAD);
    body(&mut out, s).expect("formatting into a String cannot fail");
    out
}

#[cfg(test)]
mod tests {
    use super::render;
    use crate::model::{Control, Gpu, Mode, Port, Role, Snapshot};

    #[test]
    fn no_data_keeps_capabilities_unknown() {
        let html = render(&Snapshot::default());
        assert!(html.contains("No display connectors"));
        assert!(html.contains("No mode assessments"));
        assert!(html.contains("No controllers"));
        assert!(!html.contains("class=\"path live\""));
        assert!(html.contains("default-src 'none'"));
    }

    #[test]
    fn mode_estimates_come_before_the_current_scan_details() {
        let mut s = Snapshot::default();
        s.modes.push(Mode {
            name: "Hybrid".into(),
            status: "Observed".into(),
            evidence: "Live panel on Intel".into(),
        });
        assert!(render(&s).contains("<h2>Graphics modes</h2>"));
        s.availability.push(Mode {
            name: "Dedicated".into(),
            status: "Advertised".into(),
            evidence: "Firmware <option>".into(),
        });
        let html = render(&s);
        assert!(html.contains("Hybrid layout observed"));
        assert!(html.contains("Firmware &lt;option&gt;"));
        let details = html.find("Mode evidence from this scan alone").unwrap();
        assert!(html.find("Advertised").unwrap() < details);
        assert!(details < html.find("Live panel on Intel").unwrap());
    }

    #[test]
    fn escapes_untrusted_fields_including_debug_data() {
        let payload = "</details><script>alert('x')</script>&\"\u{202e}";
        let mut s = Snapshot::default();
        s.system.model = payload.into();
        s.gpus.push(Gpu {
            id: payload.into(),
            vendor: payload.into(),
            ..Gpu::default()
        });
        s.ports.push(Port {
            gpu: payload.into(),
            name: payload.into(),
            modes: vec![payload.into()],
            ..Port::default()
        });
        s.controls.push(Control {
            name: payload.into(),
            choices: vec![payload.into()],
            ..Control::default()
        });
        s.modes.push(Mode {
            status: payload.into(),
            ..Mode::default()
        });
        s.availability.push(Mode {
            name: payload.into(),
            status: payload.into(),
            evidence: payload.into(),
        });
        s.note(payload, payload, payload);
        s.debug.push(payload.into());
        let html = render(&s);
        assert!(!html.contains("<script"));
        assert!(!html.contains('\u{202e}'));
        assert!(html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;&amp;&quot;"));
        assert!(html.contains("<div class=trace>&lt;/details&gt;"));
    }

    #[test]
    fn sorts_active_routes_first_and_keeps_unresolved_connectors() {
        let mut s = Snapshot::default();
        s.gpus.push(Gpu {
            id: "gpu1".into(),
            vendor: "NVIDIA".into(),
            role: Role::Discrete,
            ..Gpu::default()
        });
        s.ports.push(Port {
            name: "DP-1".into(),
            gpu: "missing".into(),
            status: "connected".into(),
            enabled: Some(false),
            ..Port::default()
        });
        s.ports.push(Port {
            name: "HDMI-A-1".into(),
            gpu: "gpu1".into(),
            status: "connected".into(),
            enabled: Some(true),
            ..Port::default()
        });
        let html = render(&s);
        assert_eq!(html.matches("class=\"path live\"").count(), 1);
        assert!(html.find("HDMI-A-1").unwrap() < html.find("DP-1").unwrap());
        assert!(html.contains("NVIDIA · Discrete"));
        assert!(html.contains("Unresolved controller"));
    }
}
