//! Saved Results: keep measurements and compare before and after.
use super::i18n::{t, tf};
use super::antenna::set_reference;
use super::{App, AMBER, BLUE, GREEN};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, Legend, Line, Plot, PlotPoints};
use nanovna::results::{self, SavedResult};
use nanovna::store;
use nanovna::touchstone;
use nanovna::vna::swr;
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    pub items: Vec<SavedResult>,
    shown: HashSet<String>,
    armed: Option<String>,
    msg: Option<String>,
}

impl State {
    pub fn load() -> Self {
        let items = results::load_all();
        // Start with the two newest ticked: the usual question is "newest versus the one before".
        let shown = items.iter().take(2).map(|r| r.id.clone()).collect();
        Self { items, shown, ..Default::default() }
    }
    pub fn reset_shown(&mut self) {
        self.shown = self.items.iter().take(2).map(|r| r.id.clone()).collect();
    }
    pub fn reload(&mut self) {
        self.items = results::load_all();
        let ids: HashSet<&String> = self.items.iter().map(|r| &r.id).collect();
        self.shown.retain(|i| ids.contains(i));
    }
}

const PALETTE: [Color32; 6] = [
    BLUE,
    Color32::from_rgb(255, 160, 80),
    Color32::from_rgb(120, 220, 120),
    Color32::from_rgb(240, 120, 200),
    Color32::from_rgb(240, 220, 90),
    Color32::from_rgb(170, 120, 230),
];

fn export(r: &SavedResult) -> String {
    let name: String = r.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let path = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(format!("{name}.s1p"));
    match std::fs::write(&path, touchstone::s1p(&r.freqs, &r.s11)) {
        Ok(()) => tf("Exported {}", vec![path.display().to_string()]),
        Err(e) => tf("Export failed: {}", vec![e.to_string()]),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.saved.items.is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(t("No saved results yet")).size(24.0));
            ui.add_space(8.0);
            ui.label(t("Open Antenna Check, measure an antenna and press Save.\nChange something on the antenna, measure again, and compare with the saved one."));
        });
        return;
    }
    ui.label(t("Tick results to draw them together. A saved result can also be used as the grey reference line in Antenna Check."));
    if let Some(m) = &app.saved.msg {
        ui.label(RichText::new(m.clone()).color(GREEN));
    }
    ui.add_space(4.0);

    let items = app.saved.items.clone();
    ui.columns(2, |cols| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut cols[0], |ui| {
            for r in &items {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut on = app.saved.shown.contains(&r.id);
                    if ui.checkbox(&mut on, RichText::new(&r.name).strong().size(16.0)).changed() {
                        if on { app.saved.shown.insert(r.id.clone()); } else { app.saved.shown.remove(&r.id); }
                    }
                    let range = match (r.freqs.first(), r.freqs.last()) {
                        (Some(&a), Some(&b)) => tf("{} to {} MHz", vec![format!("{:.3}", a as f64 / 1e6), format!("{:.3}", b as f64 / 1e6)]),
                        _ => String::new(),
                    };
                    ui.label(format!("{}   {}", store::fmt_date(r.created_unix), range));
                    if let Some((s, f)) = r.best() {
                        ui.label(tf("Best SWR {} at {} MHz", vec![format!("{:.2}", s.min(99.9)), format!("{:.3}", f as f64 / 1e6)]));
                    }
                    if r.calibrated {
                        ui.label(RichText::new(tf("✔ calibrated: {}", vec![r.cal_name.clone().unwrap_or_default()])).color(GREEN));
                    } else {
                        ui.label(RichText::new(t("⚠ measured without calibration")).color(AMBER));
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button(t("Use as reference")).clicked() {
                            set_reference(app, r);
                            app.saved.msg = Some(tf("\"{}\" is now the grey reference line in Antenna Check.", vec![r.name.clone()]));
                        }
                        if ui.small_button(t("Export .s1p")).clicked() {
                            app.saved.msg = Some(export(r));
                        }
                        let armed = app.saved.armed.as_deref() == Some(&r.id);
                        let label = if armed { RichText::new(t("Press again to delete")).color(Color32::from_rgb(240, 90, 80)) } else { RichText::new(t("Delete")) };
                        if ui.small_button(label).clicked() {
                            if armed {
                                let _ = results::delete(&r.id);
                                app.saved.armed = None;
                                app.saved.reload();
                            } else {
                                app.saved.armed = Some(r.id.clone());
                            }
                        }
                    });
                });
            }
        });

        let ui = &mut cols[1];
        ui.label(RichText::new(t("SWR")).strong());
        Plot::new("saved_plot").height(ui.available_height().max(200.0)).allow_scroll(false).x_axis_label("MHz").include_y(1.0).include_y(3.0).legend(Legend::default()).show(ui, |p| {
            p.hline(HLine::new("2:1", 2.0).color(Color32::from_gray(120)).width(1.0));
            for (k, r) in items.iter().filter(|r| app.saved.shown.contains(&r.id)).enumerate() {
                let pts: PlotPoints = r.freqs.iter().zip(&r.s11).map(|(&f, &g)| [f as f64 / 1e6, swr(g).min(10.0)]).collect();
                p.line(Line::new(r.name.clone(), pts).color(PALETTE[k % PALETTE.len()]).width(2.0));
            }
        });
    });
}
