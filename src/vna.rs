use crate::device::{self, Profile};
use crate::shell::Shell;
use crate::touchstone::num_like::C;
use anyhow::{anyhow, bail, Context, Result};
use std::io::{Read, Write};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct VnaInfo {
    pub version: String,
    pub info: Vec<String>,
    pub commands: Vec<String>,
    pub scan_mask: bool,
    pub profile: Profile,
}

#[derive(Debug, Clone)]
pub struct Sweep {
    pub freqs: Vec<u64>,
    pub s11: Vec<C>,
    pub s21: Vec<C>,
}

pub struct Vna<P: Read + Write> {
    shell: Shell<P>,
    pub info: VnaInfo,
}

const SHORT: Duration = Duration::from_secs(2);

/// Parse "1.2.34" style version prefixes out of a `version` reply such as "1.2.34-DT-1.17".
fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let digits: String = s
        .trim()
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut it = digits.split('.').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

impl<P: Read + Write> Vna<P> {
    pub fn new(port: P) -> Result<Self> {
        let mut shell = Shell::new(port);
        // Wake the shell: a bare CR makes the device print a fresh prompt.
        let _ = shell.exec("", Duration::from_millis(500));
        // The handshake accepts a reply that just stops, in case the prompt is not "ch> ".
        let idle = Some(Duration::from_millis(300));
        let version = shell
            .exec_with("version", SHORT, idle)?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("device sent no version"))?;
        let commands = shell
            .exec_with("help", SHORT, idle)?
            .join(" ")
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect::<Vec<_>>();
        let info = shell.exec_with("info", SHORT, idle).unwrap_or_default();
        if !shell.prompt_seen {
            shell.idle = idle;
        }
        let mut profile = device::detect(&version, &info, &commands, None);
        // Same rule the NanoVNA-Saver driver uses: firmware >= 0.7.1 has `scan ... 0bMASK`.
        // The SV models have it from the start.
        let is_sv = matches!(profile.model, device::Model::Sv4401a | device::Model::Sv6301a);
        profile.scan_mask = is_sv || parse_version(&version).map_or(false, |v| v >= (0, 7, 1));
        let scan_mask = profile.scan_mask;
        Ok(Self { shell, info: VnaInfo { version, info, commands, scan_mask, profile } })
    }

    /// Tell the driver what USB device the port belongs to, and recognise the model again.
    pub fn set_usb(&mut self, usb: Option<device::UsbInfo>) {
        let mut p = device::detect(&self.info.version, &self.info.info, &self.info.commands, usb.as_ref());
        let is_sv = matches!(p.model, device::Model::Sv4401a | device::Model::Sv6301a);
        p.scan_mask = is_sv || self.info.scan_mask;
        self.info.profile = p;
    }

    /// Give the port back (tests read what the simulator was sent).
    pub fn into_port(self) -> P {
        self.shell.into_inner()
    }

    /// Send any shell command and return its reply lines (for debugging and probing).
    pub fn raw(&mut self, cmd: &str) -> Result<Vec<String>> {
        self.shell.exec(cmd, SHORT)
    }

    pub fn has_command(&self, name: &str) -> bool {
        self.info.commands.iter().any(|c| c == name)
    }

    /// Sweep `start..=stop` Hz with `points` points and return frequencies, S11 and S21.
    pub fn sweep(&mut self, start: u64, stop: u64, points: usize) -> Result<Sweep> {
        if start >= stop || points < 2 {
            bail!("need start < stop and at least 2 points");
        }
        let ask = self.info.profile.ask_points(points);
        let timeout = Duration::from_secs(5 + ask as u64 / 20);
        if self.info.scan_mask {
            let (m_freq, _) = self.info.profile.masks();
            let freqs = self
                .shell
                .exec(&format!("scan {start} {stop} {ask} {m_freq}"), timeout)?
                .iter()
                .map(|l| l.parse::<u64>().with_context(|| format!("bad frequency line `{l}`")))
                .collect::<Result<Vec<_>>>()?;
            let (s11, s21) = self.scan_data(start, stop, ask, timeout)?;
            Self::check(freqs.len(), s11.len(), ask)?;
            Ok(Self::thin(Sweep { freqs, s11, s21 }, points))
        } else {
            self.shell.exec(&format!("sweep {start} {stop} {ask}"), SHORT)?;
            self.shell.exec("resume", SHORT)?;
            let freqs = self
                .shell
                .exec("frequencies", timeout)?
                .iter()
                .map(|l| l.parse::<u64>().with_context(|| format!("bad frequency line `{l}`")))
                .collect::<Result<Vec<_>>>()?;
            let s11 = Self::parse_pairs(&self.shell.exec("data 0", timeout)?)?;
            let s21 = Self::parse_pairs(&self.shell.exec("data 1", timeout)?)?;
            Self::check(freqs.len(), s11.len(), ask)?;
            Ok(Self::thin(Sweep { freqs, s11, s21 }, points))
        }
    }

    /// Fast path for live tuning: one command, frequencies computed instead of read back.
    /// Falls back to a normal sweep on firmware without `scan ... mask`.
    pub fn sweep_fast(&mut self, start: u64, stop: u64, points: usize) -> Result<Sweep> {
        if !self.info.scan_mask {
            return self.sweep(start, stop, points);
        }
        if start >= stop || points < 2 {
            bail!("need start < stop and at least 2 points");
        }
        let ask = self.info.profile.ask_points(points);
        let timeout = Duration::from_secs(3 + ask as u64 / 20);
        let (s11, s21) = self.scan_data(start, stop, ask, timeout)?;
        if s11.len() != ask {
            bail!("device returned {} data points, expected {ask}", s11.len());
        }
        let step = (stop - start) as f64 / (ask - 1) as f64;
        let freqs = (0..ask).map(|i| start + (step * i as f64).round() as u64).collect();
        Ok(Self::thin(Sweep { freqs, s11, s21 }, points))
    }

    fn scan_data(&mut self, start: u64, stop: u64, points: usize, t: Duration) -> Result<(Vec<C>, Vec<C>)> {
        let (_, m_data) = self.info.profile.masks();
        let lines = self.shell.exec(&format!("scan {start} {stop} {points} {m_data}"), t)?;
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for l in &lines {
            let v: Vec<f64> = l.split_whitespace().map(str::parse).collect::<Result<_, _>>()
                .with_context(|| format!("bad data line `{l}`"))?;
            if v.len() != 4 {
                bail!("expected 4 numbers in `{l}`");
            }
            a.push(C { re: v[0], im: v[1] });
            b.push(C { re: v[2], im: v[3] });
        }
        Ok((a, b))
    }

    /// A device that cannot sweep as few points as asked gives more: keep an even selection,
    /// first and last point included.
    fn thin(s: Sweep, want: usize) -> Sweep {
        if s.freqs.len() <= want {
            return s;
        }
        let ix = device::thin_indices(s.freqs.len(), want);
        Sweep { freqs: ix.iter().map(|&i| s.freqs[i]).collect(), s11: ix.iter().map(|&i| s.s11[i]).collect(), s21: ix.iter().map(|&i| s.s21[i]).collect() }
    }

    fn parse_pairs(lines: &[String]) -> Result<Vec<C>> {
        lines
            .iter()
            .map(|l| {
                let v: Vec<f64> = l.split_whitespace().map(str::parse).collect::<Result<_, _>>()
                    .with_context(|| format!("bad data line `{l}`"))?;
                if v.len() != 2 {
                    bail!("expected 2 numbers in `{l}`");
                }
                Ok(C { re: v[0], im: v[1] })
            })
            .collect()
    }

    fn check(nf: usize, nd: usize, want: usize) -> Result<()> {
        if nf != want || nd != want {
            bail!("device returned {nf} frequencies and {nd} data points, expected {want}");
        }
        Ok(())
    }
}

