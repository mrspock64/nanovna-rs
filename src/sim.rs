//! A soft analyzer for testing: speaks the NanoVNA text console and answers sweeps from a
//! simple physical model (an antenna, a choke, a filter, a cable, calibration standards).
//!
//! It implements `Read + Write`, so `Vna::new(SimDevice::new(..))` works exactly like a serial
//! port. The app reaches it with the port name `sim:h4`, `sim:sv4401a` and so on.
//!
//! What it knows about each device comes from the NanoVNA firmware as tested here (H4) and from
//! the vendor manual (SV4401A). The SV4401A answers are therefore assumptions, not recordings.
use crate::complex::C;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const Z0: f64 = 50.0;

/// What is connected to the simulated analyzer.
#[derive(Clone, Debug, PartialEq)]
pub enum Scenario {
    /// Ports joined by a short link: S21 = 1.
    Through,
    Open,
    Short,
    Load,
    /// Series-resonant antenna on port 1: resonance, resistance at resonance, loaded Q.
    Antenna { f0_hz: f64, r: f64, q: f64 },
    /// A choke in series between the ports (parallel R || L || C).
    Choke { r: f64, l: f64, c: f64 },
    /// A band-pass filter between the ports.
    Filter { f0_hz: f64, q: f64, loss_db: f64 },
    /// An open-ended coax on port 1: length (m), velocity factor, loss in dB/m at 100 MHz.
    Cable { len_m: f64, vf: f64, loss_db_100m: f64 },
}

impl Scenario {
    pub fn name(&self) -> &'static str {
        match self {
            Scenario::Through => "Through",
            Scenario::Open => "Open",
            Scenario::Short => "Short",
            Scenario::Load => "Load 50 Ω",
            Scenario::Antenna { .. } => "Antenna (40 m dipole-like)",
            Scenario::Choke { .. } => "Choke",
            Scenario::Filter { .. } => "Band-pass filter",
            Scenario::Cable { .. } => "Open coax",
        }
    }

    pub fn all() -> Vec<Scenario> {
        vec![
            Scenario::Antenna { f0_hz: 7.1e6, r: 38.0, q: 12.0 },
            Scenario::Load,
            Scenario::Open,
            Scenario::Short,
            Scenario::Through,
            Scenario::Choke { r: 6000.0, l: 27e-6, c: 2e-12 },
            Scenario::Filter { f0_hz: 14.2e6, q: 8.0, loss_db: 1.0 },
            Scenario::Cable { len_m: 10.0, vf: 0.66, loss_db_100m: 6.0 },
        ]
    }

    /// (S11, S21) at `f` Hz.
    pub fn at(&self, f: f64) -> (C, C) {
        let w = 2.0 * std::f64::consts::PI * f;
        let gamma = |z: C| (z - C::new(Z0, 0.0)) / (z + C::new(Z0, 0.0));
        let tiny = C::new(2e-5, -1e-5);
        match *self {
            Scenario::Through => (C::new(0.002, 0.001), C::new(1.0, -(f / 3e10)).scale(1.0)),
            Scenario::Open => (C::new(1.0, 0.0), tiny),
            Scenario::Short => (C::new(-1.0, 0.0), tiny),
            Scenario::Load => (C::new(0.003, -0.002), tiny),
            Scenario::Antenna { f0_hz, r, q } => {
                let w0 = 2.0 * std::f64::consts::PI * f0_hz;
                let l = q * r / w0;
                let c = 1.0 / (w0 * w0 * l);
                (gamma(C::new(r, w * l - 1.0 / (w * c))), tiny)
            }
            Scenario::Choke { r, l, c } => {
                let z = C::ONE / (C::new(1.0 / r, 0.0) + C::new(0.0, w * c - 1.0 / (w * l)));
                let d = z + C::new(2.0 * Z0, 0.0);
                (z / d, C::new(2.0 * Z0, 0.0) / d)
            }
            Scenario::Filter { f0_hz, q, loss_db } => {
                let x = q * (f / f0_hz - f0_hz / f);
                let d = C::new(1.0, x);
                let a = 10f64.powf(-loss_db / 20.0);
                (C::new(0.0, x) / d, (C::ONE / d).scale(a))
            }
            Scenario::Cable { len_m, vf, loss_db_100m } => {
                let alpha = loss_db_100m / 100.0 * (f / 100e6).sqrt() / 8.686;
                let beta = w / (299_792_458.0 * vf);
                let m = (-2.0 * alpha * len_m).exp();
                let ph = -2.0 * beta * len_m;
                (C::new(m * ph.cos(), m * ph.sin()), tiny)
            }
        }
    }
}

