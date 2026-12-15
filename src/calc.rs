//! Derived quantities from a reflection coefficient Γ (S11).
use crate::touchstone::num_like::C;

pub fn abs(g: C) -> f64 {
    g.re.hypot(g.im)
}

/// Impedance (R, X) in ohms for reflection coefficient `g` in a `z0` system.
pub fn impedance(g: C, z0: f64) -> (f64, f64) {
    let (nr, ni) = (1.0 + g.re, g.im);
    let (dr, di) = (1.0 - g.re, -g.im);
    let d = dr * dr + di * di;
    if d < 1e-18 {
        return (f64::INFINITY, f64::INFINITY);
    }
    (z0 * (nr * dr + ni * di) / d, z0 * (ni * dr - nr * di) / d)
}

pub fn return_loss_db(g: C) -> f64 {
    -20.0 * abs(g).max(1e-9).log10()
}

pub fn mag_db(s: C) -> f64 {
    20.0 * abs(s).max(1e-9).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_is_50_ohms() {
        let (r, x) = impedance(C { re: 0.0, im: 0.0 }, 50.0);
        assert!((r - 50.0).abs() < 1e-9 && x.abs() < 1e-9);
    }

    #[test]
    fn known_impedance() {
        // Z = 100 + j0 on 50 ohm -> Γ = 1/3
        let (r, x) = impedance(C { re: 1.0 / 3.0, im: 0.0 }, 50.0);
        assert!((r - 100.0).abs() < 1e-9 && x.abs() < 1e-9);
        // Z = 50 + j50 -> Γ = (z-1)/(z+1) with z = 1+j  => 0.2 + 0.4j
        let (r, x) = impedance(C { re: 0.2, im: 0.4 }, 50.0);
        assert!((r - 50.0).abs() < 1e-9 && (x - 50.0).abs() < 1e-9);
    }

    #[test]
    fn return_loss() {
        assert!((return_loss_db(C { re: 0.1, im: 0.0 }) - 20.0).abs() < 1e-9);
    }
}
