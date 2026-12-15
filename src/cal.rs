//! One-port OSL (open / short / load) calibration done on the PC.
//!
//! Error model: Γm = e00 + t·Γ / (1 − e11·Γ), with e00 = directivity, e11 = source match,
//! t = e01·e10 = reflection tracking. Rearranged it is linear in three unknowns:
//!     Γm = x0 + x1·Γ + x2·Γ·Γm     (x0 = e00, x1 = t − e00·e11, x2 = e11)
//! so three known standards give a 3x3 complex system per frequency. Correcting a reading:
//!     Γ = (Γm − x0) / (x1 + x2·Γm)
//!
//! This works on top of whatever the device already outputs: if the device has its own
//! calibration applied, the combination of the two is still a bilinear map, which OSL removes.
//! The one rule is that the device's own calibration must not change after this one is made.
use crate::complex::C;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Std {
    Open,
    Short,
    Load,
}

/// Ideal reflection coefficient of a standard. `open_c0_f` is the open's fringing capacitance
/// in farads (0 = ideal open).
pub fn ideal(std: Std, f_hz: f64, open_c0_f: f64) -> C {
    match std {
        Std::Short => C::new(-1.0, 0.0),
        Std::Load => C::ZERO,
        Std::Open => {
            // Γ = (1 − jωCZ0) / (1 + jωCZ0)
            let w = 2.0 * std::f64::consts::PI * f_hz * open_c0_f * 50.0;
            C::new(1.0, -w) / C::new(1.0, w)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cal {
    pub id: String,
    pub name: String,
    pub created_unix: u64,
    pub freqs: Vec<u64>,
    pub x0: Vec<C>,
    pub x1: Vec<C>,
    pub x2: Vec<C>,
    #[serde(default)]
    pub open_c0_f: f64,
    #[serde(default)]
    pub firmware: String,
}

fn solve3(mut a: [[C; 3]; 3], mut b: [C; 3]) -> Option<[C; 3]> {
    for col in 0..3 {
        let piv = (col..3).max_by(|&i, &j| a[i][col].abs().partial_cmp(&a[j][col].abs()).unwrap())?;
        if a[piv][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        for r in 0..3 {
            if r != col {
                let k = a[r][col] / a[col][col];
                for c in col..3 {
                    a[r][c] = a[r][c] - k * a[col][c];
                }
                b[r] = b[r] - k * b[col];
            }
        }
    }
    Some([b[0] / a[0][0], b[1] / a[1][1], b[2] / a[2][2]])
}

impl Cal {
    /// Build a calibration from the three measured standards (all on the same `freqs` grid).
    #[allow(clippy::too_many_arguments)]
    pub fn solve(id: &str, name: &str, freqs: &[u64], open: &[C], short: &[C], load: &[C], open_c0_f: f64, firmware: &str, created_unix: u64) -> Result<Cal> {
        let n = freqs.len();
        if n < 2 || open.len() != n || short.len() != n || load.len() != n {
            bail!("all three measurements must cover the same {n} frequencies");
        }
        let (mut x0, mut x1, mut x2) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let f = freqs[i] as f64;
            let rows = [(Std::Open, open[i]), (Std::Short, short[i]), (Std::Load, load[i])];
            let mut a = [[C::ZERO; 3]; 3];
            let mut b = [C::ZERO; 3];
            for (k, (s, m)) in rows.iter().enumerate() {
                let g = ideal(*s, f, open_c0_f);
                a[k] = [C::ONE, g, g * *m];
                b[k] = *m;
            }
            let Some(x) = solve3(a, b) else {
                bail!("standards are not distinct at {:.3} MHz (check that open, short and load are different pieces)", f / 1e6);
            };
            x0.push(x[0]);
            x1.push(x[1]);
            x2.push(x[2]);
        }
        Ok(Cal { id: id.into(), name: name.into(), created_unix, freqs: freqs.to_vec(), x0, x1, x2, open_c0_f, firmware: firmware.into() })
    }

    pub fn range(&self) -> (u64, u64) {
        (*self.freqs.first().unwrap_or(&0), *self.freqs.last().unwrap_or(&0))
    }

    /// True if every frequency in start..=stop lies inside the calibrated range.
    pub fn covers(&self, start: u64, stop: u64) -> bool {
        let (a, b) = self.range();
        !self.freqs.is_empty() && start >= a && stop <= b
    }

    fn terms_at(&self, f: u64) -> (C, C, C) {
        let i = self.freqs.partition_point(|&x| x <= f);
        if i == 0 {
            return (self.x0[0], self.x1[0], self.x2[0]);
        }
        if i >= self.freqs.len() {
            let k = self.freqs.len() - 1;
            return (self.x0[k], self.x1[k], self.x2[k]);
        }
        let (f0, f1) = (self.freqs[i - 1] as f64, self.freqs[i] as f64);
        let t = (f as f64 - f0) / (f1 - f0);
        let lerp = |v: &[C]| v[i - 1] + (v[i] - v[i - 1]).scale(t);
        (lerp(&self.x0), lerp(&self.x1), lerp(&self.x2))
    }

    /// Correct a measured S11 trace. Returns None if the sweep is not fully inside the range.
    pub fn correct(&self, freqs: &[u64], s11: &[C]) -> Option<Vec<C>> {
        let (&a, &b) = (freqs.first()?, freqs.last()?);
        if !self.covers(a, b) {
            return None;
        }
        Some(
            freqs
                .iter()
                .zip(s11)
                .map(|(&f, &m)| {
                    let (x0, x1, x2) = self.terms_at(f);
                    (m - x0) / (x1 + x2 * m)
                })
                .collect(),
        )
    }
}

fn mean_abs(v: &[C]) -> f64 {
    v.iter().map(|c| c.abs()).sum::<f64>() / v.len().max(1) as f64
}

fn mean(v: &[C]) -> C {
    let s = v.iter().fold(C::ZERO, |a, &b| a + b);
    s.scale(1.0 / v.len().max(1) as f64)
}

/// Sanity check of a freshly measured standard so a swapped piece is caught right away.
/// `earlier` holds the standards already measured in this calibration.
/// Returns a plain-language warning, or None if it looks right.
pub fn check_standard(std: Std, s11: &[C], earlier: &[(Std, &[C])]) -> Option<String> {
    let m = mean_abs(s11);
    match std {
        Std::Open | Std::Short => {
            let name = if std == Std::Open { "OPEN" } else { "SHORT" };
            if m < 0.8 {
                return Some(format!(
                    "That reflects only {:.0} % of the signal. An {name} should reflect almost everything. \
                     Is a LOAD or an antenna still connected? Is the connector tight?",
                    m * 100.0
                ));
            }
        }
        Std::Load => {
            if m > 0.35 {
                return Some(format!(
                    "That reflects {:.0} % of the signal, but a 50 Ω LOAD should absorb nearly all of it. \
                     Is this the LOAD and not the OPEN or SHORT? Is it screwed on firmly?",
                    m * 100.0
                ));
            }
        }
    }
    let mine = mean(s11);
    for (other, v) in earlier {
        let d = (mine - mean(v)).abs();
        if d < 0.5 && *other != std {
            let o = match other {
                Std::Open => "OPEN",
                Std::Short => "SHORT",
                Std::Load => "LOAD",
            };
            return Some(format!("This reading is almost identical to the {o} you measured earlier. Did you swap the piece?"));
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Excellent,
    Good,
    Fair,
    Poor,
}

/// Re-measure the load after calibrating: the corrected reading should be a near-perfect match.
/// Returns (worst return loss in dB across the band, grade).
pub fn verify_load(cal: &Cal, freqs: &[u64], load_s11: &[C]) -> Option<(f64, Grade)> {
    let c = cal.correct(freqs, load_s11)?;
    let worst = c.iter().map(|g| crate::calc::return_loss_db(*g)).fold(f64::INFINITY, f64::min);
    let grade = if worst >= 30.0 { Grade::Excellent } else if worst >= 22.0 { Grade::Good } else if worst >= 15.0 { Grade::Fair } else { Grade::Poor };
    Some((worst, grade))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic one-port with known error terms.
    fn dut(g: C, f: f64) -> C {
        let ph = C::new(0.0, -2.0 * std::f64::consts::PI * f * 1e-10).re; // keep it simple: slight tilt
        let e00 = C::new(0.05 + ph, 0.02);
        let t = C::new(0.9, -0.1);
        let e11 = C::new(0.1, -0.05);
        e00 + t * g / (C::ONE - e11 * g)
    }

    fn grid() -> Vec<u64> {
        (0..21).map(|i| 1_000_000 + i * 1_500_000).collect()
    }

    #[test]
    fn recovers_unknown_reflection() {
        let f = grid();
        let m = |s| f.iter().map(|&x| dut(ideal(s, x as f64, 0.0), x as f64)).collect::<Vec<_>>();
        let cal = Cal::solve("t", "t", &f, &m(Std::Open), &m(Std::Short), &m(Std::Load), 0.0, "", 0).unwrap();
        let truth = C::new(0.3, 0.2);
        let meas: Vec<C> = f.iter().map(|&x| dut(truth, x as f64)).collect();
        let fixed = cal.correct(&f, &meas).unwrap();
        for g in fixed {
            assert!((g - truth).abs() < 1e-9, "{g:?}");
        }
    }

    #[test]
    fn interpolates_between_points_and_rejects_outside() {
        let f = grid();
        let m = |s| f.iter().map(|&x| dut(ideal(s, x as f64, 0.0), x as f64)).collect::<Vec<_>>();
        let cal = Cal::solve("t", "t", &f, &m(Std::Open), &m(Std::Short), &m(Std::Load), 0.0, "", 0).unwrap();
        let mid = vec![1_750_001u64, 2_900_000];
        let truth = C::new(-0.2, 0.4);
        let meas: Vec<C> = mid.iter().map(|&x| dut(truth, x as f64)).collect();
        let fixed = cal.correct(&mid, &meas).unwrap();
        assert!(fixed.iter().all(|g| (*g - truth).abs() < 1e-6));
        assert!(cal.correct(&[500_000, 2_000_000], &[C::ZERO, C::ZERO]).is_none());
    }

    #[test]
    fn identical_standards_are_rejected() {
        let f = grid();
        let same = vec![C::new(1.0, 0.0); f.len()];
        assert!(Cal::solve("t", "t", &f, &same, &same, &same, 0.0, "", 0).is_err());
    }

    #[test]
    fn wrong_piece_is_caught() {
        let open = vec![C::new(0.98, 0.05); 10];
        let short = vec![C::new(-0.98, 0.0); 10];
        let load = vec![C::new(0.02, 0.01); 10];
        assert!(check_standard(Std::Open, &open, &[]).is_none());
        assert!(check_standard(Std::Open, &load, &[]).is_some());
        assert!(check_standard(Std::Short, &open, &[(Std::Open, &open)]).is_some());
        assert!(check_standard(Std::Short, &short, &[(Std::Open, &open)]).is_none());
        assert!(check_standard(Std::Load, &open, &[(Std::Open, &open), (Std::Short, &short)]).is_some());
        assert!(check_standard(Std::Load, &load, &[(Std::Open, &open), (Std::Short, &short)]).is_none());
    }

    #[test]
    fn verify_grades_a_good_load() {
        let f = grid();
        let m = |s| f.iter().map(|&x| dut(ideal(s, x as f64, 0.0), x as f64)).collect::<Vec<_>>();
        let cal = Cal::solve("t", "t", &f, &m(Std::Open), &m(Std::Short), &m(Std::Load), 0.0, "", 0).unwrap();
        let (db, grade) = verify_load(&cal, &f, &m(Std::Load)).unwrap();
        assert!(db > 100.0);
        assert_eq!(grade, Grade::Excellent);
    }
}