/// |Γ| -> SWR, clamped when the reflection is ≥ 1.
pub fn swr(g: C) -> f64 {
    let m = (g.re * g.re + g.im * g.im).sqrt();
    if m >= 0.999_999 { f64::INFINITY } else { (1.0 + m) / (1.0 - m) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A fake device: replies to each `\r`-terminated command from a script.
    struct Fake {
        out: VecDeque<u8>,
        inp: Vec<u8>,
        nanovna_d: bool,
    }
    impl Fake {
        fn new(nanovna_d: bool) -> Self { Self { out: VecDeque::new(), inp: vec![], nanovna_d } }
        fn reply(&mut self, cmd: &str) {
            let body = match cmd.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["version"] => if self.nanovna_d { "1.2.34\r\n" } else { "0.2.0\r\n" }.to_string(),
                ["help"] => "Commands: help version info scan sweep data frequencies capture\r\n".into(),
                ["info"] => "Board: NanoVNA-H4\r\n".into(),
                ["scan", _, _, n, "0b001"] => (0..n.parse::<u64>().unwrap()).map(|i| format!("{}\r\n", 1_000_000 + i * 1000)).collect(),
                ["scan", _, _, n, "0b110"] => (0..n.parse::<u64>().unwrap()).map(|_| "0.1 -0.2 0.01 0.02\r\n".to_string()).collect(),
                ["sweep", ..] | ["resume"] | [] => String::new(),
                ["frequencies"] => (0..11).map(|i| format!("{}\r\n", 1_000_000 + i * 1000)).collect(),
                ["data", _] => (0..11).map(|_| "0.1 -0.2\r\n".to_string()).collect(),
                _ => "?\r\n".into(),
            };
            self.out.extend(format!("{cmd}\r\n{body}ch> ").bytes());
        }
    }
    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(self.out.len());
            for b in buf.iter_mut().take(n) { *b = self.out.pop_front().unwrap(); }
            Ok(n)
        }
    }
    impl Write for Fake {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.inp.extend_from_slice(data);
            while let Some(p) = self.inp.iter().position(|&b| b == b'\r') {
                let line: Vec<u8> = self.inp.drain(..=p).collect();
                let cmd = String::from_utf8_lossy(&line[..line.len() - 1]).to_string();
                self.reply(&cmd);
            }
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    #[test]
    fn scan_mask_sweep() {
        let mut v = Vna::new(Fake::new(true)).unwrap();
        assert!(v.info.scan_mask);
        let s = v.sweep(1_000_000, 2_000_000, 5).unwrap();
        assert_eq!(s.freqs.len(), 5);
        assert_eq!(s.s11[0], C { re: 0.1, im: -0.2 });
        assert_eq!(s.s21[4], C { re: 0.01, im: 0.02 });
    }

    #[test]
    fn legacy_sweep() {
        let mut v = Vna::new(Fake::new(false)).unwrap();
        assert!(!v.info.scan_mask);
        let s = v.sweep(1_000_000, 2_000_000, 11).unwrap();
        assert_eq!(s.freqs.len(), 11);
    }

    #[test]
    fn swr_matches_theory() {
        assert!((swr(C { re: 1.0 / 3.0, im: 0.0 }) - 2.0).abs() < 1e-9);
        assert!((swr(C { re: 0.0, im: 0.0 }) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("1.2.34-DT-1.17"), Some((1, 2, 34)));
        assert_eq!(parse_version("0.7.1"), Some((0, 7, 1)));
    }
}
