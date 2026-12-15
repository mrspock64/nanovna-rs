//! Antenna Check: pick a band, read one big number, get plain-language advice.
use super::i18n::{t, tf};
use super::charts::{freq_plot, line, mhz};
use super::diagram::{self, End};
use super::widgets::{self, Strip};
use super::{pick, App, Tab, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, VLine};
use nanovna::bands::{Mode, BANDS};
use nanovna::complex::C;
use nanovna::results::{self, SavedResult};
use nanovna::vna::swr;
use nanovna::{store, Sweep};

#[derive(Default)]
pub struct State {
    pub band: Option<usize>,
    pub mode: Option<Mode>,
    pub target_mhz: f64,
    pub save_name: String,
    /// Which antenna new measurements are filed under.
    pub antenna_name: String,
    pub msg: Option<String>,
    pub help: bool,
}

pub fn verdict(s: f64) -> (&'static str, Color32) {
    if s <= 1.5 {
        (t("Excellent"), GREEN)
    } else if s <= 2.0 {
        (t("Good, fine for most radios"), Color32::from_rgb(170, 210, 90))
    } else if s <= 3.0 {
        (t("Usable, but not great"), AMBER)
    } else {
        (t("Poor. Much of the power is reflected"), RED)
    }
}

fn now_unix_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

fn save_current(app: &mut App) {
    let Some(s) = app.sweep.clone() else { return };
    let name = if app.antenna.save_name.trim().is_empty() {
        let band = app.antenna.band.map(|i| BANDS[i].name).unwrap_or("custom");
        format!("{band} {}", store::fmt_date((now_unix_ms() / 1000) as u64))
    } else {
        app.antenna.save_name.trim().to_string()
    };
    let r = SavedResult {
        id: format!("{:013}", now_unix_ms()),
        name: name.clone(),
        created_unix: (now_unix_ms() / 1000) as u64,
        freqs: s.freqs,
        s11: s.s11,
        calibrated: app.cal_in_use.is_some(),
        cal_name: app.cal_in_use.clone(),
        antenna: app.antenna.antenna_name.trim().to_string(),
        note: String::new(),
    };
    app.antenna.msg = Some(match results::save(&r) {
        Ok(_) => {
            app.saved.reload();
            app.antenna.save_name.clear();
            tf("✔ Saved as \"{}\". Make your change, then pick it under Compare with saved.", vec![name.to_string()])
        }
        Err(e) => tf("Could not save: {}", vec![format!("{e:#}")]),
    });
}

