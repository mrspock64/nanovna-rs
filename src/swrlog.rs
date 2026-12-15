//! SWR over time: one reading at a chosen frequency every so often, kept in memory and
//! appended to a CSV file as it goes, so a long unattended log survives a crash.
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Seconds since the log started.
    pub t_s: f64,
    /// Wall-clock time, seconds since 1970 (for the CSV).
    pub unix: u64,
    /// SWR at the chosen frequency.
    pub swr: f64,
    /// Lowest SWR in the small sweep around it, and where it was: the resonance drifts.
    pub best_swr: f64,
    pub best_mhz: f64,
    pub calibrated: bool,
}

pub const CSV_HEADER: &str = "time_s,unix,swr_at_freq,best_swr,best_mhz,calibrated\n";

pub fn csv_line(s: &Sample) -> String {
    format!("{:.1},{},{:.3},{:.3},{:.4},{}\n", s.t_s, s.unix, s.swr.min(99.0), s.best_swr.min(99.0), s.best_mhz, s.calibrated as u8)
}

pub fn csv(samples: &[Sample]) -> String {
    let mut o = String::from(CSV_HEADER);
    for s in samples {
        let _ = write!(o, "{}", csv_line(s));
    }
    o
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub last: f64,
    /// Last minus first SWR.
    pub drift: f64,
    /// Resonance (best point) now minus at the start, MHz.
    pub shift_mhz: f64,
}

pub fn stats(s: &[Sample]) -> Option<Stats> {
    let (first, last) = (s.first()?, s.last()?);
    let v = || s.iter().map(|x| x.swr.min(99.0));
    Some(Stats {
        min: v().fold(f64::MAX, f64::min),
        max: v().fold(f64::MIN, f64::max),
        mean: v().sum::<f64>() / s.len() as f64,
        last: last.swr.min(99.0),
        drift: last.swr.min(99.0) - first.swr.min(99.0),
        shift_mhz: last.best_mhz - first.best_mhz,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smp(t: f64, swr: f64, mhz: f64) -> Sample {
        Sample { t_s: t, unix: 1_700_000_000 + t as u64, swr, best_swr: swr - 0.1, best_mhz: mhz, calibrated: true }
    }

    #[test]
    fn stats_and_drift() {
        let s = [smp(0.0, 1.2, 14.20), smp(60.0, 1.5, 14.18), smp(120.0, 1.8, 14.14)];
        let st = stats(&s).unwrap();
        assert!((st.min - 1.2).abs() < 1e-9 && (st.max - 1.8).abs() < 1e-9);
        assert!((st.mean - 1.5).abs() < 1e-9 && (st.drift - 0.6).abs() < 1e-9);
        assert!((st.shift_mhz + 0.06).abs() < 1e-9);
        assert!(stats(&[]).is_none());
    }

    #[test]
    fn csv_has_header_and_rows() {
        let c = csv(&[smp(0.0, 1.25, 14.2), smp(60.0, f64::INFINITY, 14.1)]);
        let lines: Vec<&str> = c.lines().collect();
        assert_eq!(lines[0], "time_s,unix,swr_at_freq,best_swr,best_mhz,calibrated");
        assert_eq!(lines[1], "0.0,1700000000,1.250,1.150,14.2000,1");
        assert!(lines[2].contains(",99.000,"));
    }
}
