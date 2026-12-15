//! Choke Library: every choke measured and saved, compared side by side, with data sheets and a
//! turns sweep that suggests how many turns put the resonance where you want it.
use super::chokecheck::{fmt_z, rating_color};
use super::i18n::{t, tf};
use super::{App, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, Legend, Line, Plot, PlotPoints, Points};
use nanovna::bands::BANDS;
use nanovna::choke::{self, Spec};
use nanovna::chokelib::{self, SavedChoke};
use nanovna::report;
use nanovna::store;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Compare,
    Turns,
}

#[derive(Default)]
pub struct State {
    pub items: Vec<SavedChoke>,
    pub shown: HashSet<String>,
    pub view: View,
    armed: Option<String>,
    msg: Option<String>,
    dirty: HashSet<String>,
    /// Turns sweep: which core, and which band to aim the resonance at.
    turns_core: String,
    target_band: usize,
}

impl State {
    pub fn load() -> Self {
        let items = chokelib::load_all();
        let shown = items.iter().take(3).map(|c| c.id.clone()).collect();
        Self { items, shown, target_band: 5, ..Default::default() }
    }
    pub fn reload(&mut self) {
        self.items = chokelib::load_all();
        let ids: HashSet<&String> = self.items.iter().map(|c| &c.id).collect();
        self.shown.retain(|i| ids.contains(i));
    }
    /// Developer aid.
    pub fn demo(&mut self) {
        self.items = demo_items();
        self.shown = self.items.iter().take(4).map(|c| c.id.clone()).collect();
        self.turns_core = "FT240-43".into();
        if std::env::var("NANOVNA_CHOKELIB_VIEW").is_ok_and(|v| v == "turns") {
            self.view = View::Turns;
        }
    }
}

fn demo_items() -> Vec<SavedChoke> {
    use nanovna::choke::Reading;
    use nanovna::complex::C;
    // FT240-43 with 3..8 turns: inductance grows as N^2, resonance falls. A weak one for contrast.
    let mk = |id: &str, name: &str, core: &str, turns: u32, l_uh: f64, c_pf: f64, r: f64, age: u64| {
        let freqs: Vec<u64> = (0..201).map(|i| 1_000_000 + i * 150_000).collect();
        let rs: Vec<Reading> = freqs
            .iter()
            .map(|&f| {
                let w = 2.0 * std::f64::consts::PI * f as f64;
                Reading { z: C::ONE / (C::new(1.0 / r, 0.0) + C::new(0.0, w * c_pf * 1e-12 - 1.0 / (w * l_uh * 1e-6))), limited: false }
            })
            .collect();
        let mut c = SavedChoke::new(id.into(), name.into(), 1_797_000_000 - age, freqs, &rs);
        c.core = core.into();
        c.turns = turns;
        c
    };
    vec![
        mk("f", "FT240-43, 8 varv", "FT240-43", 8, 52.0, 3.4, 7500.0, 0),
        mk("e", "FT240-43, 7 varv", "FT240-43", 7, 40.0, 3.0, 7000.0, 600),
        mk("d", "FT240-43, 6 varv", "FT240-43", 6, 29.0, 2.6, 6500.0, 1200),
        mk("c", "FT240-43, 5 varv", "FT240-43", 5, 20.0, 2.3, 5800.0, 1800),
        mk("b", "FT240-43, 4 varv", "FT240-43", 4, 13.0, 2.0, 4800.0, 2400),
        mk("a", "Prototyp, 2 varv FT114-43", "FT114-43", 2, 2.5, 1.5, 900.0, 90000),
    ]
}

pub fn add(app: &mut App, c: SavedChoke) -> String {
    match chokelib::save(&c) {
        Ok(_) => {
            app.choke_lib.shown.insert(c.id.clone());
            app.choke_lib.reload();
            tf("✔ Saved \"{}\" in the choke library.", vec![c.name])
        }
        Err(e) => tf("Could not save: {}", vec![format!("{e:#}")]),
    }
}

