//! Common-mode choke / balun / ferrite measurement from S21.
//!
//! The choke sits in series between the two ports (see the fixture text in the GUI). With a
//! "through" reference (the same fixture with the choke replaced by a short link) the
//! normalised S21 gives the series impedance: S21 = 2·Z0 / (2·Z0 + Z), so
//! Z = 2·Z0·(1/S21 − 1).
//!
//! A series measurement is best for high impedances, which is what a good choke has. It runs
//! out where S21 sinks into the noise and leakage between the ports.
use crate::bands::BANDS;
use crate::complex::C;
use serde::{Deserialize, Serialize};

pub const Z0: f64 = 50.0;
/// |S21| below this (about -50 dB) is too weak to trust. That caps Z at roughly 30 kohm.
pub const FLOOR: f64 = 0.003;

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub z: C,
    /// S21 was below `FLOOR`: the real impedance is at least this high, possibly much higher.
    pub limited: bool,
}

impl Reading {
    pub fn abs(&self) -> f64 {
        self.z.abs()
    }
}

/// Impedance at every point. `thru` must be the same length and frequencies as `s21`.
pub fn series(s21: &[C], thru: &[C]) -> Vec<Reading> {
    series_floor(s21, thru, FLOOR)
}

/// With a leakage reference: S21 measured with nothing between the two ports. The part of the
/// signal that goes around the choke instead of through it is subtracted from both the through
/// and the choke measurement, which pushes the limit up to roughly 100 kohm.
pub fn series_leak(s21: &[C], thru: &[C], leak: &[C]) -> Vec<Reading> {
    let s: Vec<C> = s21.iter().zip(leak).map(|(&a, &l)| a - l).collect();
    let t: Vec<C> = thru.iter().zip(leak).map(|(&a, &l)| a - l).collect();
    series_floor(&s, &t, FLOOR_LEAK)
}

/// |S21| below this, after the leakage is taken away, is too weak to trust (about -58 dB).
pub const FLOOR_LEAK: f64 = 0.0012;

fn series_floor(s21: &[C], thru: &[C], floor: f64) -> Vec<Reading> {
    s21.iter()
        .zip(thru)
        .map(|(&s, &t)| {
            if t.abs() < 1e-6 {
                return Reading { z: C::new(1e9, 0.0), limited: true };
            }
            let n = s / t;
            let limited = n.abs() < floor;
            let n = if n.abs() < 1e-9 { C::new(1e-9, 0.0) } else { n };
            let z = (C::ONE / n - C::ONE).scale(2.0 * Z0);
            Reading { z, limited }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    Excellent,
    Good,
    Fair,
    Poor,
}

impl Rating {
    pub fn label(self) -> &'static str {
        match self {
            Rating::Excellent => "Excellent",
            Rating::Good => "Good",
            Rating::Fair => "Fair",
            Rating::Poor => "Weak",
        }
    }
}

/// Rule of thumb for a feedline choke: a few kilohm or more stops common-mode current.
pub fn rate(z_abs: f64) -> Rating {
    if z_abs >= 5000.0 {
        Rating::Excellent
    } else if z_abs >= 2000.0 {
        Rating::Good
    } else if z_abs >= 1000.0 {
        Rating::Fair
    } else {
        Rating::Poor
    }
}

/// The reading at `f_hz`, between the two nearest points.
pub fn at(freqs: &[u64], r: &[Reading], f_hz: f64) -> Option<Reading> {
    if freqs.len() < 2 || f_hz < freqs[0] as f64 || f_hz > *freqs.last()? as f64 {
        return None;
    }
    let i = freqs.partition_point(|&f| (f as f64) < f_hz).clamp(1, freqs.len() - 1);
    let (f0, f1) = (freqs[i - 1] as f64, freqs[i] as f64);
    let t = if f1 > f0 { (f_hz - f0) / (f1 - f0) } else { 0.0 };
    let (a, b) = (r[i - 1], r[i]);
    Some(Reading { z: a.z.scale(1.0 - t) + b.z.scale(t), limited: a.limited || b.limited })
}

/// Frequency and size of the highest impedance (the choke's resonance).
pub fn peak(freqs: &[u64], r: &[Reading]) -> Option<(u64, Reading)> {
    freqs.iter().copied().zip(r.iter().copied()).max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap())
}


/// What a choke has to do: at least `min_ohm` across every one of these bands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    /// Indices into `bands::BANDS`.
    pub bands: Vec<usize>,
    pub min_ohm: f64,
}

