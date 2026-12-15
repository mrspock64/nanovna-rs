//! Cable length and loss from an S11 sweep of a cable whose far end is open or shorted.
//!
//! Length: for such a cable S11 = ρ·e^(−j·4π·f·L/v). A coarse length from the time-domain
//! peak (see `tdr`) is refined by fitting the leftover phase against frequency, starting with
//! the low frequencies (where the phase cannot have wrapped yet) and widening step by step.
//! Loss: the round trip passes the cable twice, so one-way loss is half of the return loss.
use crate::complex::C;
use crate::tdr::{self, Event, Tdr, C0};

pub struct CableType {
    pub name: &'static str,
    pub vf: f64,
}

/// Typical velocity factors. Datasheets differ a little between makers.
pub const CABLES: &[CableType] = &[
    CableType { name: "RG-58 (solid PE)", vf: 0.66 },
    CableType { name: "RG-213 / RG-8", vf: 0.66 },
    CableType { name: "RG-174", vf: 0.66 },
    CableType { name: "RG-8X (foam)", vf: 0.78 },
    CableType { name: "RG-6 (foam)", vf: 0.80 },
    CableType { name: "LMR-240", vf: 0.84 },
    CableType { name: "LMR-400", vf: 0.85 },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarEnd {
    Open,
    Short,
}

#[derive(Clone, Copy, Debug)]
pub struct LengthFit {
    pub length_m: f64,
    pub far_end: FarEnd,
    /// How well the phase follows a straight line, in radians (smaller is better).
    pub rms_rad: f64,
}

pub fn fit_length(freqs: &[u64], s11: &[C], vf: f64, l0: f64, sigma0: f64) -> Option<LengthFit> {
    let v = C0 * vf;
    let fmax = *freqs.last()? as f64;
    let idx: Vec<usize> = (0..freqs.len()).filter(|&i| s11[i].abs() > 0.03).collect();
    if idx.len() < 8 {
        return None;
    }
    let mut l = l0.max(0.0);
    let mut sigma = sigma0.max(1e-4);
    let (mut far, mut rms) = (FarEnd::Open, 0.0);
    let mut full = 0;
    for _ in 0..60 {
        let flim = (v / (12.0 * sigma)).min(fmax);
        let mut sel: Vec<usize> = idx.iter().copied().filter(|&i| freqs[i] as f64 <= flim).collect();
        if sel.len() < 6 {
            sel = idx.iter().copied().take(6).collect();
        }
        let rot = |i: usize| {
            let ph = 4.0 * std::f64::consts::PI * freqs[i] as f64 * l / v;
            s11[i] * C::new(ph.cos(), ph.sin())
        };
        let sign: f64 = sel.iter().map(|&i| rot(i).re).sum();
        far = if sign >= 0.0 { FarEnd::Open } else { FarEnd::Short };
        let k = if far == FarEnd::Open { 1.0 } else { -1.0 };
        let pts: Vec<(f64, f64)> = sel.iter().map(|&i| {
            let r = rot(i).scale(k);
            (freqs[i] as f64 / 1e6, r.im.atan2(r.re))
        }).collect();
        let n = pts.len() as f64;
        let (sx, sy) = (pts.iter().map(|p| p.0).sum::<f64>(), pts.iter().map(|p| p.1).sum::<f64>());
        let (sxx, sxy) = (pts.iter().map(|p| p.0 * p.0).sum::<f64>(), pts.iter().map(|p| p.0 * p.1).sum::<f64>());
        let den = n * sxx - sx * sx;
        if den.abs() < 1e-12 {
            return None;
        }
        let b = (n * sxy - sx * sy) / den; // rad per MHz
        let a = (sy - b * sx) / n;
        rms = (pts.iter().map(|p| (p.1 - a - b * p.0).powi(2)).sum::<f64>() / n).sqrt();
        l = (l - b * 1e-6 * v / (4.0 * std::f64::consts::PI)).max(0.0);
        if flim >= fmax {
            full += 1;
            if full >= 3 {
                break;
            }
        } else {
            sigma /= 3.0;
        }
    }
    Some(LengthFit { length_m: l, far_end: far, rms_rad: rms })
}

/// One-way loss of the cable in dB: a·√f + b·f with f in MHz (skin effect and dielectric).
#[derive(Clone, Copy, Debug)]
pub struct LossFit {
    pub a: f64,
    pub b: f64,
}

impl LossFit {
    pub fn at_mhz(&self, f: f64) -> f64 {
        self.a * f.sqrt() + self.b * f
    }
}

pub fn fit_loss(points: &[(u64, C)]) -> Option<LossFit> {
    // y = c + a*sqrt(f) + b*f. The constant c is the far end not reflecting everything
    // (or a fault on the way); it is not cable loss, so it is fitted and then dropped.
    let d: Vec<(f64, f64)> = points
        .iter()
        .filter(|(_, g)| g.abs() > 0.01 && g.abs() < 1.2)
        .map(|(f, g)| (*f as f64 / 1e6, -20.0 * g.abs().log10() / 2.0))
        .collect();
    if d.len() < 8 {
        return None;
    }
    let mut m = [[0.0f64; 4]; 3];
    for &(f, y) in &d {
        let x = [1.0, f.sqrt(), f];
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] += x[r] * x[c];
            }
            m[r][3] += x[r] * y;
        }
    }
    for col in 0..3 {
        let piv = (col..3).max_by(|&a, &b| m[a][col].abs().partial_cmp(&m[b][col].abs()).unwrap())?;
        if m[piv][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, piv);
        for r in 0..3 {
            if r != col {
                let k = m[r][col] / m[col][col];
                for c in col..4 {
                    m[r][c] -= k * m[col][c];
                }
            }
        }
    }
    let (mut a, mut b) = (m[1][3] / m[1][1], m[2][3] / m[2][2]);
    // Loss cannot be negative; if the fit says so, refit that term alone.
    if b < 0.0 {
        b = 0.0;
        a = d.iter().map(|p| p.1 * p.0.sqrt()).sum::<f64>() / d.iter().map(|p| p.0).sum::<f64>();
    }
    if a < 0.0 {
        a = 0.0;
        b = d.iter().map(|p| p.1 * p.0).sum::<f64>() / d.iter().map(|p| p.0 * p.0).sum::<f64>();
    }
    Some(LossFit { a, b })
}