pub fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Bands and the lowest impedance the choke must have on all of them.
pub fn spec_editor(ui: &mut egui::Ui, spec: &mut Spec) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t("Needed on:")).weak());
        for (i, b) in BANDS.iter().enumerate().take(11) {
            let on = spec.bands.contains(&i);
            if ui.selectable_label(on, b.name).clicked() {
                if on {
                    spec.bands.retain(|&x| x != i);
                } else {
                    spec.bands.push(i);
                    spec.bands.sort();
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("At least:")).weak());
        for (v, name) in [(1000.0, "1 kΩ"), (2000.0, "2 kΩ"), (3000.0, "3 kΩ"), (5000.0, "5 kΩ")] {
            if ui.selectable_label((spec.min_ohm - v).abs() < 1.0, name).clicked() {
                spec.min_ohm = v;
            }
        }
        ui.add(egui::DragValue::new(&mut spec.min_ohm).range(100.0..=50_000.0).speed(50.0).suffix(" Ω"));
    });
}

fn open_in_browser(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).status();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = std::process::Command::new("xdg-open").arg(path).status();
}

fn file_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if n.is_empty() { "choke".into() } else { n }
}

fn make_sheet(c: &SavedChoke, spec: &Spec, zcm: f64) -> String {
    let now = (now_ms() / 1000) as u64;
    let html = report::choke_sheet(c, spec, zcm, super::i18n::sv(), now);
    let path = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(format!("nanovna-choke-{}-{}.html", file_name(&c.name), store::fmt_date(now)));
    match std::fs::write(&path, html) {
        Ok(()) => {
            open_in_browser(&path);
            tf("Data sheet saved as {} (opened in your browser: print it or save it as PDF)", vec![path.display().to_string()])
        }
        Err(e) => tf("Export failed: {}", vec![e.to_string()]),
    }
}

fn export_table(items: &[&SavedChoke], spec: &Spec) -> String {
    let mut out = String::from("name,core,turns,serial,peak_ohm,peak_mhz,pass");
    for &b in &spec.bands {
        out.push_str(&format!(",min_ohm_{}", BANDS[b].name));
    }
    out.push('\n');
    for c in items {
        let rs = c.readings();
        let v = choke::verdict(&c.freqs, &rs, spec);
        let (pk, pf) = choke::peak(&c.freqs, &rs).map(|(f, r)| (r.abs(), f as f64 / 1e6)).unwrap_or((0.0, 0.0));
        out.push_str(&format!("\"{}\",\"{}\",{},{},{:.0},{:.2},{}", c.name.replace('"', "'"), c.core.replace('"', "'"), c.turns, c.serial, pk, pf, v.pass as u8));
        for b in &v.bands {
            out.push_str(&format!(",{:.0}", b.worst.map(|w| w.abs()).unwrap_or(0.0)));
        }
        out.push('\n');
    }
    let now = (now_ms() / 1000) as u64;
    let path = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(format!("nanovna-choke-table-{}.csv", store::fmt_date(now)));
    match std::fs::write(&path, out) {
        Ok(()) => tf("Exported {}", vec![path.display().to_string()]),
        Err(e) => tf("Export failed: {}", vec![e.to_string()]),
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

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.choke_lib.items.is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(t("No chokes saved yet")).size(24.0));
            ui.add_space(8.0);
            ui.label(t("Measure a choke in Choke Check and press Save to library. Build several, and compare them here."));
        });
        return;
    }
    let spec = app.choke.spec.clone();
    ui.horizontal_wrapped(|ui| {
        egui::CollapsingHeader::new(RichText::new(tf("Requirement: at least {} on {}", vec![fmt_z(spec.min_ohm), spec.bands.iter().filter_map(|&i| BANDS.get(i)).map(|b| b.name).collect::<Vec<_>>().join(", ")])).strong())
            .id_salt("lib_spec")
            .show(ui, |ui| spec_editor(ui, &mut app.choke.spec));
    });
    if let Some(m) = &app.choke_lib.msg {
        ui.label(RichText::new(m.clone()).color(GREEN));
    }
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.choke_lib.view, View::Compare, t("Compare"));
        ui.selectable_value(&mut app.choke_lib.view, View::Turns, t("Turns sweep"));
    });
    ui.add_space(4.0);
    let items = app.choke_lib.items.clone();
    ui.columns(2, |cols| {
        egui::ScrollArea::vertical().id_salt("lib_list").auto_shrink([false, false]).show(&mut cols[0], |ui| list(app, ui, &items));
        let ui = &mut cols[1];
        egui::ScrollArea::vertical().id_salt("lib_view").auto_shrink([false, false]).show(ui, |ui| match app.choke_lib.view {
            View::Compare => compare(app, ui, &items),
            View::Turns => turns(app, ui, &items),
        });
    });
}