/// Which analyzer to imitate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    H4,
    H,
    D,
    /// Old firmware without `scan ... mask`.
    Legacy,
    Sv4401a,
    /// An SV4401A whose prompt is not "ch> ": tests that the app copes with an unknown prompt.
    Sv4401aOddPrompt,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s.to_ascii_lowercase().as_str() {
            "h4" => Kind::H4,
            "h" => Kind::H,
            "d" => Kind::D,
            "legacy" => Kind::Legacy,
            "sv4401a" | "sv" => Kind::Sv4401a,
            "sv4401a-oddprompt" | "sv-odd" => Kind::Sv4401aOddPrompt,
            _ => return None,
        })
    }
    pub fn all() -> [(&'static str, Kind); 6] {
        [("h4", Kind::H4), ("h", Kind::H), ("d", Kind::D), ("legacy", Kind::Legacy), ("sv4401a", Kind::Sv4401a), ("sv4401a-oddprompt", Kind::Sv4401aOddPrompt)]
    }
    fn version(self) -> &'static str {
        match self {
            Kind::H4 => "1.2.34-DT-1.17",
            Kind::H => "1.2.34",
            Kind::D => "1.2.8",
            Kind::Legacy => "0.2.0",
            Kind::Sv4401a | Kind::Sv4401aOddPrompt => "0.7.3",
        }
    }
    fn info(self) -> &'static str {
        match self {
            Kind::H4 => "Kernel: 4.0\r\nBoard: NanoVNA-H4\r\n",
            Kind::H => "Kernel: 4.0\r\nBoard: NanoVNA-H\r\n",
            Kind::D => "Board: NanoVNA-D\r\n",
            Kind::Legacy => "Board: NanoVNA\r\n",
            Kind::Sv4401a | Kind::Sv4401aOddPrompt => "SV4401A\r\n",
        }
    }
    fn help(self) -> &'static str {
        match self {
            Kind::Legacy => "Commands: help version info scan sweep data frequencies resume pause cal\r\n",
            Kind::Sv4401a | Kind::Sv4401aOddPrompt => "Commands: help reset data frequencies scan sweep pause resume cal save recall marker version info sn resolution\r\n",
            _ => "Commands: help version info scan sweep data frequencies resume pause cal save recall capture\r\n",
        }
    }
    fn prompt(self) -> &'static str {
        if self == Kind::Sv4401aOddPrompt { "" } else { "ch> " }
    }
    fn scan_mask(self) -> bool {
        self != Kind::Legacy
    }
    fn points(self) -> (usize, usize) {
        match self {
            Kind::Sv4401a | Kind::Sv4401aOddPrompt => (101, 1001),
            _ => (2, 1024),
        }
    }
}

static SHARED: OnceLock<Arc<Mutex<Scenario>>> = OnceLock::new();

/// The scenario that every `SimDevice::shared` follows, so a window can change it live.
pub fn shared() -> Arc<Mutex<Scenario>> {
    SHARED.get_or_init(|| Arc::new(Mutex::new(Scenario::Antenna { f0_hz: 7.1e6, r: 38.0, q: 12.0 }))).clone()
}

pub fn set_scenario(s: Scenario) {
    *shared().lock().unwrap() = s;
}

pub fn scenario() -> Scenario {
    shared().lock().unwrap().clone()
}

pub struct SimDevice {
    kind: Kind,
    scen: Arc<Mutex<Scenario>>,
    out: VecDeque<u8>,
    inp: Vec<u8>,
    start: u64,
    stop: u64,
    points: usize,
    /// Every command received, for tests.
    pub log: Vec<String>,
}

impl SimDevice {
    /// Follows the shared scenario (see `set_scenario`).
    pub fn shared(kind: Kind) -> Self {
        Self::with_arc(kind, shared())
    }

    /// Has a scenario of its own.
    pub fn new(kind: Kind, s: Scenario) -> Self {
        Self::with_arc(kind, Arc::new(Mutex::new(s)))
    }

    /// Open a port name such as `sim:h4`.
    pub fn open(name: &str) -> Option<Self> {
        Kind::parse(name.strip_prefix("sim:")?).map(Self::shared)
    }

    fn with_arc(kind: Kind, scen: Arc<Mutex<Scenario>>) -> Self {
        Self { kind, scen, out: VecDeque::new(), inp: Vec::new(), start: 1_000_000, stop: 30_000_000, points: 101, log: Vec::new() }
    }

    fn freqs(&self, start: u64, stop: u64, n: usize) -> Vec<u64> {
        (0..n).map(|i| start + ((stop - start) as f64 * i as f64 / (n.max(2) - 1) as f64).round() as u64).collect()
    }

