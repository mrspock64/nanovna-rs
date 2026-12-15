//! Time-domain reflectometry from S11 frequency data: where along a cable do reflections
//! happen (a break, a short, a bad connector, the far end)?
//!
//! The sweep must be on the grid f_k = k·Δf (k = 1..N), which `spec_for_range` produces. The
//! data is windowed, mirrored to a real spectrum and inverse-transformed (the missing DC value
//! is estimated, see `compute`). Summing the impulse response gives the step response, whose
//! value just after an event is the reflection coefficient seen there.
use crate::complex::C;
use anyhow::{bail, Result};

pub const C0: f64 = 299_792_458.0;
/// Highest frequency we ask of the analyzer for TDR sweeps.
pub const MAX_HZ: f64 = 1.4e9;
pub const POINTS: usize = 201;

#[derive(Clone, Copy, Debug)]
pub struct TdrSpec {
    pub df_hz: u64,
    pub points: usize,
}

impl TdrSpec {
    pub fn start(&self) -> u64 {
        self.df_hz
    }
    pub fn stop(&self) -> u64 {
        self.df_hz * self.points as u64
    }
    /// Distance covered before the pattern repeats, one way.
    pub fn range_m(&self, vf: f64) -> f64 {
        C0 * vf / (2.0 * self.df_hz as f64)
    }
    /// Rough size of the smallest feature that can be told apart.
    pub fn resolution_m(&self, vf: f64) -> f64 {
        1.5 * C0 * vf / (2.0 * self.stop() as f64)
    }
}

/// Pick the widest sweep that still covers `max_len_m` of cable (wider means finer detail).
pub fn spec_for_range(max_len_m: f64, vf: f64) -> TdrSpec {
    let n = POINTS;
    let needed = max_len_m * 1.3 + 1.0;
    let df = C0 * vf / (2.0 * needed);
    let df = df.min(MAX_HZ / n as f64).max(50_000.0);
    TdrSpec { df_hz: df.round() as u64, points: n }
}

#[derive(Clone, Debug)]
pub struct Tdr {
    pub dist_m: Vec<f64>,
    /// Reflection coefficient seen at each distance (the step response).
    pub step: Vec<f64>,
    pub impulse: Vec<f64>,
    pub dist_step_m: f64,
    pub range_m: f64,
    pub resolution_m: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Impedance goes up: an open end or a break.
    High,
    /// Impedance goes down: a short, or a crushed or wet section.
    Low,
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub dist_m: f64,
    /// Size of the reflection (positive = higher impedance).
    pub rho: f64,
    pub kind: Kind,
    /// Impedance of the line just after the event, in ohms (50 ohm reference).
    pub z_after: f64,
}

fn fft(a: &mut [C]) {
    let n = a.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        let wl = C::new(ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let mut w = C::ONE;
            for k in 0..len / 2 {
                let u = a[i + k];
                let v = a[i + k + len / 2] * w;
                a[i + k] = u + v;
                a[i + k + len / 2] = u - v;
                w = w * wl;
            }
        }
        len <<= 1;
    }
}

pub fn compute(freqs: &[u64], s11: &[C], vf: f64) -> Result<Tdr> {
    // Pass 1 without DC data finds the strongest reflection. Pass 2 estimates the missing
    // DC value by turning the first point back by that reflection's delay (a lone reflector
    // has a real, frequency-independent value there). Several reflectors make it approximate.
    let first = transform(freqs, s11, vf, 0.0)?;
    let (imax, _) = first.impulse.iter().take(first.impulse.len() / 2).enumerate().fold((0, 0.0f64), |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b });
    let df = (freqs[freqs.len() - 1] - freqs[0]) as f64 / (freqs.len() - 1) as f64;
    let ph = 4.0 * std::f64::consts::PI * df * first.dist_m[imax] / (C0 * vf);
    let dc = (s11[0] * C::new(ph.cos(), ph.sin())).re.clamp(-1.0, 1.0);
    transform(freqs, s11, vf, dc)
}

fn transform(freqs: &[u64], s11: &[C], vf: f64, dc: f64) -> Result<Tdr> {
    let n = freqs.len();
    if n < 8 || s11.len() != n {
        bail!("need at least 8 points");
    }
    let df = (freqs[n - 1] - freqs[0]) as f64 / (n - 1) as f64;
    if (freqs[0] as f64 - df).abs() > 0.02 * df {
        bail!("the sweep must start at one frequency step (use the TDR sweep settings)");
    }
    let m = (8 * n).next_power_of_two();
    let mut x = vec![C::ZERO; m];
    x[0] = C::new(dc, 0.0);
    for (i, g) in s11.iter().enumerate() {
        let k = i + 1;
        let w = 0.5 * (1.0 + (std::f64::consts::PI * k as f64 / (n + 1) as f64).cos());
        let v = g.scale(w);
        x[k] = v;
        x[m - k] = C::new(v.re, -v.im);
    }
    // inverse FFT via conjugation
    for v in x.iter_mut() {
        v.im = -v.im;
    }
    fft(&mut x);
    let impulse: Vec<f64> = x.iter().map(|v| v.re / m as f64).collect();
    let mut acc = 0.0;
    let step: Vec<f64> = impulse.iter().map(|v| { acc += v; acc }).collect();
    let v = C0 * vf;
    let dt = 1.0 / (m as f64 * df);
    let dist_step_m = v * dt / 2.0;
    let dist_m: Vec<f64> = (0..m).map(|i| i as f64 * dist_step_m).collect();
    let b = freqs[n - 1] as f64;
    Ok(Tdr { dist_m, step, impulse, dist_step_m, range_m: v / (2.0 * df), resolution_m: 1.5 * v / (2.0 * b) })
}