fn list(app: &mut App, ui: &mut egui::Ui, items: &[SavedChoke]) {
    let spec = app.choke.spec.clone();
    for c in items {
        let Some(i) = app.choke_lib.items.iter().position(|x| x.id == c.id) else { continue };
        let rs = c.readings();
        let v = choke::verdict(&c.freqs, &rs, &spec);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut on = app.choke_lib.shown.contains(&c.id);
                if ui.checkbox(&mut on, RichText::new(&c.name).strong().size(16.0)).changed() {
                    if on { app.choke_lib.shown.insert(c.id.clone()); } else { app.choke_lib.shown.remove(&c.id); }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(if v.pass { t("PASS") } else { t("FAIL") }).strong().color(if v.pass { GREEN } else { RED }));
                });
            });
            let mut parts = vec![store::fmt_date(c.created_unix)];
            if !c.core.is_empty() {
                parts.push(c.core.clone());
            }
            if c.turns > 0 {
                parts.push(tf("{} turns", vec![c.turns.to_string()]));
            }
            ui.label(parts.join("   "));
            if let Some((f, p)) = choke::peak(&c.freqs, &rs) {
                ui.label(tf("Highest {} at {} MHz", vec![fmt_z(p.abs()), format!("{:.1}", f as f64 / 1e6)]));
            }
            let (mut changed, mut lost) = (false, false);
            ui.horizontal(|ui| {
                for (w, hint, field) in [(110.0, t("core"), 0), (50.0, t("turns"), 1), (110.0, t("cable"), 2)] {
                    let item = &mut app.choke_lib.items[i];
                    let resp = match field {
                        0 => ui.add(egui::TextEdit::singleline(&mut item.core).hint_text(hint).desired_width(w)),
                        1 => {
                            let mut s = if item.turns > 0 { item.turns.to_string() } else { String::new() };
                            let r = ui.add(egui::TextEdit::singleline(&mut s).hint_text(hint).desired_width(w));
                            if r.changed() {
                                item.turns = s.trim().parse().unwrap_or(0);
                            }
                            r
                        }
                        _ => ui.add(egui::TextEdit::singleline(&mut item.wire).hint_text(hint).desired_width(w)),
                    };
                    changed |= resp.changed();
                    lost |= resp.lost_focus();
                }
            });
            let resp = ui.add(egui::TextEdit::multiline(&mut app.choke_lib.items[i].note).hint_text(t("Note: how it was built, what it is for...")).desired_rows(1).desired_width(f32::INFINITY));
            changed |= resp.changed();
            lost |= resp.lost_focus();
            if changed {
                app.choke_lib.dirty.insert(c.id.clone());
            }
            if lost && app.choke_lib.dirty.remove(&c.id) {
                let _ = chokelib::save(&app.choke_lib.items[i]);
            }
            ui.horizontal(|ui| {
                if ui.small_button(t("Data sheet")).clicked() {
                    app.choke_lib.msg = Some(make_sheet(&app.choke_lib.items[i], &spec, app.choke.zcm));
                }
                let armed = app.choke_lib.armed.as_deref() == Some(&c.id);
                let label = if armed { RichText::new(t("Press again to delete")).color(RED) } else { RichText::new(t("Delete")) };
                if ui.small_button(label).clicked() {
                    if armed {
                        let _ = chokelib::delete(&c.id);
                        app.choke_lib.armed = None;
                        app.choke_lib.reload();
                    } else {
                        app.choke_lib.armed = Some(c.id.clone());
                    }
                }
            });
        });
    }
}