pub fn set_reference(app: &mut App, r: &SavedResult) {
    app.reference = Some(Sweep { freqs: r.freqs.clone(), s11: r.s11.clone(), s21: vec![C::ZERO; r.s11.len()] });
    app.reference_name = Some(r.name.clone());
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.antenna.band.is_none() && app.antenna.target_mhz == 0.0 {
        let i = BANDS.iter().position(|b| b.name == "20m").unwrap_or(0);
        pick::select_band(app, i);
        app.request_live();
    }

    if app.tune.demo {
        let (a, b) = app.spec.hz();
        let d = super::tune::demo_sweep(app, a, b, 101);
        app.sweep = Some(d);
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.label(RichText::new(t("1. Pick a band")).strong());
        let ch = pick::bar(app, ui);
        if ch.band {
            app.request_live();
        }
        ui.horizontal(|ui| {
            ui.small(t("Sweep range"));
            let mut changed = false;
            changed |= ui.add(egui::DragValue::new(&mut app.spec.start_mhz).speed(0.1).range(0.05..=1500.0).suffix(" MHz").prefix(t("from "))).changed();
            changed |= ui.add(egui::DragValue::new(&mut app.spec.stop_mhz).speed(0.1).range(0.05..=1500.0).suffix(" MHz").prefix(t("to "))).changed();
            if changed {
                app.antenna.band = None;
                app.antenna.mode = None;
                app.antenna.target_mhz = (app.spec.start_mhz + app.spec.stop_mhz) / 2.0;
                app.request_live();
            }
        });
        ui.add_space(6.0);

        if app.cal_in_use.is_none() && app.sweep.is_some() {
            let (a, b) = app.spec.hz();
            egui::Frame::group(ui.style()).fill(Color32::from_rgb(70, 55, 20)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⚠").color(AMBER).size(20.0));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t("This range is not calibrated")).strong());
                        ui.label(t("Readings can be off, especially SWR near 1. A calibration takes about two minutes and is saved for next time."));
                    });
                    if ui.button(t("Calibrate now")).clicked() {
                        app.wiz.suggest(a, b);
                        app.tab = Tab::Calibrate;
                    }
                });
            });
            ui.add_space(6.0);
        }

        let Some(s) = app.sweep.clone() else {
            ui.label(t("Waiting for the first sweep…"));
            return;
        };
        let n = s.freqs.len();
        let swrs: Vec<f64> = s.s11.iter().map(|g| swr(*g)).collect();
        let best = (0..n).min_by(|&a, &b| swrs[a].partial_cmp(&swrs[b]).unwrap()).unwrap_or(0);
        let target = if app.antenna.target_mhz > 0.0 { app.antenna.target_mhz } else { mhz(s.freqs[n / 2]) };
        let ti = (0..n).min_by(|&a, &b| (mhz(s.freqs[a]) - target).abs().partial_cmp(&(mhz(s.freqs[b]) - target).abs()).unwrap()).unwrap_or(0);
        let (lo, hi) = {
            let (mut l, mut h) = (best, best);
            while l > 0 && swrs[l - 1] <= 2.0 { l -= 1 }
            while h + 1 < n && swrs[h + 1] <= 2.0 { h += 1 }
            (l, h)
        };

        let strip = Strip {
            range: (mhz(s.freqs[0]), mhz(s.freqs[n - 1])),
            band: app.antenna.band,
            target,
            best: (swrs[best] < 3.0).then(|| mhz(s.freqs[best])),
            usable: (swrs[best] <= 2.0).then(|| (mhz(s.freqs[lo]), mhz(s.freqs[hi]))),
        };
        if let Some(f) = widgets::band_strip(ui, &strip) {
            app.antenna.target_mhz = f;
            app.antenna.mode = None;
        }
        ui.add_space(4.0);

        ui.label(RichText::new(t("2. Read the result")).strong());
        ui.horizontal_top(|ui| {
            widgets::swr_card(ui, &tf("SWR at {} MHz", vec![format!("{:.3}", mhz(s.freqs[ti]))]), Some(swrs[ti]));
            ui.vertical(|ui| {
                ui.label(tf("Best SWR {} at {} MHz", vec![format!("{:.2}", swrs[best].min(99.9)), format!("{:.3}", mhz(s.freqs[best]))]));
                if swrs[best] <= 2.0 {
                    ui.label(tf("SWR below 2:1 from {} to {} MHz ({} kHz wide)", vec![format!("{:.3}", mhz(s.freqs[lo])), format!("{:.3}", mhz(s.freqs[hi])), format!("{:.0}", (s.freqs[hi] - s.freqs[lo]) as f64 / 1e3)]));
                } else {
                    ui.label(t("SWR never gets below 2:1 in this range."));
                }
                ui.add_space(4.0);
                let (txt, col) = widgets::advice(swrs[best], mhz(s.freqs[best]), target);
                ui.add(egui::Label::new(RichText::new(txt).color(col)).wrap());
                ui.add_space(4.0);
                ui.small(t("SWR 1.0 is a perfect match. Up to 1.5 is excellent, up to 2 is fine, above 3 many radios lower their power."));
            });
        });
        let label = t(if app.antenna.help { "▼ Hide the pictures" } else { "▶ Show how to connect and read the curve (pictures)" });
        ui.toggle_value(&mut app.antenna.help, label);
        if app.antenna.help {
            ui.horizontal_wrapped(|ui| {
                diagram::cable(ui, End::Antenna, t("Antenna on the S11 port (CH0)"), false);
            });
            widgets::tune_guide(ui);
        }
        ui.add_space(6.0);

        // Before / after: save this measurement, compare with an earlier one.
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Save this measurement:"));
                ui.add(egui::TextEdit::singleline(&mut app.antenna.save_name).hint_text(t("name, e.g. Dipole before trimming")).desired_width(240.0));
                ui.label(t("Antenna:"));
                ui.add(egui::TextEdit::singleline(&mut app.antenna.antenna_name).hint_text(t("e.g. Dipole 20 m")).desired_width(150.0));
                let known = super::saved::antennas(&app.saved.items);
                if !known.is_empty() {
                    egui::ComboBox::from_id_salt("known_ant").width(26.0).selected_text("▾").show_ui(ui, |ui| {
                        for a in known {
                            if ui.selectable_label(app.antenna.antenna_name == a, &a).clicked() {
                                app.antenna.antenna_name = a;
                            }
                        }
                    });
                }
                if ui.button(t("Save")).clicked() {
                    save_current(app);
                }
                ui.separator();
                ui.label(t("Compare with saved:"));
                let items: Vec<SavedResult> = app.saved.items.clone();
                let shown = app.reference_name.clone().unwrap_or_else(|| t("(none)").into());
                egui::ComboBox::from_id_salt("cmp").width(200.0).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(app.reference.is_none(), t("(none)")).clicked() {
                        app.reference = None;
                        app.reference_name = None;
                    }
                    for r in &items {
                        if ui.selectable_label(app.reference_name.as_deref() == Some(&r.name), &r.name).clicked() {
                            set_reference(app, r);
                        }
                    }
                });
            });
            if let Some(m) = &app.antenna.msg {
                ui.small(m.clone());
            }
        });
        ui.add_space(6.0);

        let h = ui.available_height().max(260.0);
        let best_mhz = mhz(s.freqs[best]);
        let seg = app.antenna.band.zip(app.antenna.mode).and_then(|(b, m)| BANDS[b].segment(m));
        let reference = app.reference.clone();
        let ref_name = app.reference_name.clone().unwrap_or_default();
        let clicked = freq_plot(ui, "ant_swr", None, h, (Some(1.0), Some(5.0)), |p| {
            if let Some(r) = &reference {
                p.line(line(&format!("saved: {ref_name}"), &r.freqs, |i| swr(r.s11[i]).min(10.0), Color32::from_gray(150)));
            }
            p.line(line("SWR", &s.freqs, |i| swrs[i].min(10.0), BLUE));
            p.hline(HLine::new("2:1", 2.0).color(Color32::from_gray(150)).width(1.0));
            if let Some((a, z)) = seg {
                let violet = Color32::from_rgb(170, 120, 230);
                p.vline(VLine::new("segment start", a).color(violet).width(1.0));
                p.vline(VLine::new("segment end", z).color(violet).width(1.0));
            }
            p.vline(VLine::new("target", target).color(Color32::from_rgb(255, 180, 0)).width(1.5));
            p.vline(VLine::new("best", best_mhz).color(GREEN).width(1.0));
        });
        if let Some(f) = clicked {
            app.antenna.target_mhz = f;
            app.antenna.mode = None;
        }
    });
}