impl Default for Spec {
    fn default() -> Self {
        // 80, 40, 20, 15 and 10 m, and the "Good" limit.
        Self { bands: vec![1, 3, 5, 7, 9], min_ohm: 2000.0 }
    }
}

impl Spec {
    pub fn is_valid(&self) -> bool {
        !self.bands.is_empty() && self.min_ohm > 0.0 && self.bands.iter().all(|&i| i < BANDS.len())
    }
}

/// The weakest point of the choke inside `lo_mhz..hi_mhz`, edges included.
pub fn band_min(freqs: &[u64], r: &[Reading], lo_mhz: f64, hi_mhz: f64) -> Option<Reading> {
    let mut cand: Vec<Reading> = Vec::new();
    cand.extend(at(freqs, r, lo_mhz * 1e6));
    cand.extend(at(freqs, r, hi_mhz * 1e6));
    for (&f, &x) in freqs.iter().zip(r) {
        let m = f as f64 / 1e6;
        if m >= lo_mhz && m <= hi_mhz {
            cand.push(x);
        }
    }
    cand.into_iter().min_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap())
}

#[derive(Clone, Copy, Debug)]
pub struct BandCheck {
    pub band: usize,
    /// None: the sweep does not reach this band.
    pub worst: Option<Reading>,
    pub ok: bool,
}

#[derive(Clone, Debug)]
pub struct Verdict {
    pub pass: bool,
    pub bands: Vec<BandCheck>,
}

pub fn verdict(freqs: &[u64], r: &[Reading], spec: &Spec) -> Verdict {
    let bands: Vec<BandCheck> = spec
        .bands
        .iter()
        .filter(|&&i| i < BANDS.len())
        .map(|&i| {
            let b = &BANDS[i];
            let worst = band_min(freqs, r, b.start, b.stop);
            let covered = freqs.first().is_some_and(|&f| f as f64 / 1e6 <= b.start + 1e-9) && freqs.last().is_some_and(|&f| f as f64 / 1e6 >= b.stop - 1e-9);
            let ok = covered && worst.is_some_and(|w| w.abs() >= spec.min_ohm);
            BandCheck { band: i, worst, ok }
        })
        .collect();
    Verdict { pass: !bands.is_empty() && bands.iter().all(|b| b.ok), bands }
}