fn compare(app: &mut App, ui: &mut egui::Ui, items: &[SavedChoke]) {
    let spec = app.choke.spec.clone();
    let shown: Vec<&SavedChoke> = items.iter().filter(|c| app.choke_lib.shown.contains(&c.id)).collect();
    ui.label(RichText::new(t("Impedance |Z|")).strong());
    Plot::new("lib_plot")
        .height(330.0)
        .allow_scroll(false)
        .x_axis_label("MHz")
        .include_y(2.0)
        .include_y(4.5)
        .legend(Legend::default())
        .y_axis_formatter(|m, _| fmt_z(10f64.powf(m.value)))
        .show(ui, |p| {
            p.hline(HLine::new(t("requirement"), spec.min_ohm.log10()).color(RED).width(1.0));
            for (k, c) in shown.iter().enumerate() {
                let pts: PlotPoints = c.freqs.iter().zip(c.readings()).map(|(&f, r)| [f as f64 / 1e6, r.abs().max(1.0).log10()]).collect();
                p.line(Line::new(c.name.clone(), pts).color(PALETTE[k % PALETTE.len()]).width(2.0));
            }
        });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Lowest impedance across each band")).strong());
        if ui.small_button(t("Export table (.csv)")).clicked() {
            app.choke_lib.msg = Some(export_table(&shown, &spec));
        }
    });
    if shown.is_empty() {
        ui.label(RichText::new(t("Tick chokes on the left to compare them.")).weak());
        return;
    }
    egui::Grid::new("lib_table").spacing([14.0, 4.0]).striped(true).show(ui, |ui| {
        ui.label("");
        for (k, c) in shown.iter().enumerate() {
            ui.label(RichText::new(&c.name).color(PALETTE[k % PALETTE.len()]).strong());
        }
        ui.end_row();
        for &b in &spec.bands {
            let Some(bd) = BANDS.get(b) else { continue };
            ui.label(bd.name);
            for c in &shown {
                match choke::band_min(&c.freqs, &c.readings(), bd.start, bd.stop) {
                    Some(r) => {
                        let ok = r.abs() >= spec.min_ohm;
                        let txt = RichText::new(format!("{}{}", if r.limited { "> " } else { "" }, fmt_z(r.abs()))).color(if ok { rating_color(choke::rate(r.abs())) } else { RED });
                        ui.label(txt);
                    }
                    None => {
                        ui.label(RichText::new("-").weak());
                    }
                }
            }
            ui.end_row();
        }
        ui.label(RichText::new(t("Result")).strong());
        for c in &shown {
            let v = choke::verdict(&c.freqs, &c.readings(), &spec);
            ui.label(RichText::new(if v.pass { t("PASS") } else { t("FAIL") }).strong().color(if v.pass { GREEN } else { RED }));
        }
        ui.end_row();
    });
}