/// Everything the Cable Check screen shows, from one TDR-style sweep.
pub struct Analysis {
    pub tdr: Tdr,
    pub events: Vec<Event>,
    /// The strongest reflection, normally the far end of the cable.
    pub end: Option<Event>,
    pub fit: Option<LengthFit>,
    pub loss: Option<LossFit>,
    /// Length from the time-domain peak alone, with its uncertainty.
    pub coarse_m: Option<f64>,
}

pub fn analyze(freqs: &[u64], s11: &[C], vf: f64) -> anyhow::Result<Analysis> {
    let t = tdr::compute(freqs, s11, vf)?;
    let events = tdr::events(&t, 0.05);
    let end = tdr::strongest(&events);
    let fit = end.and_then(|e| fit_length(freqs, s11, vf, e.dist_m, t.resolution_m));
    let loss = match (&fit, end) {
        // Loss can only be read when almost everything comes back from the far end.
        (Some(_), Some(e)) if e.rho.abs() > 0.3 => fit_loss(&freqs.iter().copied().zip(s11.iter().copied()).collect::<Vec<_>>()),
        _ => None,
    };
    Ok(Analysis { coarse_m: end.map(|e| e.dist_m), tdr: t, events, end, fit, loss })
}

/// Velocity factor from a cable of known real length, given the length measured with `vf_assumed`.
pub fn vf_from_length(vf_assumed: f64, measured_m: f64, real_m: f64) -> f64 {
    vf_assumed * real_m / measured_m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tdr::{self, TdrSpec};

    fn coarse(freqs: &[u64], s: &[C], vf: f64) -> (f64, f64) {
        let t = tdr::compute(freqs, s, vf).unwrap();
        let e = tdr::strongest(&tdr::events(&t, 0.05)).expect("an end reflection");
        (e.dist_m, t.resolution_m)
    }

    #[test]
    fn long_open_cable_to_the_millimetre() {
        let vf = 0.66;
        let spec = TdrSpec { df_hz: 500_000, points: 201 };
        let (f, s) = tdr::synth(spec, vf, &[(37.123, 1.0)]);
        let (l0, res) = coarse(&f, &s, vf);
        let fit = fit_length(&f, &s, vf, l0, res).unwrap();
        assert!((fit.length_m - 37.123).abs() < 0.002, "{}", fit.length_m);
        assert_eq!(fit.far_end, FarEnd::Open);
        assert!(fit.rms_rad < 0.01);
    }

    #[test]
    fn short_cable_with_shorted_end() {
        let vf = 0.66;
        let spec = tdr::spec_for_range(0.5, vf);
        let (f, s) = tdr::synth(spec, vf, &[(0.43, -1.0)]);
        let (l0, res) = coarse(&f, &s, vf);
        let fit = fit_length(&f, &s, vf, l0, res).unwrap();
        assert!((fit.length_m - 0.43).abs() < 0.002, "{}", fit.length_m);
        assert_eq!(fit.far_end, FarEnd::Short);
    }

    #[test]
    fn coarse_guess_a_metre_off_still_converges() {
        let vf = 0.78;
        let spec = TdrSpec { df_hz: 500_000, points: 201 };
        let (f, s) = tdr::synth(spec, vf, &[(12.0, 0.9)]);
        let fit = fit_length(&f, &s, vf, 12.9, 1.0).unwrap();
        assert!((fit.length_m - 12.0).abs() < 0.002, "{}", fit.length_m);
    }

    #[test]
    fn loss_fit_recovers_the_cable() {
        let (a, b) = (0.05, 0.0004);
        let loss = |f_mhz: f64| a * f_mhz.sqrt() + b * f_mhz;
        let pts: Vec<(u64, C)> = (1..=200u64)
            .map(|k| {
                let f = k * 5_000_000;
                let g = 10f64.powf(-2.0 * loss(f as f64 / 1e6) / 20.0);
                (f, C::new(g, 0.0))
            })
            .collect();
        let fit = fit_loss(&pts).unwrap();
        assert!((fit.at_mhz(144.0) - loss(144.0)).abs() < 0.02, "{}", fit.at_mhz(144.0));
        assert!((fit.at_mhz(432.0) - loss(432.0)).abs() < 0.05);
    }

    #[test]
    fn loss_ignores_an_imperfect_far_end() {
        let (a, b) = (0.05, 0.0004);
        let loss = |f_mhz: f64| a * f_mhz.sqrt() + b * f_mhz;
        let pts: Vec<(u64, C)> = (1..=200u64)
            .map(|k| {
                let f = k * 5_000_000;
                let g = 0.85 * 10f64.powf(-2.0 * loss(f as f64 / 1e6) / 20.0);
                (f, C::new(g, 0.0))
            })
            .collect();
        let fit = fit_loss(&pts).unwrap();
        assert!((fit.at_mhz(144.0) - loss(144.0)).abs() < 0.03, "{} vs {}", fit.at_mhz(144.0), loss(144.0));
    }

    #[test]
    fn velocity_factor_from_known_length() {
        // Measured 15.0 m assuming 0.66, but the cable is really 16.5 m long
        assert!((vf_from_length(0.66, 15.0, 16.5) - 0.726).abs() < 1e-9);
    }
}
