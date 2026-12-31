# Contributing to GPU Wiring

A single observation can help someone with the same laptop. Include the exact model, panel and GPU combination you used. Different screens sold under one model name can have different wiring.

- Choose **Laptop wiring report** in [New issue](https://github.com/ofirtim/gpu-wiring/issues/new/choose) to document a connection, graphics mode or power observation.
- Choose **Diagnostic bug** if GPU Wiring gives an incorrect, confusing or incomplete result, or fails to run.

## Start with one local scan

Use a regular terminal in a private working directory outside the repository. Leave your setup as it is. If possible, keep the built-in display on so the scan can identify its active controller.

```sh
./gpu-wiring scan --save baseline
```

Read `baseline/summary.txt` for a quick overview. The folder also contains `report.json` for comparisons and `debug.log` for troubleshooting. For an optional offline route map add `--html` to the command. The scanner uploads nothing. Save each observation to a new directory and keep the original files local.

## What to record

| Observation | Details that help |
| --- | --- |
| Configuration | Laptop model and revision, GPU names, panel resolution and refresh rate, and BIOS, kernel, driver and tool versions if known. |
| Panel | Mode selected by the owner, active internal connector and GPU driving it. Record a game's rendering GPU separately if known. |
| Monitor | One line per physical HDMI, DisplayPort, mini DisplayPort or USB-C socket. Include its location, direct cable or adapter, dock, reported connector, controller and whether a picture appeared. |
| Graphics Amplifier | Record whether you physically identified an Alienware Graphics Amplifier socket. Separately say whether an amplifier was connected at scan time. If unsure, answer Unknown. |
| Power | AC or battery, GPU runtime state, reported PCI power state and any power-check result. If available, record whether each reading was taken before or after a normal wake. |

A connected display might be disabled. A GPU may render an application while another drives the panel. An idle or missing device alone cannot confirm that the power supply is off. An empty connector list cannot establish whether the chassis has a Graphics Amplifier socket.

## Compare an ordinary change

If you already use an external monitor, a second scan after plugging it into one known socket can link a connector to that physical port. Keep the same laptop and panel, change one variable at a time and let the desktop settle. Leave docks and amplifiers as they are unless they are part of your ordinary workflow.

```sh
./gpu-wiring scan --save other
./gpu-wiring compare baseline other
```

If you already use multiple supported graphics modes, record the selected mode for each scan, including Integrated, Hybrid or Dedicated, and whether you restarted. A change of active panel controller between the integrated and discrete GPUs is strong evidence of a working display switch. A different card number alone is inconclusive.

For an ordinary resume comparison, keep the display configuration and power source the same if possible. Note any monitor changes and whether power evidence was refreshed. If a previous transition failed, describe what happened from existing information. Please skip any step that would require an unfamiliar setting, firmware modification or repeating a failure. A second scan is optional.

## Share only what matters

Review the title and every excerpt before submitting. A short description and a few relevant lines are usually enough. Remove service tags, serial numbers, account names, device names that identify you, hostnames, exact timestamps, personal file paths, network information and secrets. Review screenshots for unrelated windows. The HTML file includes collapsed details. Keep complete scan folders, raw logs, firmware dumps and monitor identification data private.

**Example of a useful report**

> Same laptop and 144 Hz panel throughout. In Hybrid, Intel drove the panel and NVIDIA drove a monitor on rear HDMI. In Dedicated after restart, both displays were active on NVIDIA. No dock. The Graphics Amplifier socket was present and empty. I did not check RTX power after resume.

## Code and documentation

Keep hardware detection read-only. Explain what a result establishes and which questions remain open. Include a small synthetic example or regression test when changing detection, especially for missing devices or conflicting evidence. Never commit a personal scan. Before proposing a Rust change, run the checks from the repository root.

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
