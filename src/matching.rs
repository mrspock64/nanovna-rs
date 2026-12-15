//! L-network matching: which two parts bring a measured antenna impedance to 50 ohm.
//!
//! The network has one series part and one shunt part. Two layouts exist, and each can give two
//! answers (a low-pass one and a high-pass one):
//!  - A: series part on the radio side, shunt part across the antenna. Works when the antenna's
//!    parallel resistance is at least Z0 (the usual "resistance above 50 ohm" case).
//!  - B: shunt part on the radio side, series part next to the antenna. Works when the antenna's
//!    series resistance is at most Z0.
use crate::complex::C;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// Henry
    L(f64),
    /// Farad
    C(f64),
}

impl Part {
    /// Reactance at `f` Hz.
    pub fn reactance(self, f: f64) -> f64 {
        let w = 2.0 * PI * f;
        match self {
            Part::L(l) => w * l,
            Part::C(c) => -1.0 / (w * c),
        }
    }
    pub fn value(self) -> f64 {
        match self {
            Part::L(v) | Part::C(v) => v,
        }
    }
    pub fn is_coil(self) -> bool {
        matches!(self, Part::L(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Series part toward the radio, shunt part across the antenna.
    ShuntAtAntenna,
    /// Shunt part toward the radio, series part next to the antenna.
    SeriesAtAntenna,
}

#[derive(Clone, Copy, Debug)]
pub struct Solution {
    pub layout: Layout,
    /// None = no part needed on that leg (a plain wire).
    pub series: Option<Part>,
    pub shunt: Option<Part>,
}

impl Solution {
    /// Low-pass when the series part is a coil and the shunt part a capacitor: also helps to
    /// keep harmonics down. The reverse passes high frequencies.
    pub fn lowpass(&self) -> Option<bool> {
        match (self.series, self.shunt) {
            (Some(s), Some(h)) => match (s.is_coil(), h.is_coil()) {
                (true, false) => Some(true),
                (false, true) => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

fn series_part(x: f64, f: f64) -> Option<Part> {
    let w = 2.0 * PI * f;
    if x.abs() < 1e-3 {
        None
    } else if x > 0.0 {
        Some(Part::L(x / w))
    } else {
        Some(Part::C(-1.0 / (w * x)))
    }
}

/// Susceptance `b` (siemens) of a shunt part.
fn shunt_part(b: f64, f: f64) -> Option<Part> {
    let w = 2.0 * PI * f;
    if b.abs() < 1e-7 {
        None
    } else if b > 0.0 {
        Some(Part::C(b / w))
    } else {
        Some(Part::L(-1.0 / (w * b)))
    }
}

/// All ways to match the load `r + jx` to `z0` at `f` Hz.
pub fn solve(r: f64, x: f64, z0: f64, f: f64) -> Vec<Solution> {
    let mut out = Vec::new();
    if !(r > 0.0) || !(f > 0.0) {
        return out;
    }
    let d = r * r + x * x;
    let (g, bl) = (r / d, -x / d); // load admittance
    // A: shunt part across the antenna, series part toward the radio
    if g * z0 <= 1.0 + 1e-12 {
        let k = (g / z0 - g * g).max(0.0).sqrt();
        for sign in [1.0, -1.0] {
            let b_tot = sign * k;
            let b = b_tot - bl;
            let xz = -b_tot / (g * g + b_tot * b_tot);
            out.push(Solution { layout: Layout::ShuntAtAntenna, series: series_part(-xz, f), shunt: shunt_part(b, f) });
        }
    }
    // B: series part at the antenna, shunt part toward the radio
    if r <= z0 + 1e-12 {
        let xp = (r * (z0 - r)).max(0.0).sqrt();
        for sign in [1.0, -1.0] {
            let xx = sign * xp;
            out.push(Solution { layout: Layout::SeriesAtAntenna, series: series_part(xx - x, f), shunt: shunt_part(xx / (r * z0), f) });
        }
    }
    // drop a doubled "nothing needed" answer
    out.dedup_by(|a, b| a.series.is_none() && a.shunt.is_none() && b.series.is_none() && b.shunt.is_none());
    out
}

fn z_of(p: Option<Part>, f: f64) -> C {
    C::new(0.0, p.map(|p| p.reactance(f)).unwrap_or(0.0))
}

fn y_of(p: Option<Part>, f: f64) -> C {
    match p {
        // a part with reactance X has admittance 1/(jX) = -j/X
        Some(p) => C::new(0.0, -1.0 / p.reactance(f)),
        None => C::ZERO,
    }
}

/// The impedance the radio sees with the network in place. For checking.
pub fn input_impedance(s: &Solution, r: f64, x: f64, f: f64) -> C {
    let zl = C::new(r, x);
    match s.layout {
        Layout::ShuntAtAntenna => {
            let y = C::ONE / zl + y_of(s.shunt, f);
            z_of(s.series, f) + C::ONE / y
        }
        Layout::SeriesAtAntenna => {
            let z = zl + z_of(s.series, f);
            C::ONE / (C::ONE / z + y_of(s.shunt, f))
        }
    }
}

/// Rough loaded Q of the match: bigger means narrower and more sensitive to part tolerance.
pub fn q(r: f64, x: f64, z0: f64) -> f64 {
    let g = r / (r * r + x * x);
    let rp = 1.0 / g;
    let (hi, lo) = if rp > z0 { (rp, z0) } else { (z0, r.min(z0)) };
    (hi / lo - 1.0).max(0.0).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(r: f64, x: f64, f: f64) -> usize {
        let sols = solve(r, x, 50.0, f);
        for s in &sols {
            let z = input_impedance(s, r, x, f);
            assert!((z.re - 50.0).abs() < 1e-6 && z.im.abs() < 1e-6, "{r}+j{x}: {:?} gave {:?}", s, z);
        }
        sols.len()
    }

    #[test]
    fn every_answer_really_gives_fifty_ohm() {
        let f = 7.1e6;
        for (r, x) in [(20.0, 15.0), (12.0, -30.0), (100.0, -60.0), (200.0, 0.0), (400.0, 150.0), (35.0, 0.0), (45.0, 5.0), (8.0, 0.0), (900.0, -300.0)] {
            assert!(check(r, x, f) >= 2, "{r}+j{x}");
        }
    }

    #[test]
    fn low_resistance_uses_the_series_at_antenna_layout() {
        let s = solve(25.0, 0.0, 50.0, 14.2e6);
        assert!(s.iter().all(|s| s.layout == Layout::SeriesAtAntenna) && s.len() == 2);
        // classic: 25 ohm to 50 ohm needs |X| = sqrt(25*25) = 25 ohm in each part
        let w = 2.0 * PI * 14.2e6;
        let coil = s.iter().find(|s| s.series.is_some_and(|p| p.is_coil())).unwrap();
        assert!((coil.series.unwrap().value() * w - 25.0).abs() < 1e-6);
    }

    #[test]
    fn high_resistance_uses_shunt_at_antenna_and_lowpass_exists() {
        let s = solve(200.0, 0.0, 50.0, 7.1e6);
        assert!(s.iter().all(|s| s.layout == Layout::ShuntAtAntenna));
        assert!(s.iter().any(|s| s.lowpass() == Some(true)) && s.iter().any(|s| s.lowpass() == Some(false)));
    }

    #[test]
    fn an_already_matched_load_needs_nothing() {
        let s = solve(50.0, 0.0, 50.0, 7e6);
        assert!(s.iter().all(|s| s.series.is_none() && s.shunt.is_none()));
    }

    #[test]
    fn q_grows_with_the_mismatch() {
        assert!(q(10.0, 0.0, 50.0) > q(30.0, 0.0, 50.0));
        assert!((q(200.0, 0.0, 50.0) - 3f64.sqrt()).abs() < 1e-9);
    }
}