    fn parse_num(s: &str) -> Option<u64> {
        if let Some(b) = s.strip_prefix("0b") {
            u64::from_str_radix(b, 2).ok()
        } else if let Some(h) = s.strip_prefix("0x") {
            u64::from_str_radix(h, 16).ok()
        } else {
            s.parse().ok()
        }
    }

    fn row(&self, f: u64, mask: u64) -> String {
        let (s11, s21) = self.scen.lock().unwrap().at(f as f64);
        let mut parts: Vec<String> = Vec::new();
        if mask & 1 != 0 {
            parts.push(f.to_string());
        }
        if mask & 2 != 0 {
            parts.push(format!("{:.8} {:.8}", s11.re, s11.im));
        }
        if mask & 4 != 0 {
            parts.push(format!("{:.8} {:.8}", s21.re, s21.im));
        }
        parts.join(" ") + "\r\n"
    }

    fn body(&mut self, cmd: &str) -> String {
        let w: Vec<&str> = cmd.split_whitespace().collect();
        let (pmin, pmax) = self.kind.points();
        match w.as_slice() {
            ["version"] => format!("{}\r\n", self.kind.version()),
            ["help"] => self.kind.help().to_string(),
            ["info"] => self.kind.info().to_string(),
            ["sn"] => "SIM00000001\r\n".to_string(),
            ["scan", a, b, rest @ ..] if self.kind.scan_mask() => {
                let (Some(a), Some(b)) = (Self::parse_num(a), Self::parse_num(b)) else { return "usage: scan {start(Hz)} {stop(Hz)} [points] [outmask]\r\n".into() };
                let n = rest.first().and_then(|p| Self::parse_num(p)).unwrap_or(101) as usize;
                let n = n.clamp(pmin, pmax);
                let mask = rest.get(1).and_then(|m| Self::parse_num(m)).unwrap_or(0);
                self.start = a;
                self.stop = b;
                self.points = n;
                if mask == 0 {
                    return String::new();
                }
                self.freqs(a, b, n).iter().map(|&f| self.row(f, mask)).collect()
            }
            ["sweep", a, b, rest @ ..] => {
                let (Some(a), Some(b)) = (Self::parse_num(a), Self::parse_num(b)) else { return "?\r\n".into() };
                self.start = a;
                self.stop = b;
                self.points = rest.first().and_then(|p| Self::parse_num(p)).unwrap_or(101) as usize;
                self.points = self.points.clamp(pmin, pmax);
                String::new()
            }
            ["frequencies"] => self.freqs(self.start, self.stop, self.points).iter().map(|f| format!("{f}\r\n")).collect(),
            ["data", ch] => {
                let mask = if *ch == "0" { 2 } else { 4 };
                self.freqs(self.start, self.stop, self.points).iter().map(|&f| self.row(f, mask)).collect()
            }
            ["resume"] | ["pause"] | ["reset"] | [] => String::new(),
            ["cal", ..] | ["save", ..] | ["recall", ..] => String::new(),
            _ => format!("{} ?\r\n", w.first().unwrap_or(&"")),
        }
    }

    fn reply(&mut self, cmd: &str) {
        self.log.push(cmd.to_string());
        let body = self.body(cmd);
        let text = format!("{cmd}\r\n{body}{}", self.kind.prompt());
        self.out.extend(text.bytes());
    }
}

impl Read for SimDevice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.out.is_empty() {
            std::thread::sleep(Duration::from_millis(2));
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        let n = buf.len().min(self.out.len());
        for b in buf.iter_mut().take(n) {
            *b = self.out.pop_front().unwrap();
        }
        Ok(n)
    }
}

