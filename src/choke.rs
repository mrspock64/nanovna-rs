//! Common-mode choke / balun / ferrite measurement from S21.
//!
//! The choke sits in series between the two ports (see the fixture text in the GUI). With a
//! "through" reference (the same fixture with the choke replaced by a short link) the
//! normalised S21 gives the series impedance: S21 = 2·Z0 / (2·Z0 + Z), so
//! Z = 2·Z0·(1/S21 − 1).
//!
//! A series measurement is best for high impedances, which is what a good choke has. It runs
//! out where S21 sinks into the noise and leakage between the ports.
use crate::complex::C;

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
    s21.iter()
        .zip(thru)
        .map(|(&s, &t)| {
            if t.abs() < 1e-6 {
                return Reading { z: C::new(1e9, 0.0), limited: true };
            }
            let n = s / t;
            let limited = n.abs() < FLOOR;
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
}
