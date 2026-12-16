# nanovna-rs

A desktop app and command-line tool for the **NanoVNA-H4** (running DipStick firmware), written in Rust.
It is built for radio amateurs who want answers rather than raw plots: *Is my antenna tuned? Is this choke any good? What does my cable look like?*

The interface is in English and Swedish (switch in the top bar).

![Home screen](docs/screenshots/home.jpg)

## What it does

| Screen | What it answers |
| --- | --- |
| **Antenna Check** | Pick a band, get SWR, best frequency and usable bandwidth. |
| **Tune Mode** | Live SWR while you trim the antenna, optional pitch-follows-SWR beep. |
| **Multiband scan** | All bands in one pass, showing which antennas work. |
| **Cable Check** | Cable length, loss and faults (open, short, breaks) using TDR. |
| **Choke Check** | Series impedance of a choke, balun or ferrite per band, with a pass/fail requirement. |
| **Choke Library** | Saved chokes: compare, turns sweep, data sheet, CSV export. |
| **Filter Check** | Loss, bandwidth and Q of a filter or crystal (S21). |
| **SWR over time** | Logs SWR for minutes or hours. |
| **Match Helper** | Coil and capacitor values that match an antenna to 50 Ω. |
| **Parts Meter** | Inductance, capacitance, Q and self-resonance of loose parts. |
| **Saved results** | Save measurements, compare before and after, export Touchstone (.s1p/.s2p) and HTML reports. |
| **Calibrate** | A guided OPEN / SHORT / LOAD wizard. The calibration is done on the PC and never changes the analyzer's own settings. |
| **Advanced** | Smith chart and the usual plots with markers. |

![Choke Check with demo data](docs/screenshots/choke.jpg)

*Choke Check. The values in this screenshot are demo data, not a real measurement.*

![Choke Library with demo data](docs/screenshots/choke-library.jpg)

*Choke Library with demo data.*

## Hardware support

| Device | Status |
| --- | --- |
| NanoVNA-H4, DipStick DT-1.17 | **Tested** on real hardware (macOS). |
| NanoVNA-H, NanoVNA-D | Recognised, same command set. **Not tested.** |
| SYSJOINT SV4401A / SV6301A | Recognised and implemented from the manual. **Not tested.** The protocol may differ on real firmware. |

The app tells you which device it recognised and how, and marks devices it has not been verified against.

No analyzer? Set `NANOVNA_SIM=h4` (or `h`, `d`, `sv4401a`) and start the app to use a built-in simulator with selectable scenarios (antenna, choke, filter, cable).

The app sweeps the analyzer and reads the results. It never sends calibration commands, so the analyzer's own stored calibration is left alone.

## Platforms

| Platform | Status |
| --- | --- |
| macOS (Apple silicon) | Built and used daily. |
| Windows 10/11 (x64) | Compiles and is built by CI. **Not yet tested with a real analyzer.** |
| Linux | Not supported yet. |

Builds from CI are **unsigned**. On macOS, right-click the app and choose *Open* the first time. On Windows, SmartScreen may warn: choose *More info*, then *Run anyway*.

## Install

Download the latest build from the **Releases** page, or build it yourself.

### Build from source

You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
cargo run --release --bin nanovna-gui     # the app
cargo run --release --bin nanovna -- --help   # the command-line tool
cargo test                                # unit tests
```

On macOS, `scripts/make-app.sh` builds a double-clickable `target/NanoVNA.app`.

## Command line

```sh
nanovna ports                 # list serial ports
nanovna info                  # firmware, model and supported commands
nanovna sweep 1e6 30e6 --out run.s1p   # sweep (Hz) and save Touchstone
nanovna cable                 # cable length and loss
nanovna tdr                   # find faults along a cable
nanovna choke                 # guided choke measurement
```

The analyzer is found automatically; use `--port` to choose one. To try it without hardware, use `--port sim:h4`.

## Where files go

- Settings, calibrations and the choke library: `~/.config/nanovna-rs/` on macOS, `%APPDATA%\nanovna-rs\` on Windows (or `$XDG_CONFIG_HOME/nanovna-rs/` if set).
- Exports (reports, CSV, Touchstone): your home folder, only when you press an export button.

## How the choke numbers are made

The choke is measured in series between the two ports. Its impedance is `Z = 2·Z0·(1/S21 − 1)`, normalised against a measurement with a short link in its place, so cables and connectors cancel out. Values above about 30 kΩ are beyond what the analyzer can resolve and are marked `>`. The "current reduction in dB" figure is an estimate that depends on a loop impedance you choose. Ratings (Excellent ≥ 5 kΩ, Good ≥ 2 kΩ, Fair ≥ 1 kΩ) are rules of thumb, not a standard.

## Status

This is a young project. The calculations are covered by unit tests and by a built-in simulator, but most of it has been checked against the author's own NanoVNA-H4 only. Bug reports with the device model and firmware version are welcome.

## Contributors

- [mrspock64](https://github.com/mrspock64): author, hardware testing and direction
- Claude (Anthropic): co-author, wrote much of the code together with the author

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

nanovna-rs is an independent project. It is not affiliated with NanoVNA, DipStick, SYSJOINT or NanoVNA-Saver, though NanoVNA-Saver was the inspiration.
