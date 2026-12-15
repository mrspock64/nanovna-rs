//! Filter measurement from S21: insertion loss, centre frequency, bandwidth and Q.
//!
//! The filter sits between the two ports. A "through" reference (the same fixture with a short
//! link instead of the filter) removes the loss of cables and adapters, so what is left is the
//! filter itself. Only the size of S21 is used, so the through may be measured over a wider
//! range and reused when zooming in: it is interpolated.
use crate::complex::C;

/// Below this the analyzer is mostly measuring its own noise and leakage between the ports.
pub const FLOOR_DB: f64 = -70.0;

/// Gain in dB of the filter alone at each point. `thru` is (frequencies, |S21|) of the through.
/// Points outside the through's range give `None`.
pub fn gain_db(freqs: &[u64], s21: &[C], thru: &(Vec<u64>, Vec<f64>)) -> Vec<Option<f64>> {
    freqs
        .iter()
        .zip(s21)
        .map(|(&f, s)| {
            let t = interp(&thru.0, &thru.1, f as f64)?;
            if t < 1e-6 {
                return None;
            }
            Some(20.0 * (s.abs() / t).max(1e-9).log10())
        })
        .collect()
}

fn interp(xs: &[u64], ys: &[f64], x: f64) -> Option<f64> {
    if xs.len() < 2 || x < xs[0] as f64 - 0.5 || x > *xs.last()? as f64 + 0.5 {
        return None;
    }
    let i = xs.partition_point(|&f| (f as f64) < x).clamp(1, xs.len() - 1);
    let (x0, x1) = (xs[i - 1] as f64, xs[i] as f64);
    let t = if x1 > x0 { ((x - x0) / (x1 - x0)).clamp(0.0, 1.0) } else { 0.0 };
    Some(ys[i - 1] * (1.0 - t) + ys[i] * t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bandpass,
    Lowpass,
    Highpass,
    /// A dip in an otherwise open response (trap, notch).
    Notch,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Bandpass => "Band-pass",
            Kind::Lowpass => "Low-pass",
            Kind::Highpass => "High-pass",
            Kind::Notch => "Notch / trap",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Summary {
    pub kind: Kind,
    /// Frequency of the best (bandpass), the deepest dip (notch).
    pub f0: u64,
    /// Level at `f0`, dB. For a band-pass this is minus the insertion loss.
    pub level_db: f64,
    /// Lower and upper edge where the level is 3 dB below the passband (None = outside the sweep).
    pub f_lo: Option<f64>,
    pub f_hi: Option<f64>,
    /// Width of the 3 dB passband (band-pass), or of the 3 dB notch.
    pub bw: Option<f64>,
    /// f0 / bandwidth.
    pub q: Option<f64>,
    /// Bandwidth at 20 dB below the peak divided by the 3 dB bandwidth (smaller is steeper).
    pub shape: Option<f64>,
    /// The peak was under the measurement floor: nothing reliable to report.
    pub buried: bool,
}

/// Interpolated frequency where the curve crosses `level`, walking from index `from` towards
/// `dir` (-1 down, +1 up). None when it never gets there.
fn crossing(freqs: &[u64], db: &[f64], from: usize, dir: i64, level: f64, above: bool) -> Option<f64> {
    let mut i = from as i64;
    loop {
        let j = i + dir;
        if j < 0 || j as usize >= db.len() {
            return None;
        }
        let (a, b) = (db[i as usize], db[j as usize]);
        let crossed = if above { a >= level && b < level } else { a <= level && b > level };
        if crossed {
            let t = (level - a) / (b - a);
            let (fa, fb) = (freqs[i as usize] as f64, freqs[j as usize] as f64);
            return Some(fa + (fb - fa) * t);
        }
        i = j;
    }
}

/// Describe the response. `db` has one level per frequency (gaps must be removed first).
pub fn summarize(freqs: &[u64], db: &[f64]) -> Option<Summary> {
    if freqs.len() < 5 || freqs.len() != db.len() {
        return None;
    }
    let n = db.len();
    let (imax, &max) = db.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
    let (imin, &min) = db.iter().enumerate().min_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
    let edge = (n / 20).max(1);
    let hi_end = imax < edge || imax >= n - edge;
    let kind = if max - min < 3.0 {
        // Nothing moves by 3 dB: report as a flat response with its numbers, called band-pass.
        Kind::Bandpass
    } else if !hi_end {
        Kind::Bandpass
    } else {
        // The maximum is at an end. If the deepest point is inside and both ends are high: notch.
        let ends_high = db[0].min(db[n - 1]) > max - 3.0;
        let inside = imin >= edge && imin < n - edge;
        if ends_high && inside {
            Kind::Notch
        } else if imax < edge {
            Kind::Lowpass
        } else {
            Kind::Highpass
        }
    };
    match kind {
        Kind::Bandpass => {
            let lvl = max - 3.0;
            let lo = crossing(freqs, db, imax, -1, lvl, true);
            let hi = crossing(freqs, db, imax, 1, lvl, true);
            let bw = lo.zip(hi).map(|(a, b)| b - a);
            let f0 = freqs[imax];
            let q = bw.filter(|b| *b > 0.0).map(|b| f0 as f64 / b);
            let l20 = max - 20.0;
            let shape = match (crossing(freqs, db, imax, -1, l20, true), crossing(freqs, db, imax, 1, l20, true), bw) {
                (Some(a), Some(b), Some(w)) if w > 0.0 => Some((b - a) / w),
                _ => None,
            };
            Some(Summary { kind, f0, level_db: max, f_lo: lo, f_hi: hi, bw, q, shape, buried: max < FLOOR_DB })
        }
        Kind::Lowpass | Kind::Highpass => {
            let lvl = max - 3.0;
            let (lo, hi) = if kind == Kind::Lowpass {
                (None, crossing(freqs, db, imax, 1, lvl, true))
            } else {
                (crossing(freqs, db, imax, -1, lvl, true), None)
            };
            Some(Summary { kind, f0: freqs[imax], level_db: max, f_lo: lo, f_hi: hi, bw: None, q: None, shape: None, buried: max < FLOOR_DB })
        }
        Kind::Notch => {
            let top = db[0].max(db[n - 1]);
            let lvl = top - 3.0;
            let lo = crossing(freqs, db, imin, -1, lvl, false);
            let hi = crossing(freqs, db, imin, 1, lvl, false);
            let bw = lo.zip(hi).map(|(a, b)| b - a);
            let f0 = freqs[imin];
            let q = bw.filter(|b| *b > 0.0).map(|b| f0 as f64 / b);
            Some(Summary { kind, f0, level_db: min, f_lo: lo, f_hi: hi, bw, q, shape: None, buried: false })
        }
    }
}

/// Level at `f_hz`, between the nearest points.
pub fn level_at(freqs: &[u64], db: &[f64], f_hz: f64) -> Option<f64> {
    interp(freqs, db, f_hz)
}

/// A good span for a second, zoomed-in sweep around a band-pass: about 4 times its 3 dB width,
/// or 1/5 of the old span when the width is not known.
pub fn zoom_range(s: &Summary, old: (u64, u64)) -> (u64, u64) {
    let c = s.f0 as f64;
    let w = s.bw.unwrap_or((old.1 - old.0) as f64 / 20.0).max(1000.0) * 2.5;
    (((c - w).max(10_000.0)).round() as u64, (c + w).round() as u64)
}

/// Quick sanity check of a filter's phase of S21 is not needed; only the size is used.
#[cfg(test)]
mod tests {
    use super::*;

    fn grid(a: u64, b: u64, n: usize) -> Vec<u64> {
        (0..n as u64).map(|i| a + (b - a) * i / (n as u64 - 1)).collect()
    }

    /// Single-tuned band-pass: |H| = 1/sqrt(1+(Q*(f/f0 - f0/f))^2), peak loss `il` dB.
    fn bandpass(freqs: &[u64], f0: f64, q: f64, il: f64) -> Vec<f64> {
        freqs
            .iter()
            .map(|&f| {
                let x = q * (f as f64 / f0 - f0 / f as f64);
                -il - 10.0 * (1.0 + x * x).log10()
            })
            .collect()
    }

    #[test]
    fn finds_centre_bandwidth_and_q() {
        let f = grid(3_000_000, 14_000_000, 1101);
        let db = bandpass(&f, 7_000_000.0, 14.0, 1.5);
        let s = summarize(&f, &db).unwrap();
        assert_eq!(s.kind, Kind::Bandpass);
        assert!((s.f0 as f64 - 7e6).abs() < 6_000.0);
        assert!((s.level_db + 1.5).abs() < 0.05);
        // 3 dB bandwidth of this response is f0/Q = 500 kHz
        assert!((s.bw.unwrap() - 500_000.0).abs() < 8_000.0, "{:?}", s.bw);
        assert!((s.q.unwrap() - 14.0).abs() < 0.3);
        assert!(s.shape.unwrap() > 5.0);
    }

    #[test]
    fn recognises_low_and_high_pass() {
        let f = grid(1_000_000, 60_000_000, 301);
        let lp: Vec<f64> = f.iter().map(|&x| -10.0 * (1.0 + (x as f64 / 30e6).powi(8)).log10()).collect();
        let s = summarize(&f, &lp).unwrap();
        assert_eq!(s.kind, Kind::Lowpass);
        assert!((s.f_hi.unwrap() - 30e6).abs() < 0.8e6, "{:?}", s.f_hi);
        let hp: Vec<f64> = f.iter().map(|&x| -10.0 * (1.0 + (10e6 / x as f64).powi(8)).log10()).collect();
        let s = summarize(&f, &hp).unwrap();
        assert_eq!(s.kind, Kind::Highpass);
        assert!((s.f_lo.unwrap() - 10e6).abs() < 0.5e6);
    }

    #[test]
    fn recognises_a_notch() {
        let f = grid(5_000_000, 9_000_000, 401);
        let db: Vec<f64> = f.iter().map(|&x| -0.5 - 40.0 / (1.0 + ((x as f64 - 7e6) / 60e3).powi(2))).collect();
        let s = summarize(&f, &db).unwrap();
        assert_eq!(s.kind, Kind::Notch);
        assert!((s.f0 as f64 - 7e6).abs() < 12_000.0);
        assert!(s.level_db < -35.0);
        assert!(s.bw.unwrap() > 0.0);
    }

    #[test]
    fn through_is_divided_out_and_interpolated() {
        // the through loses 1 dB everywhere (|S21| = 0.891), measured on a coarser grid
        let t = 10f64.powf(-1.0 / 20.0);
        let thru = (grid(1_000_000, 30_000_000, 21), vec![t; 21]);
        let f = grid(5_000_000, 6_000_000, 11);
        let s21 = vec![C::new(t * 0.5, 0.0); 11];
        for g in gain_db(&f, &s21, &thru) {
            assert!((g.unwrap() + 6.02).abs() < 0.01);
        }
        // outside the through's range there is no answer
        assert!(gain_db(&[40_000_000], &[C::ONE], &thru)[0].is_none());
    }

    #[test]
    fn zoom_keeps_the_peak_in_the_middle() {
        let f = grid(6_000_000, 8_000_000, 401);
        let s = summarize(&f, &bandpass(&f, 7e6, 14.0, 1.0)).unwrap();
        let (a, b) = zoom_range(&s, (6_000_000, 8_000_000));
        assert!(a < s.f0 && s.f0 < b && (b - a) < 3_000_000);
    }
}
