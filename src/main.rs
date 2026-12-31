#![forbid(unsafe_code)]
use gpu_wiring::{capture_with_amplifier, compare, engine, history::History, output, session};
use std::{
    env,
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

const HELP: &str = "GPU Wiring • Linux laptop diagnostics

  gpu-wiring diagnose [--seconds 30] [--save NEW_DIR] [--port hdmi]
  gpu-wiring [scan] [--debug | --json] [--pid PID] [--save NEW_DIR]
  gpu-wiring watch --save NEW_DIR [--seconds 30] [--interval 2]
  gpu-wiring compare BEFORE AFTER [MORE ...]
  gpu-wiring --version

diagnose   Guided terminal session. Captures a baseline then an optional
           monitor test. Use --seconds 0 for an instant diagnostic.
scan       One current snapshot. This is the default with no arguments.
watch      Log the baseline, changes and final observation without prompts.
compare    Compare reports from the same laptop. Use directories or JSON files.

Timed options
  --seconds N      Observation window in seconds, at most 3600
  --interval N     Seconds per sample, 1 to 300 (default 2)
  --port NAME      Owner label: hdmi, dp, mini-dp, usb-c, dock, other

Scan and session options
  --amplifier S    Owner observation: present, absent, connected, unknown
  --save DIR       Create a new local folder. diagnose creates one automatically.
  --debug          Include driver, firmware and connector evidence
  --pid PID        Sample the selected application's graphics counters for 1s
  --html           Also export a static offline report (requires saved output)
  --against DIR    Compare final state with one previous scan
  --no-history     Skip automatic local route history for this run

Saved scans remember matching panel routes under XDG_STATE_HOME/gpu-wiring.
Plain scans consult that history without writing. --against accepts older scans.

No root, driver changes, automatic switching, uploads or reboots. Review before sharing.";

fn number(arg: Option<String>, low: u32, high: u32) -> Result<u32, String> {
    arg.and_then(|s| s.parse().ok())
        .filter(|n| (low..=high).contains(n))
        .ok_or_else(|| format!("Expected a number from {low} to {high}."))
}
fn safe(s: &str) -> String {
    s.chars()
        .filter(|c| {
            *c == '\n'
                || (!c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        })
        .collect()
}
fn folder(value: Option<String>) -> Result<PathBuf, String> {
    value
        .filter(|v| !v.is_empty() && !v.starts_with('-'))
        .map(PathBuf::from)
        .ok_or_else(|| "Expected a folder name.".into())
}
fn compare_all(paths: Vec<String>) -> Result<(), String> {
    if !(2..=12).contains(&paths.len()) {
        return Err("Compare two to twelve reports from one laptop.".into());
    }
    let list: Vec<_> = paths
        .iter()
        .map(|p| output::load(Path::new(p)))
        .collect::<Result<_, _>>()?;
    for pair in list.windows(2) {
        print!("{}", safe(&compare::compare(&pair[0], &pair[1])?));
    }
    if list.len() > 2 {
        println!("Across all reports\n{}", compare::overview(&list));
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1).peekable();
    let command = args.peek().map(|v| v.as_str()).unwrap_or("scan");
    let guided = command == "diagnose";
    let watch = command == "watch";
    let timed = guided || watch;
    match command {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            return Ok(());
        }
        "-V" | "--version" => {
            println!("gpu-wiring {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "compare" => {
            args.next();
            return compare_all(args.collect());
        }
        "scan" | "watch" | "diagnose" => {
            args.next();
        }
        x if x.starts_with('-') => {}
        _ => return Err("Unknown command. See --help.".into()),
    }
    let (mut json, mut debug, mut html) = (false, false, false);
    let mut remember = true;
    let (mut dir, mut pid, mut against, mut port, mut amplifier) = (None, None, None, None, None);
    let (mut seconds, mut interval) = (30, 2);
    while let Some(key) = args.next() {
        match key.as_str() {
            "--save" if dir.is_none() => dir = Some(folder(args.next())?),
            "--against" if against.is_none() && !json => against = Some(folder(args.next())?),
            "--json" if !timed && !debug && against.is_none() => json = true,
            "--debug" if !json => debug = true,
            "--html" => html = true,
            "--no-history" => remember = false,
            "--pid" => pid = Some(number(args.next(), 1, 4194304)?),
            "--seconds" if timed => {
                seconds = number(args.next(), if guided { 0 } else { 1 }, 3600)?
            }
            "--interval" if timed => interval = number(args.next(), 1, 300)?,
            "--port" if timed => {
                port = Some(
                    args.next()
                        .filter(|v| {
                            matches!(
                                v.as_str(),
                                "hdmi" | "dp" | "mini-dp" | "usb-c" | "dock" | "other"
                            )
                        })
                        .ok_or("Choose a port label from --help.")?,
                )
            }
            "--amplifier" => {
                amplifier = Some(
                    args.next()
                        .filter(|v| {
                            matches!(v.as_str(), "present" | "absent" | "connected" | "unknown")
                        })
                        .ok_or("Choose an amplifier state from --help.")?,
                )
            }
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => {
                return Err(format!(
                    "Unsupported or conflicting option {key}. See --help."
                ))
            }
        }
    }
    if !guided && (watch || html) && dir.is_none() {
        return Err("This option requires --save NEW_DIR.".into());
    }
    let previous = against.as_deref().map(output::load).transpose()?;
    if guided {
        eprintln!("GPU Wiring · guided diagnostic\nReading Linux display routes, PCI power and graphics settings…");
    }
    let mut s = capture_with_amplifier(Path::new("/"), amplifier.as_deref());
    if let Some(p) = &previous {
        compare::compare(p, &s)?;
    }
    let mut state = History::directory().filter(|_| remember);
    let mut history_error = false;
    let mut history = match state.as_deref().map(History::load).transpose() {
        Ok(h) => h.unwrap_or_default(),
        Err(_) => {
            state = None;
            history_error = true;
            History::default()
        }
    };
    let mut eligible = history.apply(&mut s, previous.as_ref());
    if guided && dir.is_none() {
        dir = Some(format!("gpu-wiring-{}", s.unix_time).into());
    }
    if let Some(d) = &dir {
        output::create(d).map_err(|e| {
            format!(
                "Cannot create {}: {e}. Use a new folder in an existing directory.",
                d.display()
            )
        })?;
        if timed {
            let opts = session::Session {
                guided,
                seconds,
                interval,
                port: port.as_deref(),
                amplifier: amplifier.as_deref(),
            };
            s = session::run(d, s, &opts, &mut history, &mut eligible)
                .map_err(|e| format!("Session incomplete: {e}"))?;
        }
    }
    if let Some(p) = pid {
        engine::probe(&mut s, p);
    }
    if history_error {
        s.note("warn","history.read","Local mode history is unreadable or unsafe. Ignoring it and leaving the file unchanged.");
    }
    if let Some(d) = &dir {
        output::save(d, &s, html).map_err(|e| format!("Could not finish writing reports: {e}"))?;
        if let Some(base) = state.filter(|_| eligible) {
            match history.save(&base) {
                Ok(()) => {
                    eprintln!("Local mode history updated. Use --no-history for an isolated run.")
                }
                Err(_) => eprintln!(
                    "Could not update the private mode history. The report is still saved."
                ),
            }
        }
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
        );
    } else {
        print!("{}", output::summary(&s, debug));
    }
    if let Some(p) = previous {
        let diff = safe(&compare::compare(&p, &s)?);
        if let Some(d) = &dir {
            output::file(&d.join("comparison.txt"))
                .and_then(|mut f| f.write_all(diff.as_bytes()))
                .map_err(|e| e.to_string())?;
        }
        print!("\n{diff}");
    }
    if let Some(d) = dir {
        eprintln!(
            "Saved locally in {}. Read summary.txt first. Review any excerpt before sharing.",
            d.display()
        );
    }
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gpu-wiring: {}", safe(&e));
            ExitCode::FAILURE
        }
    }
}
