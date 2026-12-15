//! Multi-band Scan: sweep every band and show which ones the antenna works on.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::{pick, App, Tab, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use nanovna::bands::BANDS;
use nanovna::vna::swr;
use nanovna::Sweep;

const POINTS: usize = 41;
const TAG0: u64 = 1000;

#[derive(Clone)]
pub struct BandResult {
    pub freqs: Vec<u64>,
    pub swrs: Vec<f64>,
    pub calibrated: bool,
}

impl BandResult {
    fn best(&self) -> (f64, u64) {
        self.swrs.iter().zip(&self.freqs).map(|(&s, &f)| (s, f)).fold((f64::INFINITY, 0), |a, b| if b.0 < a.0 { b } else { a })
    }
}

#[derive(Default)]
pub struct State {
    pub results: Vec<Option<BandResult>>,
    pub running: bool,
    pub done: usize,
}

pub fn start(app: &mut App) {
    if !app.connected() {
        return;
    }
    app.send(Cmd::Cancel);
    app.scan.results = vec![None; BANDS.len()];
    app.scan.running = true;
    app.scan.done = 0;
    for (i, b) in BANDS.iter().enumerate() {
        app.send(Cmd::Once { start: (b.start * 1e6).round() as u64, stop: (b.stop * 1e6).round() as u64, points: POINTS, avg: 1, tag: TAG0 + i as u64 });
    }
}

pub fn on_band(app: &mut App, tag: u64, d: Sweep) {
    let Some(i) = tag.checked_sub(TAG0).map(|x| x as usize).filter(|&i| i < BANDS.len()) else { return };
    if app.scan.results.len() != BANDS.len() {
        return;
    }
    let (c, name) = app.corrected(&d);
    app.scan.results[i] = Some(BandResult { swrs: c.s11.iter().map(|g| swr(*g)).collect(), freqs: c.freqs, calibrated: name.is_some() });
    app.scan.done += 1;
    if app.scan.done >= BANDS.len() {
        app.scan.running = false;
    }
}

fn colour(s: f64) -> Color32 {
    if s <= 1.5 { GREEN } else if s <= 2.0 { Color32::from_rgb(170, 210, 90) } else if s <= 3.0 { AMBER } else { RED }
}

fn spark(ui: &mut egui::Ui, r: &BandResult) {
    let (resp, p) = ui.allocate_painter(egui::vec2(190.0, 26.0), egui::Sense::hover());
    let rect = resp.rect;
    p.rect_filled(rect, 3.0, Color32::from_gray(28));
    let y = |s: f64| rect.bottom() - 3.0 - (s.clamp(1.0, 3.0).ln() / 3f64.ln()) as f32 * (rect.height() - 6.0);
    p.line_segment([Pos2::new(rect.left(), y(2.0)), Pos2::new(rect.right(), y(2.0))], Stroke::new(1.0, Color32::from_gray(80)));
    let n = r.swrs.len().max(2) - 1;
    let pts: Vec<Pos2> = r.swrs.iter().enumerate().map(|(i, &s)| Pos2::new(rect.left() + 3.0 + (rect.width() - 6.0) * i as f32 / n as f32, y(s))).collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6, BLUE)));
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if app.scan.running {
            ui.spinner();
            ui.label(tf("Measuring band {} of {}…", vec![(app.scan.done + 1).min(BANDS.len()).to_string(), BANDS.len().to_string()]));
            ui.add(egui::ProgressBar::new(app.scan.done as f32 / BANDS.len() as f32).desired_width(220.0));
        } else if ui.add(egui::Button::new(RichText::new(t("Scan all bands again")).size(16.0)).min_size(egui::vec2(200.0, 30.0))).clicked() {
            start(app);
        }
    });
    ui.small(t("Each band is measured between its edges. The little graph shows SWR from 1 to 3 across the band; the grey line is 2:1."));
    ui.add_space(6.0);

    let done: Vec<(usize, &BandResult)> = app.scan.results.iter().enumerate().filter_map(|(i, r)| r.as_ref().map(|r| (i, r))).collect();
    if !done.is_empty() && !app.scan.running {
        let usable: Vec<&str> = done.iter().filter(|(_, r)| r.best().0 <= 2.0).map(|(i, _)| BANDS[*i].name).collect();
        if usable.is_empty() {
            ui.label(RichText::new(t("No band gets below 2:1 with this antenna.")).color(AMBER).size(17.0));
        } else {
            ui.label(RichText::new(tf("Below 2:1 on: {}", vec![usable.join(", ")])).color(GREEN).size(17.0));
        }
        ui.add_space(4.0);
    }

    let mut open: Option<usize> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("scan").num_columns(7).spacing([16.0, 8.0]).striped(true).show(ui, |ui| {
            for h in ["Band", "Range", "Best SWR", "At", "SWR across band", "Calibrated", ""] {
                let h = t(h);
                ui.label(RichText::new(h).weak());
            }
            ui.end_row();
            for (i, b) in BANDS.iter().enumerate() {
                ui.label(RichText::new(b.name).size(17.0).strong());
                ui.label(tf("{} to {} MHz", vec![b.start.to_string(), b.stop.to_string()]));
                match app.scan.results.get(i).and_then(|r| r.as_ref()) {
                    Some(r) => {
                        let (s, f) = r.best();
                        ui.label(RichText::new(if s > 99.9 { ">99".to_string() } else { format!("{s:.2}") }).size(18.0).color(colour(s)).strong());
                        ui.label(format!("{:.3} MHz", f as f64 / 1e6));
                        spark(ui, r);
                        ui.label(if r.calibrated { RichText::new("✔").color(GREEN) } else { RichText::new(t("⚠ no")).color(AMBER) });
                        if ui.small_button(t("Open")).clicked() {
                            open = Some(i);
                        }
                    }
                    None => {
                        ui.label(RichText::new(if app.scan.running { t("waiting…") } else { "-" }).weak());
                        ui.label("");
                        ui.label("");
                        ui.label("");
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
    });
    if let Some(i) = open {
        pick::select_band(app, i);
        app.tab = Tab::Antenna;
    }
}