impl Write for SimDevice {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.inp.extend_from_slice(data);
        while let Some(p) = self.inp.iter().position(|&b| b == b'\r') {
            let line: Vec<u8> = self.inp.drain(..=p).collect();
            let cmd = String::from_utf8_lossy(&line[..line.len() - 1]).trim().to_string();
            self.reply(&cmd);
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choke;
    use crate::device::Model;
    use crate::vna::{swr, Vna};

    fn connect(kind: Kind, s: Scenario) -> Vna<SimDevice> {
        Vna::new(SimDevice::new(kind, s)).unwrap()
    }

    #[test]
    fn every_kind_is_recognised() {
        for (name, kind, model) in [
            ("h4", Kind::H4, Model::NanoVnaH4),
            ("h", Kind::H, Model::NanoVnaH),
            ("d", Kind::D, Model::NanoVnaD),
            ("legacy", Kind::Legacy, Model::NanoVnaD),
            ("sv4401a", Kind::Sv4401a, Model::Sv4401a),
            ("sv4401a-oddprompt", Kind::Sv4401aOddPrompt, Model::Sv4401a),
        ] {
            assert_eq!(Kind::parse(name), Some(kind));
            let v = connect(kind, Scenario::Load);
            assert_eq!(v.info.profile.model, model, "{name}");
        }
        assert!(connect(Kind::Legacy, Scenario::Load).info.scan_mask == false);
        assert!(connect(Kind::Sv4401a, Scenario::Load).info.scan_mask);
        assert!(Kind::parse("nope").is_none());
    }

    #[test]
    fn sv_uses_decimal_masks_and_hides_its_101_point_minimum() {
        let mut v = connect(Kind::Sv4401a, Scenario::Antenna { f0_hz: 7.1e6, r: 38.0, q: 12.0 });
        let s = v.sweep(6_900_000, 7_300_000, 21).unwrap();
        assert_eq!(s.freqs.len(), 21);
        assert_eq!((s.freqs[0], s.freqs[20]), (6_900_000, 7_300_000));
        let cmds = &v.into_port().log;
        assert!(cmds.iter().any(|c| c == "scan 6900000 7300000 101 6"), "{cmds:?}");
        assert!(cmds.iter().all(|c| !c.contains("0b")));
    }

    #[test]
    fn h4_sweeps_exactly_what_was_asked_with_binary_masks() {
        let mut v = connect(Kind::H4, Scenario::Load);
        let s = v.sweep(1_000_000, 30_000_000, 21).unwrap();
        assert_eq!(s.freqs.len(), 21);
        assert!(v.into_port().log.iter().any(|c| c == "scan 1000000 30000000 21 0b110"));
    }

    #[test]
    fn works_without_a_known_prompt() {
        let mut v = connect(Kind::Sv4401aOddPrompt, Scenario::Load);
        assert!(v.info.version.starts_with("0.7"));
        let s = v.sweep(1_000_000, 2_000_000, 101).unwrap();
        assert_eq!(s.freqs.len(), 101);
    }

    #[test]
    fn legacy_firmware_sweeps_too() {
        let mut v = connect(Kind::Legacy, Scenario::Load);
        let s = v.sweep(1_000_000, 2_000_000, 11).unwrap();
        assert_eq!(s.s11.len(), 11);
    }

    #[test]
    fn antenna_dips_at_its_resonance_on_every_model() {
        for kind in [Kind::H4, Kind::Sv4401a, Kind::Legacy, Kind::Sv4401aOddPrompt] {
            let mut v = connect(kind, Scenario::Antenna { f0_hz: 7.1e6, r: 38.0, q: 12.0 });
            let s = v.sweep(6_500_000, 7_700_000, 61).unwrap();
            let (i, best) = s.s11.iter().map(|&g| swr(g)).enumerate().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap();
            assert!((s.freqs[i] as f64 - 7.1e6).abs() < 40_000.0, "{kind:?} {}", s.freqs[i]);
            assert!((best - 50.0 / 38.0).abs() < 0.05, "{kind:?} {best}");
        }
    }

    #[test]
    fn a_simulated_choke_measures_like_the_model() {
        let mut v = connect(Kind::Sv4401a, Scenario::Through);
        let th = v.sweep(1_000_000, 30_000_000, 201).unwrap();
        let mut v = connect(Kind::Sv4401a, Scenario::Choke { r: 6000.0, l: 27e-6, c: 2e-12 });
        let ch = v.sweep(1_000_000, 30_000_000, 201).unwrap();
        let r = choke::series(&ch.s21, &th.s21);
        let (f, p) = choke::peak(&ch.freqs, &r).unwrap();
        assert!((p.abs() - 6000.0).abs() / 6000.0 < 0.08, "{}", p.abs());
        assert!((f as f64 / 1e6 - 21.6).abs() < 1.0, "{f}");
    }

    #[test]
    fn open_and_short_are_what_they_say() {
        let mut v = connect(Kind::H4, Scenario::Open);
        let s = v.sweep(1_000_000, 2_000_000, 11).unwrap();
        assert!(s.s11[5].re > 0.99);
        let mut v = connect(Kind::H4, Scenario::Short);
        assert!(v.sweep(1_000_000, 2_000_000, 11).unwrap().s11[5].re < -0.99);
    }

    #[test]
    fn a_filter_is_flat_at_its_centre_and_falls_away() {
        let mut v = connect(Kind::H4, Scenario::Filter { f0_hz: 14.2e6, q: 8.0, loss_db: 1.0 });
        let s = v.sweep(8_000_000, 24_000_000, 161).unwrap();
        let mag = |i: usize| s.s21[i].abs();
        let top = (0..161).max_by(|&a, &b| mag(a).partial_cmp(&mag(b)).unwrap()).unwrap();
        assert!((s.freqs[top] as f64 - 14.2e6).abs() < 150_000.0);
        assert!(mag(0) < mag(top) * 0.5);
    }
}
