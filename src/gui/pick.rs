//! Band + mode + target frequency picker shared by Antenna Check and Tune Mode.
use super::i18n::{t, tf};
use super::{App, GREEN};
use eframe::egui::{self, RichText};
use nanovna::bands::{Mode, BANDS};

#[derive(Default)]
pub struct Change {
    pub band: bool,
    pub target: bool,
}

/// Choosing a band sets the sweep range (a little wider than the band, so the dip shows).
pub fn select_band(app: &mut App, i: usize) {
    let b = &BANDS[i];
    let w = (b.stop - b.start) * 0.25;
    app.spec.start_mhz = b.start - w;
    app.spec.stop_mhz = b.stop + w;
    app.spec.points = 101;
    app.antenna.band = Some(i);
    app.antenna.mode = None;
    app.antenna.target_mhz = b.center();
    app.live = true;
    app.reference = None;
    app.reference_name = None;
}

pub fn band_calibrated(app: &App, i: usize) -> bool {
    let b = &BANDS[i];
    let (a, z) = ((b.start * 1e6) as u64, (b.stop * 1e6) as u64);
    app.cals.iter().any(|c| c.covers(a, z))
}

pub fn bar(app: &mut App, ui: &mut egui::Ui) -> Change {
    let mut ch = Change::default();
    ui.horizontal_wrapped(|ui| {
        for (i, b) in BANDS.iter().enumerate() {
            let mut t = RichText::new(b.name).size(16.0);
            if band_calibrated(app, i) {
                t = t.color(GREEN);
            }
            if ui.add(egui::Button::new(t).selected(app.antenna.band == Some(i)).min_size(egui::vec2(56.0, 30.0))).clicked() {
                select_band(app, i);
                ch.band = true;
            }
        }
    });
    ui.small(t("Green band names are calibrated."));
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Where in the band:"));
        let band = app.antenna.band.map(|i| &BANDS[i]);
        let centre = ui.add_enabled(band.is_some(), egui::Button::new(t("Centre")).selected(app.antenna.band.is_some() && app.antenna.mode.is_none()));
        if centre.clicked() {
            if let Some(b) = band {
                app.antenna.mode = None;
                app.antenna.target_mhz = b.center();
                ch.target = true;
            }
        }
        for m in Mode::ALL {
            let seg = band.and_then(|b| b.segment(m));
            let mut r = ui.add_enabled(seg.is_some(), egui::Button::new(m.label()).selected(app.antenna.mode == Some(m)));
            if let Some((a, z)) = seg {
                r = r.on_hover_text(tf("{} part of the band: {} to {} MHz", vec![t(m.label()).to_string(), format!("{a:.3}"), format!("{z:.3}")]));
            }
            if r.clicked() {
                if let Some(b) = band {
                    app.antenna.mode = Some(m);
                    app.antenna.target_mhz = b.target(m).unwrap_or(b.center());
                    ch.target = true;
                }
            }
        }
        ui.separator();
        ui.label(t("Target"));
        if ui.add(egui::DragValue::new(&mut app.antenna.target_mhz).speed(0.01).range(0.05..=1500.0).suffix(" MHz")).changed() {
            app.antenna.mode = None;
            ch.target = true;
        }
    });
    ui.small(t("Mode buttons use a simplified IARU Region 1 band plan (Europe). Your national rules apply."));
    ch
}
