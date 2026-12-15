//! Measuring loose coils and capacitors: inductance or capacitance, Q, and where they resonate.
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Henry
    Inductor(f64),
    /// Farad
    Capacitor(f64),
    /// Mostly resistive: no usable L or C at this frequency.
    Resistive,
}

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub f_hz: f64,
    pub r: f64,
    pub x: f64,
    pub kind: Kind,
    /// |X| / R. For a capacitor this is the 1/(loss tangent).
    pub q: f64,
}

/// Interpret the impedance `r + jx` of a part at `f_hz` as a series L or C with a series loss.
pub fn reading(f_hz: f64, r: f64, x: f64) -> Reading {
    let w = 2.0 * PI * f_hz;
    let q = if r.abs() > 1e-9 { x.abs() / r.abs() } else { f64::INFINITY };
    let kind = if x.abs() < 0.2 * r.abs() || x.abs() < 0.05 {
        Kind::Resistive
    } else if x > 0.0 {
        Kind::Inductor(x / w)
    } else {
        Kind::Capacitor(-1.0 / (w * x))
    };
    Reading { f_hz, r, x, kind, q }
}

/// Frequencies where the reactance crosses zero (series resonance when going from capacitive
/// to inductive, parallel/self-resonance the other way is not a zero crossing but a pole).
/// Returns (frequency in Hz, true if it goes from negative to positive).
pub fn zero_crossings(freqs: &[u64], x: &[f64]) -> Vec<(f64, bool)> {
    let mut v = Vec::new();
    for i in 1..freqs.len().min(x.len()) {
        let (a, b) = (x[i - 1], x[i]);
        // a pole (parallel resonance) jumps by a lot between points: do not call that a crossing
        if a.signum() != b.signum() && (b - a).abs() < 4.0 * a.abs().max(b.abs()) && a.abs().max(b.abs()) < 5000.0 {
            let t = a / (a - b);
            v.push((freqs[i - 1] as f64 + (freqs[i] as f64 - freqs[i - 1] as f64) * t, a < 0.0));
        }
    }
    v
}

/// The first sign change from inductive to capacitive: the self-resonance of a coil, seen as
/// the reactance jumping from large positive to large negative.
pub fn self_resonance(freqs: &[u64], x: &[f64]) -> Option<f64> {
    for i in 1..freqs.len().min(x.len()) {
        if x[i - 1] > 0.0 && x[i] < 0.0 && x[i - 1] - x[i] > 100.0 {
            let t = x[i - 1] / (x[i - 1] - x[i]);
            return Some(freqs[i - 1] as f64 + (freqs[i] as f64 - freqs[i - 1] as f64) * t);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coil_and_capacitor_values() {
        // 10 uH at 7 MHz: X = 2*pi*7e6*10e-6 = 439.8 ohm
        let r = reading(7e6, 2.0, 2.0 * PI * 7e6 * 10e-6);
        match r.kind {
            Kind::Inductor(l) => assert!((l - 10e-6).abs() < 1e-9),
            k => panic!("{k:?}"),
        }
        assert!((r.q - 219.9).abs() < 0.5);
        // 100 pF at 14 MHz: X = -1/(2*pi*14e6*100e-12) = -113.7 ohm
        let c = reading(14e6, 1.0, -1.0 / (2.0 * PI * 14e6 * 100e-12));
        match c.kind {
            Kind::Capacitor(v) => assert!((v - 100e-12).abs() < 1e-15),
            k => panic!("{k:?}"),
        }
        assert_eq!(reading(10e6, 50.0, 3.0).kind, Kind::Resistive);
    }

    #[test]
    fn finds_the_series_resonance_of_a_trap() {
        // series LC, 10 uH and 25.3 pF resonate near 10 MHz
        let freqs: Vec<u64> = (0..101).map(|i| 5_000_000 + i * 100_000).collect();
        let x: Vec<f64> = freqs.iter().map(|&f| { let w = 2.0 * PI * f as f64; w * 10e-6 - 1.0 / (w * 25.33e-12) }).collect();
        let z = zero_crossings(&freqs, &x);
        assert_eq!(z.len(), 1);
        assert!((z[0].0 - 10e6).abs() < 20e3 && z[0].1);
    }

    #[test]
    fn finds_the_self_resonance_of_a_coil() {
        // a coil: 5 uH with 8 pF across it resonates at 25.2 MHz. X = wL / (1 - w^2 L C)
        let freqs: Vec<u64> = (0..201).map(|i| 5_000_000 + i * 200_000).collect();
        let x: Vec<f64> = freqs.iter().map(|&f| { let w = 2.0 * PI * f as f64; w * 5e-6 / (1.0 - w * w * 5e-6 * 8e-12) }).collect();
        let f = self_resonance(&freqs, &x).unwrap();
        assert!((f - 25.2e6).abs() < 0.4e6, "{f}");
    }
}
