use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};
fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gpu-wiring"))
        .current_dir(dir)
        .env("XDG_STATE_HOME", dir.join("state"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn guided_capture_is_private_and_no_clobber() {
    let tmp = tempfile::tempdir().unwrap();
    let cmd = [
        "diagnose",
        "--seconds",
        "0",
        "--save",
        "report",
        "--amplifier",
        "present",
    ];
    let first = run(tmp.path(), &cmd);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let dir = tmp.path().join("report");
    assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o077, 0);
    for name in [
        "events.jsonl",
        "report.json",
        "baseline.json",
        "debug.log",
        "summary.txt",
        "share.txt",
        "session.txt",
    ] {
        assert_eq!(
            fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    assert!(!dir.join("report.html").exists());
    let data = fs::read(dir.join("report.json")).unwrap();
    assert!(!run(tmp.path(), &cmd).status.success());
    assert_eq!(data, fs::read(dir.join("report.json")).unwrap());
    assert!(
        run(tmp.path(), &["compare", "report/baseline.json", "report"])
            .status
            .success()
    );
    let next = run(
        tmp.path(),
        &["scan", "--against", "report", "--save", "next", "--html"],
    );
    assert!(next.status.success());
    assert!(tmp.path().join("next/report.html").is_file());
    assert!(tmp.path().join("next/comparison.txt").is_file());
}
#[test]
fn invalid_options_and_corrupt_input() {
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        &["diagnose", "--seconds", "5000"][..],
        &["watch", "--interval", "0"],
        &["scan", "--pid", "0"],
        &["scan", "--debug", "--json"],
        &["diagnose", "--port", "secret"],
        &["watch"],
        &["scan", "--html"],
    ] {
        assert!(!run(tmp.path(), args).status.success());
    }
    fs::write(tmp.path().join("bad"), b"{}").unwrap();
    assert!(!run(tmp.path(), &["compare", "bad", "bad"]).status.success());
}
#[test]
fn watch_logs_start_and_end() {
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        &[
            "watch",
            "--seconds",
            "1",
            "--interval",
            "1",
            "--save",
            "watch",
        ],
    );
    assert!(out.status.success());
    let data = fs::read_to_string(tmp.path().join("watch/events.jsonl")).unwrap();
    assert!(data.lines().count() >= 2);
    for line in data.lines() {
        let _: gpu_wiring::model::Snapshot = serde_json::from_str(line).unwrap();
    }
}
#[test]
fn no_history_and_plain_scans_have_no_side_effects() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let out = run(dir, &["scan", "--json", "--amplifier", "connected"]);
    assert!(out.status.success());
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["availability"].as_array().unwrap().len(), 3);
    assert!(data["controls"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["name"] == "amplifier" && c["value"] == "connected"));
    assert!(fs::read_dir(dir).unwrap().next().is_none());
    let instant = run(
        dir,
        &[
            "diagnose",
            "--seconds",
            "0",
            "--no-history",
            "--save",
            "first",
        ],
    );
    assert!(instant.status.success());
    assert!(!dir.join("state").exists());
    let broken = dir.join("state/gpu-wiring");
    fs::create_dir_all(&broken).unwrap();
    let file = broken.join("routes-v1.json");
    fs::write(&file, b"bad").unwrap();
    let next = run(dir, &["scan", "--save", "next"]);
    assert!(next.status.success());
    assert!(String::from_utf8_lossy(&next.stdout).contains("history.read"));
    assert_eq!(fs::read(&file).unwrap(), b"bad");
}
