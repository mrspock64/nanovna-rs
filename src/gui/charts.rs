//! The "Charts" tab: SWR, Smith, R/X and dB plots for people who want the full picture.
use super::i18n::{t, tf};
use super::{App, BLUE};
use nanovna::bands::BANDS;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use egui_plot::{Line, Plot, PlotPoints, PlotUi, VLine};
use nanovna::calc::{abs, impedance, mag_db, return_loss_db};
use nanovna::touchstone;
use nanovna::vna::swr;
use nanovna::Sweep;

pub fn mhz(f: u64) -> f64 {
    f as f64 / 1e6
}

pub fn line(name: &str, freqs: &[u64], f: impl Fn(usize) -> f64, color: Color32) -> Line<'static> {
    let pts: PlotPoints = (0..freqs.len()).map(|i| [mhz(freqs[i]), f(i)]).collect();
    Line::new(name.to_owned(), pts).color(color).width(1.6)
}

/// A plot over frequency. Returns the frequency (MHz) the user clicked, if any.
pub fn freq_plot(ui: &mut egui::Ui, id: &str, title: Option<&str>, h: f32, y: (Option<f64>, Option<f64>), build: impl FnOnce(&mut PlotUi)) -> Option<f64> {
    if let Some(t) = title {
        ui.label(RichText::new(t).strong());
    }
    let mut plot = Plot::new(id.to_owned()).height(h).allow_scroll(false).x_axis_label("MHz");
    if let Some(v) = y.0 {
        plot = plot.include_y(v);
    }
    if let Some(v) = y.1 {
        plot = plot.include_y(v);
    }
    let r = plot.show(ui, build);
    if r.response.clicked() {
        if let Some(pos) = r.response.interact_pointer_pos() {
            return Some(r.transform.value_from_position(pos).x);
        }
    }
    None
}

pub fn smith(ui: &mut egui::Ui, size: f32, sweep: Option<&Sweep>, reference: Option<&Sweep>, marker: usize) {
    let (resp, painter) = ui.allocate_painter(egui::vec2(size, size), egui::Sense::hover());
    let c = resp.rect.center();
    let rad = resp.rect.width().min(resp.rect.height()) * 0.5 - 6.0;
    let to = |re: f64, im: f64| Pos2::new(c.x + re as f32 * rad, c.y - im as f32 * rad);
    let grid = Stroke::new(1.0, Color32::from_gray(80));
    painter.circle_stroke(c, rad, Stroke::new(1.0, Color32::from_gray(110)));
    painter.line_segment([to(-1.0, 0.0), to(1.0, 0.0)], grid);
    let gamma = |r: f64, x: f64| {
        let (nr, ni, dr, di) = (r - 1.0, x, r + 1.0, x);
        let d = dr * dr + di * di;
        ((nr * dr + ni * di) / d, (ni * dr - nr * di) / d)
    };
    for &r in &[0.2f64, 0.5, 1.0, 2.0, 5.0] {
        painter.circle_stroke(to(r / (1.0 + r), 0.0), rad * (1.0 / (1.0 + r)) as f32, grid);
    }
    for &x in &[0.2f64, 0.5, 1.0, 2.0, 5.0] {
        for sign in [1.0, -1.0] {
            let pts: Vec<Pos2> = (0..=120)
                .map(|i| {
                    let t = i as f64 / 120.0;
                    let (re, im) = gamma(1000.0 * t.powi(4), sign * x);
                    to(re, im)
                })
                .collect();
            painter.add(egui::Shape::line(pts, grid));
        }
    }
    let draw = |s: &Sweep, col: Color32, w: f32| {
        let pts: Vec<Pos2> = s.s11.iter().map(|g| to(g.re, g.im)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(w, col)));
    };
    if let Some(s) = reference {
        draw(s, Color32::from_gray(140), 1.0);
    }
    if let Some(s) = sweep {
        draw(s, BLUE, 1.8);
        if let Some(g) = s.s11.get(marker) {
            painter.circle_filled(to(g.re, g.im), 5.0, Color32::from_rgb(255, 180, 0));
        }
    }
}