/// Reflections found along the cable, nearest first. `min_rho` is the smallest size to report.
pub fn events(t: &Tdr, min_rho: f64) -> Vec<Event> {
    let m = t.impulse.len();
    let w = ((t.resolution_m / t.dist_step_m).round() as usize).max(2);
    let a: Vec<f64> = t.impulse.iter().map(|v| v.abs()).collect();
    let amax = a.iter().cloned().fold(0.0, f64::max);
    if amax <= 0.0 {
        return vec![];
    }
    let thr = 0.04 * amax;
    let mut out = Vec::new();
    let mut acc = 0.0; // reflections so far, the running step
    for i in w..m.saturating_sub(2 * w) {
        if a[i] < thr {
            continue;
        }
        if (i - w..=i + w).any(|j| j != i && a[j] > a[i]) {
            continue;
        }
        let rho: f64 = t.impulse[i - w..=i + w].iter().sum();
        if rho.abs() < min_rho {
            continue;
        }
        if out.last().is_some_and(|e: &Event| t.dist_m[i] - e.dist_m < t.resolution_m * 0.8) {
            continue;
        }
        acc = (acc + rho).clamp(-0.99, 0.99);
        let s = acc;
        out.push(Event { dist_m: t.dist_m[i], rho, kind: if rho > 0.0 { Kind::High } else { Kind::Low }, z_after: 50.0 * (1.0 + s) / (1.0 - s) });
    }
    out
}

/// The strongest reflection, the usual "end of the cable" candidate.
pub fn strongest(ev: &[Event]) -> Option<Event> {
    ev.iter().copied().max_by(|a, b| a.rho.abs().partial_cmp(&b.rho.abs()).unwrap())
}

/// Synthetic S11 of a cable with the given (distance m, reflection) pairs. For tests and the
/// developer demo (`NANOVNA_CABLE_DEMO=1`).
pub fn synth(spec: TdrSpec, vf: f64, reflections: &[(f64, f64)]) -> (Vec<u64>, Vec<C>) {
    let v = C0 * vf;
    let freqs: Vec<u64> = (1..=spec.points as u64).map(|k| k * spec.df_hz).collect();
    let s11 = freqs
        .iter()
        .map(|&f| {
            reflections.iter().fold(C::ZERO, |acc, &(d, rho)| {
                let ph = -4.0 * std::f64::consts::PI * f as f64 * d / v;
                acc + C::new(ph.cos(), ph.sin()).scale(rho)
            })
        })
        .collect();
    (freqs, s11)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_covers_the_cable() {
        for &l in &[1.0, 10.0, 30.0, 100.0] {
            let s = spec_for_range(l, 0.66);
            assert!(s.range_m(0.66) > l * 1.2, "range too short for {l} m");
            assert!(s.stop() as f64 <= 1.5e9);
            assert!(s.start() >= 50_000);
        }
        assert!(spec_for_range(10.0, 0.66).resolution_m(0.66) < spec_for_range(100.0, 0.66).resolution_m(0.66));
    }

    #[test]
    fn finds_a_single_open_end() {
        let vf = 0.66;
        let spec = spec_for_range(20.0, vf);
        let (f, s) = synth(spec, vf, &[(12.34, 0.9)]);
        let t = compute(&f, &s, vf).unwrap();
        let ev = events(&t, 0.05);
        let e = strongest(&ev).unwrap();
        assert!((e.dist_m - 12.34).abs() < t.resolution_m, "found {} m", e.dist_m);
        assert!((e.rho - 0.9).abs() < 0.15, "rho {}", e.rho);
        assert_eq!(e.kind, Kind::High);
        // the step response settles at the reflection coefficient after the event
        let i = ((12.34 + 2.0 * t.resolution_m) / t.dist_step_m) as usize;
        assert!((t.step[i] - 0.9).abs() < 0.15, "step {}", t.step[i]);
    }

    #[test]
    fn a_short_points_the_other_way_and_two_events_are_ordered() {
        let vf = 0.66;
        let spec = spec_for_range(40.0, vf);
        let (f, s) = synth(spec, vf, &[(8.0, -0.3), (30.0, 0.8)]);
        let t = compute(&f, &s, vf).unwrap();
        let ev = events(&t, 0.05);
        assert!(ev.len() >= 2, "{ev:?}");
        assert_eq!(ev[0].kind, Kind::Low);
        assert!((ev[0].dist_m - 8.0).abs() < t.resolution_m);
        let last = ev.last().unwrap();
        assert_eq!(last.kind, Kind::High);
        assert!((last.dist_m - 30.0).abs() < t.resolution_m);
    }

    #[test]
    fn finds_a_weak_fault_before_the_end() {
        let vf = 0.66;
        let spec = spec_for_range(30.0, vf);
        let (f, s) = synth(spec, vf, &[(4.1, -0.12), (12.3, 0.85)]);
        let t = compute(&f, &s, vf).unwrap();
        let ev = events(&t, 0.05);
        assert_eq!(ev.len(), 2, "{ev:?}");
        assert!((ev[0].dist_m - 4.1).abs() < t.resolution_m);
        assert_eq!(ev[0].kind, Kind::Low);
    }

    #[test]
    fn rejects_an_irregular_grid() {
        let f: Vec<u64> = (0..20).map(|i| 5_000_000 + i * 1_000_000).collect();
        assert!(compute(&f, &vec![C::ZERO; 20], 0.66).is_err());
    }
}

