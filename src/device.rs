//! What each supported analyzer is, and how its serial console differs.
//!
//! All of these speak the same text console (`version`, `info`, `help`, `scan`, `data`...).
//! The differences are small, but they matter: how the scan mask is written, how many points
//! a sweep may have, and whether the prompt can be relied on.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// NanoVNA-H and look-alikes.
    NanoVnaH,
    /// NanoVNA-H4, also with DipStick firmware. The one this project is tested on.
    NanoVnaH4,
    /// NanoVNA-D, and anything else that reports a firmware version we do not recognise.
    NanoVnaD,
    /// SYSJOINT SV4401A (50 kHz - 4.4 GHz). Written from the manual, not tested on hardware.
    Sv4401a,
    /// SYSJOINT SV6301A. Same console as the SV4401A, per the vendor. Not tested.
    Sv6301a,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub model: Model,
    pub name: &'static str,
    /// `scan start stop points mask` exists (otherwise `sweep` + `frequencies` + `data`).
    pub scan_mask: bool,
    /// Write the mask as a decimal number (`6`) instead of `0b110`.
    pub decimal_mask: bool,
    pub min_points: usize,
    pub max_points: usize,
    /// Range the analyzer covers, in Hz. 0 = not known.
    pub min_hz: u64,
    pub max_hz: u64,
    /// Checked on real hardware by the author.
    pub tested: bool,
}

impl Profile {
    pub fn of(model: Model) -> Self {
        let base = Profile { model, name: "NanoVNA", scan_mask: true, decimal_mask: false, min_points: 2, max_points: 1024, min_hz: 0, max_hz: 0, tested: false };
        match model {
            Model::NanoVnaH => Profile { name: "NanoVNA-H", ..base },
            Model::NanoVnaH4 => Profile { name: "NanoVNA-H4", tested: true, min_hz: 50_000, max_hz: 1_500_000_000, ..base },
            Model::NanoVnaD => Profile { name: "NanoVNA (generic)", ..base },
            Model::Sv4401a => Profile { name: "SYSJOINT SV4401A", decimal_mask: true, min_points: 101, max_points: 1001, min_hz: 50_000, max_hz: 4_400_000_000, ..base },
            Model::Sv6301a => Profile { name: "SYSJOINT SV6301A", decimal_mask: true, min_points: 101, max_points: 1001, min_hz: 1_000_000, max_hz: 6_300_000_000, ..base },
        }
    }

    /// The mask argument for "frequency list only" and "S11 + S21 data only".
    pub fn masks(&self) -> (&'static str, &'static str) {
        if self.decimal_mask { ("1", "6") } else { ("0b001", "0b110") }
    }

    /// Number of points to ask the device for when `wanted` are needed.
    pub fn ask_points(&self, wanted: usize) -> usize {
        wanted.clamp(self.min_points, self.max_points)
    }
}

/// Pick the profile from what the device said. `version` and `info` are the reply lines.
pub fn detect(version: &str, info: &[String]) -> Profile {
    let all = format!("{version} {}", info.join(" ")).to_ascii_lowercase();
    // "NanoVNA-H 4", "NanoVNA-H4" and "NanoVNA H4" are the same board.
    let squeezed: String = all.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect();
    let model = if all.contains("sv4401") {
        Model::Sv4401a
    } else if all.contains("sv6301") {
        Model::Sv6301a
    } else if squeezed.contains("nanovnah4") || all.contains("-dt-") {
        Model::NanoVnaH4
    } else if all.contains("nanovna-h") {
        Model::NanoVnaH
    } else {
        Model::NanoVnaD
    };
    Profile::of(model)
}

/// Pick `want` of the `have` points, evenly, keeping the first and the last.
pub fn thin_indices(have: usize, want: usize) -> Vec<usize> {
    if want >= have || want < 2 {
        return (0..have).collect();
    }
    (0..want).map(|i| (i as f64 * (have - 1) as f64 / (want - 1) as f64).round() as usize).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Vec<String> {
        vec![s.to_string()]
    }

    #[test]
    fn recognises_the_models() {
        assert_eq!(detect("1.2.34-DT-1.17", &l("Board: NanoVNA-H4")).model, Model::NanoVnaH4);
        assert_eq!(detect("1.2.34", &l("Board: NanoVNA-H")).model, Model::NanoVnaH);
        // what the real H4 reports
        assert_eq!(detect("1.2.34", &l("Board: NanoVNA-H 4")).model, Model::NanoVnaH4);
        assert_eq!(detect("1.2.34", &l("Board: NanoVNA H4")).model, Model::NanoVnaH4);
        assert_eq!(detect("0.7.3", &l("SV4401A")).model, Model::Sv4401a);
        assert_eq!(detect("0.7.3", &l("SYSJOINT SV6301A")).model, Model::Sv6301a);
        assert_eq!(detect("1.2.1", &l("")).model, Model::NanoVnaD);
    }

    #[test]
    fn sv_uses_decimal_masks_and_101_points() {
        let p = Profile::of(Model::Sv4401a);
        assert_eq!(p.masks(), ("1", "6"));
        assert_eq!(p.ask_points(21), 101);
        assert_eq!(p.ask_points(4000), 1001);
        assert_eq!(Profile::of(Model::NanoVnaH4).masks(), ("0b001", "0b110"));
        assert_eq!(Profile::of(Model::NanoVnaH4).ask_points(21), 21);
        assert!(Profile::of(Model::NanoVnaH4).tested && !p.tested);
    }

    #[test]
    fn thinning_keeps_the_ends() {
        let ix = thin_indices(101, 21);
        assert_eq!((ix.len(), ix[0], ix[20]), (21, 0, 100));
        assert_eq!(ix[10], 50);
        assert_eq!(thin_indices(5, 5), vec![0, 1, 2, 3, 4]);
    }
}