fn save(s: &Sweep, two_port: bool) -> String {
    let ext = if two_port { "s2p" } else { "s1p" };
    let path = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(format!("nanovna.{ext}"));
    let text = if two_port { touchstone::s2p(&s.freqs, &s.s11, &s.s21) } else { touchstone::s1p(&s.freqs, &s.s11) };
    match std::fs::write(&path, text) {
        Ok(()) => tf("Saved {}", vec![path.display().to_string()]),
        Err(e) => tf("Save failed: {}", vec![e.to_string()]),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // --- sweep strip -------------------------------------------------------------------
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        changed |= ui.add(egui::DragValue::new(&mut app.spec.start_mhz).speed(0.1).range(0.05..=1500.0).suffix(" MHz").prefix(t("Start "))).changed();
        changed |= ui.add(egui::DragValue::new(&mut app.spec.stop_mhz).speed(0.1).range(0.05..=1500.0).suffix(" MHz").prefix(t("Stop "))).changed();
        for n in [11usize, 51, 101, 201] {
            changed |= ui.selectable_value(&mut app.spec.points, n, n.to_string()).changed();
        }
        ui.separator();
        for b in BANDS {
            if ui.small_button(b.name).clicked() {
                let w = (b.stop - b.start) * 0.25;
                app.spec.start_mhz = b.start - w;
                app.spec.stop_mhz = b.stop + w;
                changed = true;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.checkbox(&mut app.live, t("Live")).changed() {
            if app.live { changed = true } else { app.send(super::link::Cmd::Pause) }
        }
        if ui.add_enabled(!app.live, egui::Button::new(t("Sweep once"))).clicked() {
            app.request_live();
        }
        if ui.checkbox(&mut app.use_cal, t("Use PC calibration")).changed() {
            app.recompute();
        }
        ui.add(egui::DragValue::new(&mut app.z0).range(10.0..=300.0).prefix("Z0 ").suffix(" Ω"));
        if ui.add_enabled(app.sweep.is_some(), egui::Button::new(t("Hold as reference"))).clicked() {
            app.reference = app.sweep.clone();
        }
        if ui.add_enabled(app.reference.is_some(), egui::Button::new(t("Clear reference"))).clicked() {
            app.reference = None;
        }
        if let Some(s) = app.sweep.clone() {
            if ui.button(t("Save .s1p")).clicked() { app.status = save(&s, false); }
            if ui.button(t("Save .s2p")).clicked() { app.status = save(&s, true); }
        }
    });
    if changed && app.live {
        app.request_live();
    }
    ui.add_space(4.0);

    let Some(s) = app.sweep.clone() else {
        ui.centered_and_justified(|ui| ui.label(t("Waiting for the first sweep…")));
        return;
    };
    let n = s.freqs.len();
    app.marker = app.marker.min(n - 1);

    // --- marker readout on the right ---------------------------------------------------
    egui::Panel::right("marker").min_size(220.0).show(ui, |ui| {
        ui.label(RichText::new(t("Marker")).strong());
        ui.small(t("Click any chart to move it."));
        ui.add(egui::Slider::new(&mut app.marker, 0..=n - 1).show_value(false));
        ui.horizontal(|ui| {
            if ui.button(t("Best SWR")).clicked() {
                app.marker = (0..n).min_by(|&a, &b| swr(s.s11[a]).partial_cmp(&swr(s.s11[b])).unwrap()).unwrap_or(0);
            }
            if ui.button("◀").clicked() { app.marker = app.marker.saturating_sub(1); }
            if ui.button("▶").clicked() { app.marker = (app.marker + 1).min(n - 1); }
        });
        let i = app.marker;
        let g = s.s11[i];
        let (r, x) = impedance(g, app.z0);
        egui::Grid::new("readout").num_columns(2).show(ui, |ui| {
            ui.label(t("Frequency")); ui.monospace(format!("{:.4} MHz", mhz(s.freqs[i]))); ui.end_row();
            ui.label(t("SWR")); ui.monospace(format!("{:.2}", swr(g).min(999.0))); ui.end_row();
            ui.label(t("Return loss")); ui.monospace(format!("{:.1} dB", return_loss_db(g))); ui.end_row();
            ui.label(t("Impedance")); ui.monospace(format!("{:.1} {} j{:.1} Ω", r, if x < 0.0 { "-" } else { "+" }, x.abs())); ui.end_row();
            ui.label("|Γ|"); ui.monospace(format!("{:.3}", abs(g))); ui.end_row();
            ui.label("S21"); ui.monospace(format!("{:.1} dB", mag_db(s.s21[i]))); ui.end_row();
        });
        ui.separator();
        match &app.cal_in_use {
            Some(c) => ui.label(RichText::new(tf("S11 corrected with: {}", vec![c.to_string()])).color(super::GREEN)),
            None => ui.label(RichText::new(t("S11 is uncalibrated")).color(super::AMBER)),
        };
        ui.small(t("S21 is shown as the device reports it (PC calibration is one-port)."));
    });

    // --- the four plots ------------------------------------------------------------------
    let mk = mhz(s.freqs[app.marker]);
    let h = ((ui.available_height() - 70.0) / 2.0).max(120.0);
    let z0 = app.z0;
    let reference = app.reference.clone();
    let mut clicked: Option<f64> = None;
    let vmark = |p: &mut PlotUi| p.vline(VLine::new("marker", mk).color(Color32::from_rgb(255, 180, 0)).width(1.0));
    ui.columns(2, |cols| {
        clicked = clicked.or(freq_plot(&mut cols[0], "swr", Some("SWR"), h, (Some(1.0), Some(3.0)), |p| {
            p.line(line("SWR", &s.freqs, |i| swr(s.s11[i]).min(10.0), BLUE));
            if let Some(r) = &reference {
                p.line(line("ref", &r.freqs, |i| swr(r.s11[i]).min(10.0), Color32::from_gray(140)));
            }
            vmark(p);
        }));
        cols[1].label(RichText::new(t("Smith chart")).strong());
        let side = h.min(cols[1].available_width());
        smith(&mut cols[1], side, Some(&s), reference.as_ref(), app.marker);
    });
    ui.columns(2, |cols| {
        clicked = clicked.or(freq_plot(&mut cols[0], "rx", Some(t("R (green) and X (red), Ω")), h, (Some(-50.0), Some(150.0)), |p| {
            p.line(line("R", &s.freqs, |i| impedance(s.s11[i], z0).0.clamp(-500.0, 500.0), Color32::from_rgb(120, 220, 120)));
            p.line(line("X", &s.freqs, |i| impedance(s.s11[i], z0).1.clamp(-500.0, 500.0), Color32::from_rgb(255, 120, 120)));
            vmark(p);
        }));
        clicked = clicked.or(freq_plot(&mut cols[1], "db", Some(t("S11 (blue) and S21 (orange), dB")), h, (Some(-60.0), Some(0.0)), |p| {
            p.line(line("S11", &s.freqs, |i| mag_db(s.s11[i]), BLUE));
            p.line(line("S21", &s.freqs, |i| mag_db(s.s21[i]), Color32::from_rgb(255, 160, 80)));
            vmark(p);
        }));
    });
    if let Some(f) = clicked {
        if let Some(i) = (0..n).min_by(|&a, &b| (mhz(s.freqs[a]) - f).abs().partial_cmp(&(mhz(s.freqs[b]) - f).abs()).unwrap()) {
            app.marker = i;
        }
    }
}
