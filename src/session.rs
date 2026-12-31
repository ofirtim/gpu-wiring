//! Guided and unattended captures use the same bounded, read-only loop.
use crate::{
    capture_with_amplifier, compare,
    model::{Control, Snapshot},
    output,
};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub struct Session<'a> {
    pub guided: bool,
    pub seconds: u32,
    pub interval: u32,
    pub port: Option<&'a str>,
    pub amplifier: Option<&'a str>,
}
fn annotate(s: &mut Snapshot, options: &Session<'_>) {
    if let Some(value) = options.port {
        s.controls.push(Control {
            source: "owner".into(),
            name: "test_socket".into(),
            value: value.into(),
            choices: vec![],
        });
    }
}
fn log(f: &mut File, s: &Snapshot) -> io::Result<()> {
    let mut line = serde_json::to_vec(s)?;
    line.push(b'\n');
    f.write_all(&line)?;
    f.flush()
}
fn emit(f: &mut File, msg: &str) -> io::Result<()> {
    eprintln!("{msg}");
    writeln!(f, "{msg}")?;
    f.flush()
}

fn observed_outputs(s: &Snapshot) -> BTreeSet<String> {
    s.ports
        .iter()
        .filter(|p| !p.internal && p.status == "connected")
        .map(|p| {
            format!(
                "{} on {} {} ({})",
                p.name,
                s.gpu(&p.gpu).map_or("unknown", |g| g.vendor.as_str()),
                p.gpu,
                if p.active() {
                    "active"
                } else {
                    "connection only"
                }
            )
        })
        .collect()
}

pub fn run(
    dir: &Path,
    mut current: Snapshot,
    o: &Session<'_>,
    history: &mut crate::history::History,
    eligible: &mut bool,
) -> io::Result<Snapshot> {
    annotate(&mut current, o);
    let mut events = output::file(&dir.join("events.jsonl"))?;
    let mut session = output::file(&dir.join("session.txt"))?;
    output::file(&dir.join("baseline.json"))?.write_all(&serde_json::to_vec_pretty(&current)?)?;
    log(&mut events, &current)?;
    let mut seen = observed_outputs(&current);
    let mut changes = 0;
    if o.guided {
        emit(
            &mut session,
            &format!(
                "[1/4] {} · GPUs {} · Connectors {}",
                current.system.label(),
                current.gpus.len(),
                current.ports.len()
            ),
        )?;
        for p in current.ports.iter().filter(|p| p.active()) {
            let vendor = current.gpu(&p.gpu).map_or("unknown", |g| g.vendor.as_str());
            emit(
                &mut session,
                &format!("      {} on {vendor} ({}) is active", p.name, p.gpu),
            )?;
        }
        emit(
            &mut session,
            "[2/4] Saved the baseline. Keep the built-in screen on. No changes are required.",
        )?;
        if o.seconds > 0 {
            emit(&mut session,&format!("[3/4] {}s observation. Optional: connect one monitor{} and wait for a picture. Leave docks and amplifiers as they are.",o.seconds,o.port.map(|p|format!(" via {p}")).unwrap_or_default()))?;
        } else {
            emit(&mut session, "[3/4] Instant mode. No timed monitor test.")?;
        }
    } else {
        emit(
            &mut session,
            &format!("Watching GPU and display state for {}s.", o.seconds),
        )?;
    }
    let start = Instant::now();
    let total = Duration::from_secs(o.seconds.into());
    let mut samples = 1;
    let mut next_message = 5;
    while start.elapsed() < total {
        thread::sleep(
            total
                .saturating_sub(start.elapsed())
                .min(Duration::from_secs(o.interval.into())),
        );
        let mut next = capture_with_amplifier(Path::new("/"), o.amplifier);
        annotate(&mut next, o);
        *eligible |= history.apply(&mut next, None);
        samples += 1;
        let now = start.elapsed().as_secs();
        if compare::changed(&current, &next) {
            let diff = compare::compare(&current, &next).map_err(io::Error::other)?;
            changes += 1;
            emit(
                &mut session,
                &format!("+{now}s · change {changes}\n{}", diff.trim()),
            )?;
            log(&mut events, &next)?;
            seen.extend(observed_outputs(&next));
        } else if start.elapsed() >= total {
            log(&mut events, &next)?;
        }
        current = next;
        if o.guided && now >= next_message && now < o.seconds as u64 {
            let left = o.seconds as u64 - now;
            let message = if seen.is_empty() {
                "No external display detected so far. You can leave the setup unchanged."
            } else {
                "Monitor evidence saved. Leave it connected or finish your normal display test."
            };
            emit(&mut session, &format!("      {left}s left · {message}"))?;
            next_message = now + 5;
        }
    }
    let label = if o.guided { "[4/4] " } else { "" };
    emit(
        &mut session,
        &format!(
            "{label}Samples {samples} · Changes {changes} · Final routes and mode evidence follow."
        ),
    )?;
    if seen.is_empty() {
        current.note("info","session.no-monitor","No external display was detected during this session. An unused socket remains untested.");
    } else {
        for output in seen {
            current.note(
                "info",
                "session.output",
                format!("Seen during this session: {output}."),
            );
        }
    }
    if o.port.is_some() || o.amplifier.is_some() {
        current.note("info","owner.labels","Owner-supplied socket and amplifier labels are recorded separately in the debug log. Confirm physical cabling manually.");
    }
    current.debug.push(format!("Observed {samples} sample(s) over {} ms, {changes} change(s). The final scan describes current state. See events.jsonl for earlier observations.",start.elapsed().as_millis()));
    Ok(current)
}
