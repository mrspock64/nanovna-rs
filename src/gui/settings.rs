//! Remembers your choices between runs (band, target, sweep range, language, beep…) in
//! ~/.config/nanovna-rs/settings.json.
use super::{diagram::Dut, swrlog, App};
use nanovna::bands::Mode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Default, PartialEq, Clone)]
#[serde(default)]
pub struct Settings {
    pub lang: String,
    pub beep: bool,
    pub band: Option<usize>,
    pub mode: Option<String>,
    pub target_mhz: f64,
    pub start_mhz: f64,
    pub stop_mhz: f64,
    pub points: usize,
    pub choke_start: f64,
    pub choke_stop: f64,
    pub choke_coax: bool,
    pub antenna_name: String,
    pub log_mhz: f64,
    pub log_interval: u64,
    pub filter_start: f64,
    pub filter_stop: f64,
}

fn path() -> PathBuf {
    nanovna::store::base().join("settings.json")
}

pub fn snapshot(app: &App) -> Settings {
    Settings {
        lang: super::i18n::code().into(),
        beep: app.tune.beep,
        band: app.antenna.band,
        mode: app.antenna.mode.map(|m| m.label().to_string()),
        target_mhz: app.antenna.target_mhz,
        start_mhz: app.spec.start_mhz,
        stop_mhz: app.spec.stop_mhz,
        points: app.spec.points,
        choke_start: app.choke.start_mhz,
        choke_stop: app.choke.stop_mhz,
        choke_coax: app.choke.kind == Dut::CoaxChoke,
        antenna_name: app.antenna.antenna_name.clone(),
        log_mhz: app.swrlog.freq_mhz,
        log_interval: app.swrlog.interval_s,
        filter_start: app.filter.start_mhz,
        filter_stop: app.filter.stop_mhz,
    }
}

/// Apply saved settings, ignoring anything that looks wrong.
pub fn restore(app: &mut App) {
    let Ok(text) = std::fs::read_to_string(path()) else { return };
    let Ok(s) = serde_json::from_str::<Settings>(&text) else { return };
    super::i18n::set_code(&s.lang);
    app.tune.beep = s.beep;
    if s.band.is_some_and(|i| i < nanovna::bands::BANDS.len()) {
        app.antenna.band = s.band;
    }
    app.antenna.mode = s.mode.and_then(|l| Mode::ALL.into_iter().find(|m| m.label() == l));
    if s.target_mhz > 0.0 && s.start_mhz > 0.0 && s.stop_mhz > s.start_mhz && (2..=401).contains(&s.points) {
        app.antenna.target_mhz = s.target_mhz;
        app.spec.start_mhz = s.start_mhz;
        app.spec.stop_mhz = s.stop_mhz;
        app.spec.points = s.points;
    }
    if s.choke_start > 0.0 && s.choke_stop > s.choke_start {
        app.choke.start_mhz = s.choke_start;
        app.choke.stop_mhz = s.choke_stop;
    }
    app.antenna.antenna_name = s.antenna_name;
    if s.log_mhz > 0.0 && swrlog::INTERVALS.iter().any(|(i, _)| *i == s.log_interval) {
        app.swrlog.freq_mhz = s.log_mhz;
        app.swrlog.interval_s = s.log_interval;
    }
    if s.filter_start > 0.0 && s.filter_stop > s.filter_start {
        app.filter.start_mhz = s.filter_start;
        app.filter.stop_mhz = s.filter_stop;
    }
    if s.choke_coax {
        app.choke.kind = Dut::CoaxChoke;
    }
}

/// Write the settings if they changed since last time.
pub fn save_if_changed(app: &mut App) {
    let now = snapshot(app);
    if now != app.saved_settings {
        if let Ok(text) = serde_json::to_string_pretty(&now) {
            let _ = std::fs::create_dir_all(nanovna::store::base());
            let _ = std::fs::write(path(), text);
        }
        app.saved_settings = now;
    }
}
