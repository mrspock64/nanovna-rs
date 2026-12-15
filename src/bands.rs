//! Amateur bands with a simplified IARU Region 1 band plan (Europe, Africa), used to put the
//! target frequency in the middle of the part of the band where a mode is normally used.
//!
//! The segments are rounded and approximate. National rules and local practice apply. Bands
//! without a segment list simply have no mode buttons.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Cw,
    Digital,
    Ssb,
    Fm,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Cw, Mode::Digital, Mode::Ssb, Mode::Fm];
    pub fn label(self) -> &'static str {
        match self {
            Mode::Cw => "CW",
            Mode::Digital => "Digital",
            Mode::Ssb => "SSB",
            Mode::Fm => "FM",
        }
    }
}

pub struct Band {
    pub name: &'static str,
    pub start: f64,
    pub stop: f64,
    pub plan: &'static [(Mode, f64, f64)],
}

impl Band {
    pub fn center(&self) -> f64 {
        (self.start + self.stop) / 2.0
    }
    pub fn segment(&self, m: Mode) -> Option<(f64, f64)> {
        self.plan.iter().find(|(x, _, _)| *x == m).map(|&(_, a, b)| (a, b))
    }
    /// Middle of the mode's segment, in MHz.
    pub fn target(&self, m: Mode) -> Option<f64> {
        self.segment(m).map(|(a, b)| (a + b) / 2.0)
    }
}

use Mode::*;

pub const BANDS: &[Band] = &[
    Band { name: "160m", start: 1.810, stop: 2.000, plan: &[(Cw, 1.810, 1.838), (Digital, 1.838, 1.843), (Ssb, 1.843, 2.000)] },
    Band { name: "80m", start: 3.500, stop: 3.800, plan: &[(Cw, 3.500, 3.570), (Digital, 3.570, 3.600), (Ssb, 3.600, 3.800)] },
    Band { name: "60m", start: 5.3515, stop: 5.3665, plan: &[] },
    Band { name: "40m", start: 7.000, stop: 7.200, plan: &[(Cw, 7.000, 7.040), (Digital, 7.040, 7.060), (Ssb, 7.060, 7.200)] },
    Band { name: "30m", start: 10.100, stop: 10.150, plan: &[(Cw, 10.100, 10.130), (Digital, 10.130, 10.150)] },
    Band { name: "20m", start: 14.000, stop: 14.350, plan: &[(Cw, 14.000, 14.070), (Digital, 14.070, 14.099), (Ssb, 14.112, 14.350)] },
    Band { name: "17m", start: 18.068, stop: 18.168, plan: &[(Cw, 18.068, 18.095), (Digital, 18.095, 18.109), (Ssb, 18.111, 18.168)] },
    Band { name: "15m", start: 21.000, stop: 21.450, plan: &[(Cw, 21.000, 21.070), (Digital, 21.070, 21.110), (Ssb, 21.150, 21.450)] },
    Band { name: "12m", start: 24.890, stop: 24.990, plan: &[(Cw, 24.890, 24.915), (Digital, 24.915, 24.930), (Ssb, 24.930, 24.990)] },
    Band { name: "10m", start: 28.000, stop: 29.700, plan: &[(Cw, 28.000, 28.070), (Digital, 28.070, 28.190), (Ssb, 28.320, 29.000), (Fm, 29.510, 29.700)] },
    Band { name: "6m", start: 50.000, stop: 52.000, plan: &[(Cw, 50.000, 50.100), (Ssb, 50.100, 50.300), (Digital, 50.300, 50.400)] },
    Band { name: "4m", start: 70.000, stop: 70.500, plan: &[] },
    Band { name: "2m", start: 144.000, stop: 146.000, plan: &[(Cw, 144.000, 144.150), (Ssb, 144.150, 144.400), (Digital, 144.800, 144.990), (Fm, 145.200, 145.600)] },
    Band { name: "70cm", start: 430.000, stop: 440.000, plan: &[(Cw, 432.000, 432.100), (Ssb, 432.100, 432.400), (Fm, 433.400, 433.575)] },
    Band { name: "23cm", start: 1240.0, stop: 1300.0, plan: &[] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_are_sorted_and_segments_fit() {
        for w in BANDS.windows(2) {
            assert!(w[0].stop < w[1].start, "{} overlaps {}", w[0].name, w[1].name);
        }
        for b in BANDS {
            assert!(b.start < b.stop);
            for (m, a, z) in b.plan {
                assert!(a < z && *a >= b.start && *z <= b.stop, "{} {:?} outside band", b.name, m);
            }
        }
    }

    #[test]
    fn targets() {
        let b20 = BANDS.iter().find(|b| b.name == "20m").unwrap();
        assert!((b20.target(Mode::Cw).unwrap() - 14.035).abs() < 1e-9);
        assert!(b20.target(Mode::Fm).is_none());
        let b60 = BANDS.iter().find(|b| b.name == "60m").unwrap();
        assert!(b60.target(Mode::Cw).is_none());
    }
}
