//! Optional, single-process, two-sample observation of graphics engine time.
//! https://docs.kernel.org/gpu/drm-usage-stats.html
use crate::model::Snapshot;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{read_dir, File};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

type Sample = BTreeMap<(String, u64, String), u64>;

fn read_client(text: &str, out: &mut Sample) {
    let kv = |k: &str| text.lines().find_map(|s| s.strip_prefix(k)).map(str::trim);
    let Some(device) = kv("drm-pdev:") else {
        return;
    };
    let Some(client) = kv("drm-client-id:").and_then(|v| v.parse::<u64>().ok()) else {
        return;
    };
    for line in text.lines() {
        let Some((key, v)) = line
            .strip_prefix("drm-engine-")
            .and_then(|v| v.split_once(':'))
        else {
            continue;
        };
        if !matches!(
            key.trim_end_matches(|c: char| c.is_ascii_digit()),
            "render" | "gfx" | "graphics" | "3d" | "rcs" | "v3d"
        ) {
            continue;
        }
        let Some(value) = v
            .trim()
            .strip_suffix(" ns")
            .and_then(|v| v.parse::<u64>().ok())
        else {
            continue;
        };
        out.insert((device.to_owned(), client, key.to_owned()), value);
    }
}

fn sample(dir: &Path) -> std::io::Result<Sample> {
    let mut out = Sample::new();
    for entry in read_dir(dir)?.take(4096).flatten() {
        if let Ok(f) = File::open(entry.path()) {
            let mut value = String::new();
            if f.take(65_536).read_to_string(&mut value).is_ok() {
                read_client(&value, &mut out);
            }
        }
    }
    Ok(out)
}

fn describe(s: &mut Snapshot, first: &Sample, last: &Sample) {
    let mut busy = BTreeSet::new();
    for (k, now) in last {
        if first.get(k).is_some_and(|v| v < now) {
            busy.insert(&k.0);
        }
    }
    let panels: Vec<_> = s
        .ports
        .iter()
        .filter(|p| p.internal && p.active())
        .collect();
    let single = if panels.len() == 1 {
        Some(panels[0].gpu.clone())
    } else {
        None
    };
    let mut found = false;
    for device in busy {
        let Some(gpu) = s.gpu(device) else { continue };
        let path = match &single {
            Some(g) if g == device => "It also drives the laptop panel.",
            Some(_) => {
                "Another GPU drives the panel. If this client renders a visible window there, a cross-GPU copy is possible."
            }
            None => "This scan could not identify a unique active panel.",
        };
        let message = format!(
            "The selected process has a DRM client with graphics activity on {} ({}). {path}",
            gpu.vendor, gpu.id
        );
        s.note("info", "render.activity", message);
        found = true;
    }
    if !found {
        s.note("warn","render.inconclusive","No attributable graphics counter advanced. The driver may omit counters, or the app may be idle or rendering in a child process. This does not rule out GPU use.");
    }
    s.debug.push("Compared two DRM fdinfo samples about one second apart. Shared clients can include work from another process. These counters do not identify a particular window.".into());
}
pub fn probe(s: &mut Snapshot, pid: u32) {
    let dir = Path::new("/proc").join(pid.to_string()).join("fdinfo");
    let result = sample(&dir).and_then(|a| {
        std::thread::sleep(Duration::from_secs(1));
        sample(&dir).map(|b| (a, b))
    });
    match result {
        Ok((a, b)) => describe(s, &a, &b),
        Err(_) => s.note(
            "warn",
            "render.unavailable",
            "Cannot read the selected process. Check that it is running and belongs to your user.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_fd_and_video_ignored() {
        let mut x = Sample::new();
        let text="drm-client-id: 3\ndrm-pdev: 0000:01:00.0\ndrm-engine-gfx: 100 ns\ndrm-engine-video: 444 ns\ndrm-engine-capacity-gfx: 8";
        read_client(text, &mut x);
        read_client(text, &mut x);
        assert_eq!(x.len(), 1);
        assert_eq!(x.values().next(), Some(&100));
    }
    #[test]
    fn active_dgpu_on_intel_panel() {
        use crate::model::{Gpu, Port};
        let mut s = Snapshot {
            gpus: vec![Gpu {
                id: "1".into(),
                ..Default::default()
            }],
            ports: vec![Port {
                gpu: "0".into(),
                internal: true,
                status: "connected".into(),
                enabled: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut a = Sample::new();
        read_client(
            "drm-client-id: 3\ndrm-pdev: 1\ndrm-engine-render: 100 ns",
            &mut a,
        );
        let mut b = Sample::new();
        read_client(
            "drm-client-id: 3\ndrm-pdev: 1\ndrm-engine-render: 201 ns",
            &mut b,
        );
        describe(&mut s, &a, &b);
        assert!(s.findings[0].text.contains("Another GPU"));
        describe(&mut s, &b, &a);
        assert_eq!(s.findings[1].code, "render.inconclusive");
    }
}