fn turns(app: &mut App, ui: &mut egui::Ui, items: &[SavedChoke]) {
    // chokes with turns noted, grouped by core
    let mut cores: Vec<String> = items.iter().filter(|c| c.turns > 0 && !c.core.trim().is_empty()).map(|c| c.core.trim().to_string()).collect();
    cores.sort();
    cores.dedup();
    if cores.is_empty() {
        ui.label(RichText::new(t("Note the core and the number of turns on the chokes (the fields on each one) to use the turns sweep.")).color(AMBER));
        return;
    }
    if !cores.contains(&app.choke_lib.turns_core) {
        app.choke_lib.turns_core = cores[0].clone();
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Core:"));
        for c in &cores {
            ui.selectable_value(&mut app.choke_lib.turns_core, c.clone(), c);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(t("I want the resonance on:"));
        egui::ComboBox::from_id_salt("target_band").width(90.0).selected_text(BANDS[app.choke_lib.target_band.min(BANDS.len() - 1)].name).show_ui(ui, |ui| {
            for (i, b) in BANDS.iter().enumerate().take(11) {
                ui.selectable_value(&mut app.choke_lib.target_band, i, b.name);
            }
        });
    });
    let core = app.choke_lib.turns_core.clone();
    let mut pts: Vec<(f64, f64, &SavedChoke)> = items
        .iter()
        .filter(|c| c.core.trim() == core && c.turns > 0)
        .filter_map(|c| choke::peak(&c.freqs, &c.readings()).filter(|(_, r)| !r.limited).map(|(f, _)| (c.turns as f64, f as f64, c)))
        .collect();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    ui.add_space(6.0);
    egui::Grid::new("turns_tbl").spacing([16.0, 4.0]).show(ui, |ui| {
        for h in [t("Turns"), t("Resonance"), t("Highest |Z|")] {
            ui.label(RichText::new(h).weak());
        }
        ui.end_row();
        for (n, f, c) in &pts {
            ui.label(format!("{n:.0}"));
            ui.label(format!("{:.2} MHz", f / 1e6));
            ui.label(c.peak().map(|(_, r)| fmt_z(r.abs())).unwrap_or_default());
            ui.end_row();
        }
    });
    let target = BANDS[app.choke_lib.target_band.min(BANDS.len() - 1)].center() * 1e6;
    let xy: Vec<(f64, f64)> = pts.iter().map(|p| (p.0, p.1)).collect();
    ui.add_space(6.0);
    match chokelib::recommend_turns(&xy, target) {
        Some(r) => {
            ui.label(RichText::new(tf("To put the resonance at {} MHz: about {} turns", vec![format!("{:.1}", target / 1e6), format!("{:.1}", r.turns)])).size(18.0).color(GREEN));
            let (lo, hi) = (xy.first().unwrap().0, xy.last().unwrap().0);
            if r.turns < lo - 2.0 || r.turns > hi + 2.0 {
                ui.label(RichText::new(t("That is well outside the turns you have measured, so treat it as a rough guess.")).color(AMBER));
            }
            ui.add(egui::Label::new(RichText::new(tf("Measured resonance falls roughly as turns^{}. Wind it, measure it and adjust: this is a straight-line guess from your own chokes.", vec![format!("{:.1}", r.exponent)])).small().weak()).wrap());
            let a = (xy[0].1.ln()) - r.exponent * xy[0].0.ln();
            Plot::new("turns_plot").height(260.0).allow_scroll(false).x_axis_label(t("turns")).y_axis_label("MHz").show(ui, |p| {
                let n: Vec<f64> = (0..=40).map(|i| xy.first().unwrap().0.min(r.turns) * 0.8 + i as f64 * ((xy.last().unwrap().0.max(r.turns) * 1.2 - xy.first().unwrap().0.min(r.turns) * 0.8) / 40.0)).collect();
                let line: PlotPoints = n.iter().map(|&x| [x, (a + r.exponent * x.ln()).exp() / 1e6]).collect();
                p.line(Line::new(t("trend"), line).color(Color32::from_gray(150)).width(1.5));
                p.hline(HLine::new(t("wanted"), target / 1e6).color(GREEN).width(1.0));
                p.points(Points::new(t("measured"), xy.iter().map(|&(n, f)| [n, f / 1e6]).collect::<PlotPoints>()).color(BLUE).radius(5.0));
                p.points(Points::new(t("suggested"), PlotPoints::from(vec![[r.turns, target / 1e6]])).color(Color32::from_rgb(255, 170, 80)).radius(7.0));
            });
        }
        None => {
            ui.label(RichText::new(t("Needs at least two chokes with different turn counts, and a resonance that falls as the turns go up.")).color(AMBER));
        }
    }
}