/// Stretches (low, high) in Hz where |Z| stays at or above `min_ohm`, from the measured points.
pub fn usable(freqs: &[u64], r: &[Reading], min_ohm: f64) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for i in 0..freqs.len().min(r.len()) {
        let good = r[i].abs() >= min_ohm;
        match (good, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((freqs[s], freqs[i - 1]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((freqs[s], *freqs.last().unwrap()));
    }
    out
}

/// A parallel R || L || C: the usual first model of a choke around its resonance.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub r: f64,
    pub l: f64,
    pub c: f64,
    /// Typical distance between the model and the measurement, in dB (of |Z|).
    pub rms_db: f64,
}

impl Model {
    pub fn z(&self, f_hz: f64) -> C {
        let w = 2.0 * std::f64::consts::PI * f_hz;
        C::ONE / (C::new(1.0 / self.r, 0.0) + C::new(0.0, w * self.c - 1.0 / (w * self.l)))
    }
    pub fn f0(&self) -> f64 {
        1.0 / (2.0 * std::f64::consts::PI * (self.l * self.c).sqrt())
    }
    /// Where the model stays at or above `min_ohm`, between `lo` and `hi` Hz.
    pub fn usable(&self, min_ohm: f64, lo: f64, hi: f64) -> Vec<(f64, f64)> {
        let n = 600;
        let f = |i: usize| lo * (hi / lo).powf(i as f64 / n as f64);
        let mut out = Vec::new();
        let mut start: Option<f64> = None;
        for i in 0..=n {
            let good = self.z(f(i)).abs() >= min_ohm;
            match (good, start) {
                (true, None) => start = Some(f(i)),
                (false, Some(s)) => {
                    out.push((s, f(i - 1)));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            out.push((s, hi));
        }
        out
    }
}

/// Fit a parallel R-L-C to the measured |Z|. None when there is too little to go on.
pub fn fit(freqs: &[u64], r: &[Reading]) -> Option<Model> {
    let pts: Vec<(f64, f64)> = freqs.iter().zip(r).filter(|(_, x)| !x.limited && x.abs() > 1.0).map(|(&f, x)| (f as f64, x.abs())).collect();
    if pts.len() < 8 {
        return None;
    }
    let (f0, r0) = pts.iter().copied().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())?;
    let half = r0 / 2f64.sqrt();
    let lo = pts.iter().rev().find(|p| p.0 < f0 && p.1 < half).map(|p| p.0);
    let hi = pts.iter().find(|p| p.0 > f0 && p.1 < half).map(|p| p.0);
    let q0 = match (lo, hi) {
        (Some(a), Some(b)) if b > a => f0 / (b - a),
        _ => 1.0,
    }
    .clamp(0.2, 50.0);
    let w0 = 2.0 * std::f64::consts::PI * f0;
    let mut p = [r0.ln(), (r0 / (q0 * w0)).ln(), (q0 / (r0 * w0)).ln()];
    let cost = |p: &[f64; 3]| {
        let m = Model { r: p[0].exp(), l: p[1].exp(), c: p[2].exp(), rms_db: 0.0 };
        pts.iter().map(|&(f, z)| (m.z(f).abs().ln() - z.ln()).powi(2)).sum::<f64>() / pts.len() as f64
    };
    let mut best = cost(&p);
    let mut step = 0.5;
    while step > 1e-4 {
        let mut moved = false;
        for k in 0..3 {
            for dir in [1.0, -1.0] {
                let mut q = p;
                q[k] += dir * step;
                let c = cost(&q);
                if c < best {
                    best = c;
                    p = q;
                    moved = true;
                }
            }
        }
        if !moved {
            step /= 2.0;
        }
    }
    Some(Model { r: p[0].exp(), l: p[1].exp(), c: p[2].exp(), rms_db: 20.0 / std::f64::consts::LN_10 * best.sqrt() })
}

/// How much a choke in series with a common-mode loop of impedance `zcm` (ohm, resistive) cuts
/// the common-mode current: a rough estimate, the real loop is not known.
pub fn attenuation_db(z: C, zcm: f64) -> f64 {
    20.0 * ((C::new(zcm, 0.0) + z).abs() / zcm).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s21_of(z: C) -> C {
        C::new(2.0 * Z0, 0.0) / (C::new(2.0 * Z0, 0.0) + z)
    }

    #[test]
    fn recovers_a_known_impedance() {
        let zs = [C::new(2000.0, 500.0), C::new(300.0, -800.0), C::new(10.0, 50.0), C::new(0.0, 4000.0)];
        let s21: Vec<C> = zs.iter().map(|&z| s21_of(z)).collect();
        let thru = vec![C::ONE; zs.len()];
        for (r, z) in series(&s21, &thru).iter().zip(zs) {
            assert!((r.z.re - z.re).abs() < 1e-6 * z.abs().max(1.0) && (r.z.im - z.im).abs() < 1e-6 * z.abs().max(1.0), "{:?} vs {:?}", r.z, z);
            assert!(!r.limited);
        }
    }

    #[test]
    fn a_lossy_through_is_normalised_away() {
        let z = C::new(1500.0, 2500.0);
        let phase = -20f64.to_radians();
        let thru = C::new(phase.cos(), phase.sin()).scale(0.9);
        let r = series(&[s21_of(z) * thru], &[thru]);
        assert!((r[0].z.re - z.re).abs() < 1e-6 && (r[0].z.im - z.im).abs() < 1e-6);
    }

    #[test]
    fn very_high_impedance_is_flagged_not_believed() {
        let r = series(&[s21_of(C::new(0.0, 200_000.0))], &[C::ONE]);
        assert!(r[0].limited);
        assert!(r[0].abs() > 30_000.0);
    }

    #[test]
    fn rating_steps() {
        assert_eq!(rate(6000.0), Rating::Excellent);
        assert_eq!(rate(2500.0), Rating::Good);
        assert_eq!(rate(1200.0), Rating::Fair);
        assert_eq!(rate(300.0), Rating::Poor);
    }

    #[test]
    fn interpolates_and_finds_the_peak() {
        let freqs = [1_000_000u64, 2_000_000, 3_000_000];
        let r: Vec<Reading> = [100.0, 300.0, 200.0].iter().map(|&x| Reading { z: C::new(x, 0.0), limited: false }).collect();
        assert!((at(&freqs, &r, 1_500_000.0).unwrap().abs() - 200.0).abs() < 1e-9);
        assert!(at(&freqs, &r, 4_000_000.0).is_none());
        assert_eq!(peak(&freqs, &r).unwrap().0, 2_000_000);
    }

    fn parallel_rlc(f: u64, r: f64, l: f64, c: f64) -> C {
        let w = 2.0 * std::f64::consts::PI * f as f64;
        C::ONE / (C::new(1.0 / r, 0.0) + C::new(0.0, w * c - 1.0 / (w * l)))
    }

    fn model_readings(r: f64, l: f64, c: f64) -> (Vec<u64>, Vec<Reading>) {
        let freqs: Vec<u64> = (0..201).map(|i| 1_000_000 + i * 150_000).collect();
        let rs = freqs.iter().map(|&f| Reading { z: parallel_rlc(f, r, l, c), limited: false }).collect();
        (freqs, rs)
    }

    #[test]
    fn leakage_is_removed() {
        let z = C::new(1000.0, 60_000.0);
        let leak = C::new(0.0018, -0.0009);
        let s_true = s21_of(z);
        // the through link carries the same leakage as everything else
        let with = series_leak(&[s_true + leak], &[C::ONE + leak], &[leak]);
        assert!((with[0].z.im - 60_000.0).abs() / 60_000.0 < 0.01, "{:?}", with[0].z);
        assert!(!with[0].limited);
        // without the correction the answer is far off
        let without = series(&[s_true + leak], &[C::ONE + leak]);
        assert!((without[0].z.im - 60_000.0).abs() / 60_000.0 > 0.3);
    }

    #[test]
    fn spec_pass_and_fail_per_band() {
        // a choke resonant near 14 MHz: great there, poor at 160 and 10 m
        let (f, r) = model_readings(8000.0, 20e-6, 6.5e-12);
        let spec = Spec { bands: vec![5], min_ohm: 3000.0 }; // 20 m
        assert!(verdict(&f, &r, &spec).pass);
        let spec = Spec { bands: vec![5, 9], min_ohm: 3000.0 }; // 20 m and 10 m
        let v = verdict(&f, &r, &spec);
        assert!(!v.pass && v.bands[0].ok && !v.bands[1].ok);
        // a band outside the sweep cannot pass
        let spec = Spec { bands: vec![12], min_ohm: 10.0 }; // 2 m, sweep ends at 31 MHz
        assert!(!verdict(&f, &r, &spec).pass);
        assert!(!Spec { bands: vec![], min_ohm: 1.0 }.is_valid());
    }

    #[test]
    fn usable_stretch_is_found() {
        let (f, r) = model_readings(8000.0, 20e-6, 6.5e-12);
        let u = usable(&f, &r, 3000.0);
        assert_eq!(u.len(), 1);
        let f0 = 1.0 / (2.0 * std::f64::consts::PI * (20e-6f64 * 6.5e-12).sqrt());
        assert!(u[0].0 as f64 <= f0 && f0 <= u[0].1 as f64);
    }

    #[test]
    fn model_fit_recovers_the_parts() {
        let (f, r) = model_readings(6000.0, 27e-6, 2e-12);
        let m = fit(&f, &r).unwrap();
        assert!((m.r - 6000.0).abs() / 6000.0 < 0.03, "{m:?}");
        assert!((m.l - 27e-6).abs() / 27e-6 < 0.03 && (m.c - 2e-12).abs() / 2e-12 < 0.05, "{m:?}");
        assert!(m.rms_db < 0.3);
        // and predicts outside the measured range: a 150 MHz sweep point
        let z = parallel_rlc(100_000_000, 6000.0, 27e-6, 2e-12).abs();
        assert!((m.z(100e6).abs() - z).abs() / z < 0.05);
        assert!(!m.usable(2000.0, 0.5e6, 100e6).is_empty());
    }

    #[test]
    fn too_little_data_gives_no_model() {
        let (f, r) = model_readings(6000.0, 27e-6, 2e-12);
        assert!(fit(&f[..5], &r[..5]).is_none());
    }

    #[test]
    fn attenuation_grows_with_impedance() {
        assert!((attenuation_db(C::new(0.0, 0.0), 200.0)).abs() < 1e-9);
        // 5 kohm in a 200 ohm loop: |5200| / 200 = 26 -> 28.3 dB
        assert!((attenuation_db(C::new(5000.0, 0.0), 200.0) - 28.3).abs() < 0.1);
    }
}
