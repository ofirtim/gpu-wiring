# GPU Wiring

**Which GPU drives your laptop screen? What changes when you plug in HDMI?**

GPU Wiring is a Linux terminal diagnostic written in Rust. It maps active screens to their graphics controllers and explains the evidence for **Dedicated**, **Hybrid** and **Integrated** operation. It started with an Alienware m17 R4. The Linux scanner also works without Alienware software.

[Download for Linux x86-64](https://github.com/ofirtim/gpu-wiring/releases/latest) · [m17 R4 walkthrough](docs/m17-r4.md) · [35 Alienware configurations](docs/alienware.md) · [Share a finding](https://github.com/ofirtim/gpu-wiring/issues/new/choose)

## First run in 30 seconds

Download `gpu-wiring` and `SHA256SUMS` from the same release into a new folder. Open a terminal there as your normal user. The prebuilt executable targets x86-64 Linux with glibc 2.34 or newer and libgcc_s. For other Linux targets see [Build from source](#build-from-source).

```sh
sha256sum -c SHA256SUMS && chmod +x gpu-wiring && ./gpu-wiring diagnose
```

1. Leave your laptop display on. The first sample records the current setup.
2. During the countdown, optionally connect one external monitor to a known socket and wait for a picture. No monitor handy? Leave the setup alone.
3. Read **Display routes** and **Mode evidence**. The terminal prints the new report folder. Start with `summary.txt`.

The tool runs locally. It never switches GPU modes, writes firmware, installs drivers, reboots, calls a web service or uploads reports. The timed session takes a sample about every two seconds. Changes between samples can be missed. Use `./gpu-wiring scan` for an instant look without saving files.

## What a result means

A game can render on NVIDIA while Intel or AMD sends the picture to the internal panel. An external monitor can have its own route. For example, this illustrative scan shows a split display setup.

```text
DISPLAY ROUTES
  Panel eDP-1        ← Intel 0000:00:02.0  [active]
  Port HDMI-A-1     ← NVIDIA 0000:01:00.0  [active]
```

| Finding | Evidence | Still open |
| --- | --- | --- |
| Dedicated · Observed | A discrete GPU drives the active internal panel. | Is the connection fixed or can the panel switch? |
| Hybrid · Observed | An integrated GPU drives the active panel and a discrete GPU has a graphics driver. | Which GPU renders a particular app? Is the discrete device external? |
| Integrated · Panel observed | The integrated panel works with no discrete GPU visible. | Is another GPU hidden, powered off or absent? |
| Integrated · Recorded off | A recent Alienware Control power record and device checks agree with the integrated route. | Physical current and behavior after the next wake. |
| Candidate / Unverified / Unknown | A clue, an incomplete set of checks or missing evidence. | The report explains what to test next. |

A **MUX** is a hardware switch that can change which GPU drives the panel. The best practical evidence is the same physical panel moving between controllers on the same machine. An RTX HDMI connector, a firmware label or a catalog match alone cannot prove this. Linux may expose different connectors depending on drivers, power policy, docks and boot mode. A laptop with a fixed discrete panel may have no working integrated-only route.

## Go deeper

```sh
# One physical HDMI socket. Plug in the display after the baseline.
./gpu-wiring diagnose --port hdmi --seconds 30 --interval 1 --save rear-hdmi

# Instant capture with an optional, self-contained offline HTML view.
./gpu-wiring diagnose --seconds 0 --save first --html

# On a later boot, if you already use another supported mode.
./gpu-wiring scan --save second --against first
./gpu-wiring compare first second

# Optional graphics-engine sample for one running app. Replace 1234 with its PID.
./gpu-wiring scan --pid 1234 --debug

# Unattended change log. No monitor or interaction required.
./gpu-wiring watch --seconds 60 --interval 2 --save observation
```

- `compare` accepts 2–12 report directories or JSON snapshots. It compares PCI identities and connectors, ignoring Linux card renumbering. Use the same laptop and panel throughout. No unique machine ID is recorded.
- `--pid` samples [Linux DRM client counters](https://docs.kernel.org/gpu/drm-usage-stats.html) for about a second. Driver support varies. Shared clients and subprocesses limit attribution. The panel owner and a busy rendering engine are separate observations. See [NVIDIA PRIME render offload](https://download.nvidia.com/XFree86/Linux-x86_64/545.29.06/README/primerenderoffload.html).
- `--port hdmi|dp|mini-dp|usb-c|dock|other` and `--amplifier present|absent|connected|unknown` add owner observations to timed sessions. Pick one value per option. The [Alienware Graphics Amplifier](https://www.dell.com/support/kbdoc/en-us/000178406/alienware-graphics-amplifier-supported-graphics-card-list) socket requires visual confirmation. Leave amplifiers connected as you normally use them.
- `scan --json` emits a machine-readable snapshot. `--debug` shows controller, connector, firmware and power evidence. Run `./gpu-wiring --help` for all flags.

## Saved reports and privacy

Each capture uses a new folder in an existing directory. On Linux filesystems with Unix permissions it requests owner-only access. Nobody needs your entire capture.

| Files | Purpose |
| --- | --- |
| `summary.txt` · `share.txt` | Local explanation and a shorter excerpt to review before sharing |
| `report.json` · `debug.log` | Final snapshot and underlying evidence, including firmware and software versions |
| `baseline.json` · `events.jsonl` · `session.txt` | Timed sessions keep the starting snapshot, changes, final observation and progress |
| `comparison.txt` · `report.html` | Optional comparison via `--against` and offline view via `--html` |

The scanner skips service tags, raw monitor EDID, full boot command lines and network details. Even a short excerpt can identify an uncommon hardware configuration. **Review `share.txt` first. Keep the full folder private.** If interrupted, a session may have only the initial records.

## Help map another model

One screen and one boot are enough to contribute. Include the model, panel refresh rate, selected mode if known, and the physical socket for any monitor you tested. Use the [hardware report or bug form](https://github.com/ofirtim/gpu-wiring/issues/new/choose). [Contributing](CONTRIBUTING.md) explains how to compare results and remove personal details.

## Build from source

Use a current stable Rust toolchain on Linux. The scanner reads Linux sysfs and selected procfs fields. Serde and serde_json handle the reports. Rustix provides Linux clocks for the power-record checks. Tests use tempfile.

```sh
cargo build --release --locked
./target/release/gpu-wiring diagnose
cargo test --locked
```

For a prebuilt release, `scripts/package.sh` uses Bash, GNU tools and a standard crates.io Cargo cache on an x86-64 glibc host. It emits the executable, SHA-256 checksum and third-party notices in `dist/`.
