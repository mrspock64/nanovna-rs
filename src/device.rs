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
    /// What the recognition rested on, for the person who wonders why it says what it says.
    pub evidence: Vec<String>,
}

/// What the operating system says about the USB device behind the serial port.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UsbInfo {
    pub vid: u16,
    pub pid: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
}

impl UsbInfo {
    /// ST's generic USB serial id, used by the NanoVNA-H, H4, D and many clones alike.
    pub fn is_st_cdc(&self) -> bool {
        (self.vid, self.pid) == (0x0483, 0x5740)
    }
}

/// Look up the USB identity of a serial port by name. None for simulators and unknown ports.
pub fn usb_info(port_name: &str) -> Option<UsbInfo> {
    serialport::available_ports().ok()?.into_iter().find(|p| p.port_name == port_name).and_then(|p| match p.port_type {
        serialport::SerialPortType::UsbPort(u) => Some(UsbInfo { vid: u.vid, pid: u.pid, manufacturer: u.manufacturer, product: u.product }),
        _ => None,
    })
}

impl Profile {
    pub fn of(model: Model) -> Self {
        let base = Profile { model, name: "NanoVNA", scan_mask: true, decimal_mask: false, min_points: 2, max_points: 1024, min_hz: 0, max_hz: 0, tested: false, evidence: Vec::new() };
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

/// Pick the profile from what the device said, which commands it has, and its USB identity.
/// `version` and `info` are the reply lines; `commands` is the word list from `help`.
pub fn detect(version: &str, info: &[String], commands: &[String], usb: Option<&UsbInfo>) -> Profile {
    let all = format!("{version} {}", info.join(" ")).to_ascii_lowercase();
    // "NanoVNA-H 4", "NanoVNA-H4" and "NanoVNA H4" are the same board.
    let squeezed: String = all.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect();
    let mut ev: Vec<String> = Vec::new();
    let model = if all.contains("sv4401") {
        ev.push("device text names the SV4401A".into());
        Model::Sv4401a
    } else if all.contains("sv6301") {
        ev.push("device text names the SV6301A".into());
        Model::Sv6301a
    } else if squeezed.contains("nanovnah4") || all.contains("-dt-") {
        ev.push("device text names the NanoVNA-H4 / DipStick".into());
        Model::NanoVnaH4
    } else if all.contains("nanovna-h") {
        ev.push("device text names the NanoVNA-H".into());
        Model::NanoVnaH
    } else {
        ev.push("no known board name: treated as a generic NanoVNA".into());
        Model::NanoVnaD
    };
    let has = |c: &str| commands.iter().any(|x| x == c);
    let mut p = Profile::of(model);
    // The command set has to fit the claim.
    let sv = matches!(model, Model::Sv4401a | Model::Sv6301a);
    let fits = if sv { has("data") && has("scan") && has("sn") } else { has("data") && (has("scan") || has("sweep")) };
    if commands.is_empty() {
        ev.push("command list not read".into());
    } else if fits {
        ev.push("command set fits".into());
    } else {
        ev.push("command set does NOT fit the model name".into());
        p.tested = false;
    }
    match usb {
        Some(u) => {
            ev.push(format!("USB {:04x}:{:04x}{}", u.vid, u.pid, u.product.as_deref().map(|s| format!(" \"{s}\"")).unwrap_or_default()));
            // Only the stock STM32 id is known to belong to the H / H4 / D family.
            if !sv && !u.is_st_cdc() {
                ev.push("USB id is not the usual one for a NanoVNA".into());
                p.tested = false;
            }
        }
        None => ev.push("USB identity not known (simulator or unreadable)".into()),
    }
    p.evidence = ev;
    p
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
        assert_eq!(detect("1.2.34-DT-1.17", &l("Board: NanoVNA-H4"), &[], None).model, Model::NanoVnaH4);
        assert_eq!(detect("1.2.34", &l("Board: NanoVNA-H"), &[], None).model, Model::NanoVnaH);
        // what the real H4 reports
        assert_eq!(detect("1.2.34", &l("Board: NanoVNA-H 4"), &[], None).model, Model::NanoVnaH4);
        assert_eq!(detect("1.2.34", &l("Board: NanoVNA H4"), &[], None).model, Model::NanoVnaH4);
        assert_eq!(detect("0.7.3", &l("SV4401A"), &[], None).model, Model::Sv4401a);
        assert_eq!(detect("0.7.3", &l("SYSJOINT SV6301A"), &[], None).model, Model::Sv6301a);
        assert_eq!(detect("1.2.1", &l(""), &[], None).model, Model::NanoVnaD);
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_h4_is_only_trusted_when_text_commands_and_usb_agree() {
        let cmds = words("help version info scan sweep data frequencies resume pause");
        let st = UsbInfo { vid: 0x0483, pid: 0x5740, ..Default::default() };
        let p = detect("1.2.34", &l("Board: NanoVNA-H 4"), &cmds, Some(&st));
        assert!(p.model == Model::NanoVnaH4 && p.tested, "{:?}", p.evidence);
        // some other USB chip claiming to be an H4
        let other = UsbInfo { vid: 0x1234, pid: 0x0001, ..Default::default() };
        let p = detect("1.2.34", &l("Board: NanoVNA-H 4"), &cmds, Some(&other));
        assert!(!p.tested);
        // commands that do not fit
        let p = detect("1.2.34", &l("Board: NanoVNA-H 4"), &words("help version"), Some(&st));
        assert!(!p.tested);
        // the simulator has no USB identity, and does not count as a failure
        assert!(detect("1.2.34", &l("Board: NanoVNA-H 4"), &cmds, None).tested);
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
