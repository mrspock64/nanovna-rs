//! Tune Mode: live SWR while you adjust an antenna, with the dip drawn against frequency.
use super::diagram::{self, End};
use super::i18n::{t, tf};
use super::widgets::{self, Strip};
use super::{pick, App, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, Pos2, RichText, Stroke};
use egui_plot::{HLine, Line, Plot, PlotPoints, VLine};
use nanovna::bands::BANDS;
use nanovna::calc::{impedance, return_loss_db};
use nanovna::complex::C;
use nanovna::vna::swr;
use nanovna::Sweep;
use std::collections::VecDeque;
use std::time::Instant;

const HISTORY: usize = 300;
/// Odd, so the middle point is exactly the target frequency.
pub const POINTS: usize = 21;

pub struct State {
    pub history: VecDeque<f64>,
    /// Frequency of the lowest SWR in each sweep: shows the resonance moving while you trim.
    pub res_hist: VecDeque<f64>,
    /// The latest sweep: (MHz, SWR).
    pub curve: Vec<(f64, f64)>,
    pub best: f64,
    pub gamma: Option<C>,
    pub calibrated: bool,
    pub help: bool,
    pub beep: bool,
    pub beeper: super::sound::Beeper,
    /// Developer aid (NANOVNA_TUNE_DEMO): a made-up antenna whose resonance drifts.
    pub demo: bool,
    updates: u64,
    since: Instant,
}

impl Default for State {
    fn default() -> Self {
        Self { history: VecDeque::new(), res_hist: VecDeque::new(), curve: Vec::new(), best: f64::INFINITY, gamma: None, calibrated: false, help: false, beep: false, beeper: Default::default(), demo: false, updates: 0, since: Instant::now() }
    }
}

impl State {
    pub fn reset(&mut self) {
        let (help, demo, beep) = (self.help, self.demo, self.beep);
        let beeper = std::mem::take(&mut self.beeper);
        *self = State::default();
        self.help = help;
        self.demo = demo;
        self.beep = beep;
        self.beeper = beeper;
    }
    fn rate(&self) -> f64 {
        self.updates as f64 / self.since.elapsed().as_secs_f64().max(0.001)
    }
    fn swr(&self) -> Option<f64> {
        self.gamma.map(swr)
    }
    fn lowest_idx(&self) -> Option<usize> {
        (0..self.curve.len()).min_by(|&a, &b| self.curve[a].1.partial_cmp(&self.curve[b].1).unwrap())
    }
    /// Lowest point of the latest curve. The frequency is refined between the sweep points by
    /// fitting a parabola through the lowest point and its two neighbours, so the resonance
    /// moves smoothly instead of in steps of the sweep spacing.
    fn lowest(&self) -> Option<(f64, f64)> {
        let i = self.lowest_idx()?;
        let (x1, y1) = self.curve[i];
        if i == 0 || i + 1 >= self.curve.len() {
            return Some((x1, y1));
        }
        let ((x0, y0), (x2, y2)) = (self.curve[i - 1], self.curve[i + 1]);
        let d = y0 - 2.0 * y1 + y2;
        if d <= 1e-9 {
            return Some((x1, y1));
        }
        let off = (0.5 * (y0 - y2) / d).clamp(-1.0, 1.0);
        Some((x1 + off * (x2 - x0) / 2.0, y1))
    }
    /// The stretch around the lowest point where SWR is under 2:1.
    fn usable(&self) -> Option<(f64, f64)> {
        let i = self.lowest_idx()?;
        if self.curve[i].1 > 2.0 {
            return None;
        }
        let (mut a, mut b) = (i, i);
        while a > 0 && self.curve[a - 1].1 <= 2.0 {
            a -= 1;
        }
        while b + 1 < self.curve.len() && self.curve[b + 1].1 <= 2.0 {
            b += 1;
        }
        Some((self.curve[a].0, self.curve[b].0))
    }
    /// Compare the latest few readings with the ones before them.
    fn trend(&self) -> Option<(&'static str, Color32)> {
        let n = self.history.len();
        if n < 14 {
            return None;
        }
        let avg = |a: usize, b: usize| self.history.iter().skip(a).take(b - a).sum::<f64>() / (b - a) as f64;
        let (now, before) = (avg(n - 4, n), avg(n - 14, n - 4));
        if now > 15.0 && before > 15.0 {
            return None; // far from any resonance the numbers just jitter
        }
        let rel = (now - before) / before;
        Some(if rel < -0.015 {
            (t("▼ getting better"), GREEN)
        } else if rel > 0.015 {
            (t("▲ getting worse"), RED)
        } else {
            (t("● steady"), Color32::from_gray(170))
        })
    }
}

pub fn on_sweep(app: &mut App, d: &Sweep) {
    if app.tune.demo {
        return; // demo mode feeds its own made-up sweeps
    }
    ingest(app, d);
}

fn ingest(app: &mut App, d: &Sweep) {
    let (c, name) = app.corrected(d);
    app.cal_in_use = name.clone();
    let n = c.s11.len();
    if n == 0 {
        return;
    }
    let g = c.s11[n / 2];
    let s = swr(g);
    let t = &mut app.tune;
    t.curve = c.freqs.iter().zip(&c.s11).map(|(&f, &g)| (f as f64 / 1e6, swr(g).min(10.0))).collect();
    t.gamma = Some(g);
    t.calibrated = name.is_some();
    t.updates += 1;
    t.best = t.best.min(s);
    if t.history.len() == HISTORY {
        t.history.pop_front();
        t.res_hist.pop_front();
    }
    t.history.push_back(s);
    if t.beep {
        t.beeper.beep(s);
    }
    if let Some((f, _)) = t.lowest() {
        t.res_hist.push_back(f);
    }
}

/// Developer aid: a made-up resonant antenna whose frequency wanders about the target.
pub fn demo_sweep(app: &App, a: u64, b: u64, n: usize) -> Sweep {
    let t = app.antenna.target_mhz;
    let time = app.tune_clock();
    let f0 = t * (1.0 + 0.012 * (time * 0.5).sin());
    let freqs: Vec<u64> = (0..n).map(|i| a + ((b - a) as f64 * i as f64 / (n - 1) as f64).round() as u64).collect();
    let s11 = freqs
        .iter()
        .map(|&f| {
            let x = (f as f64 / 1e6 - f0) / f0;
            let z = C::new(48.0, 3500.0 * x);
            (z - C::new(50.0, 0.0)) / (z + C::new(50.0, 0.0))
        })
        .collect();
    Sweep { freqs, s11, s21: vec![C::ZERO; n] }
}

fn gauge(ui: &mut egui::Ui, value: Option<f64>, best: f64) {
    let (resp, p) = ui.allocate_painter(egui::vec2(ui.available_width(), 46.0), egui::Sense::hover());
    let r = resp.rect.shrink2(egui::vec2(10.0, 4.0)).with_max_y(resp.rect.bottom() - 18.0);
    let pos = |s: f64| r.left() + (s.clamp(1.0, 5.0).ln() / 5f64.ln()) as f32 * r.width();
    for (a, b, col) in [
        (1.0, 1.5, GREEN),
        (1.5, 2.0, Color32::from_rgb(170, 210, 90)),
        (2.0, 3.0, AMBER),
        (3.0, 5.0, RED),
    ] {
        p.rect_filled(egui::Rect::from_min_max(Pos2::new(pos(a), r.top() + 6.0), Pos2::new(pos(b), r.bottom() - 4.0)), 2.0, col.gamma_multiply(0.55));
    }
    for s in [1.0, 1.5, 2.0, 3.0, 5.0] {
        p.text(Pos2::new(pos(s), r.bottom() + 10.0), egui::Align2::CENTER_CENTER, format!("{s}"), egui::FontId::proportional(13.0), Color32::from_gray(170));
    }
    if best.is_finite() {
        let x = pos(best);
        p.line_segment([Pos2::new(x, r.top() + 2.0), Pos2::new(x, r.bottom())], Stroke::new(2.0, Color32::WHITE));
    }
    if let Some(v) = value {
        let x = pos(v);
        p.add(egui::Shape::convex_polygon(
            vec![Pos2::new(x, r.top() + 10.0), Pos2::new(x - 8.0, r.top() - 2.0), Pos2::new(x + 8.0, r.top() - 2.0)],
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if app.antenna.target_mhz == 0.0 {
        let i = BANDS.iter().position(|b| b.name == "20m").unwrap_or(0);
        pick::select_band(app, i);
        app.request_tune();
    }
    if app.tune.demo {
        let (a, b, n) = app.tune_span();
        let d = demo_sweep(app, a, b, n);
        ingest(app, &d);
        ui.ctx().request_repaint();
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.label(RichText::new(t("1. Pick the band and where in it you want to tune")).strong());
        let ch = pick::bar(app, ui);
        if ch.band || ch.target {
            app.tune.reset();
            app.request_tune();
        }
        ui.horizontal(|ui| {
            ui.label(t("Nudge"));
            for (label, d) in [("−10 kHz", -0.010), ("−1 kHz", -0.001), ("+1 kHz", 0.001), ("+10 kHz", 0.010)] {
                if ui.button(label).clicked() {
                    app.antenna.target_mhz = (app.antenna.target_mhz + d).clamp(0.05, 1500.0);
                    app.antenna.mode = None;
                    app.tune.reset();
                    app.request_tune();
                }
            }
        });
        ui.add_space(4.0);

        let target = app.antenna.target_mhz;
        let (a, b, _) = app.tune_span();
        let low = app.tune.lowest();
        let strip = Strip { range: (a as f64 / 1e6, b as f64 / 1e6), band: app.antenna.band, target, best: low.filter(|l| l.1 < 3.0).map(|l| l.0), usable: app.tune.usable() };
        if let Some(f) = widgets::band_strip(ui, &strip) {
            app.antenna.target_mhz = f;
            app.antenna.mode = None;
            app.tune.reset();
            app.request_tune();
        }
        ui.add_space(4.0);

        ui.label(RichText::new(t("2. Adjust the antenna and watch")).strong());
        let cur = app.tune.swr();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(250.0);
                widgets::swr_card(ui, &tf("SWR at {} MHz", vec![format!("{target:.4}")]), cur);
                gauge(ui, cur, app.tune.best);
            });
            ui.vertical(|ui| {
                if let Some((t, c)) = app.tune.trend() {
                    ui.label(RichText::new(t).size(26.0).color(c));
                } else if app.tune.history.len() < 14 {
                    ui.label(RichText::new(t("collecting readings…")).size(18.0).weak());
                } else {
                    ui.label(RichText::new(t("no resonance near this frequency")).size(18.0).weak());
                }
                ui.horizontal(|ui| {
                    if app.tune.best.is_finite() {
                        let b = app.tune.best;
                        ui.label(RichText::new(tf("Best so far: {}", vec![if b > 99.9 { ">99".to_string() } else { format!("{b:.2}") }])).size(18.0));
                    }
                    if ui.small_button(t("Reset best and graphs")).clicked() {
                        app.tune.reset();
                    }
                    ui.checkbox(&mut app.tune.beep, t("🔊 Beep: higher pitch = lower SWR"));
                });
                if let Some((f, s)) = low {
                    let (txt, col) = widgets::advice(s, f, target);
                    ui.add(egui::Label::new(RichText::new(txt).color(col)).wrap());
                }
                if let Some(g) = app.tune.gamma {
                    let (r, x) = impedance(g, app.z0);
                    ui.label(tf("Impedance {} {} j{} Ω   Return loss {} dB", vec![format!("{:.1}", r.clamp(-9999.0, 9999.0)), if x < 0.0 { "-" } else { "+" }.to_string(), format!("{:.1}", x.abs().min(9999.0)), format!("{:.1}", return_loss_db(g))]));
                }
                ui.small(tf("{} sweeps per second", vec![format!("{:.0}", app.tune.rate())]));
                if !app.tune.calibrated && !app.tune.demo {
                    ui.label(RichText::new(t("⚠ Not calibrated here. Fine for watching the trend, less exact for the number.")).color(AMBER));
                }
            });
        });
        let label = t(if app.tune.help { "▼ Hide the pictures" } else { "▶ Show how to connect and read the curve (pictures)" });
        ui.toggle_value(&mut app.tune.help, label);
        if app.tune.help {
            ui.horizontal_wrapped(|ui| {
                diagram::cable(ui, End::Antenna, t("Antenna on the S11 port (CH0)"), false);
            });
            widgets::tune_guide(ui);
        }
        ui.add_space(4.0);

        let h = ui.available_height().max(320.0);
        let w = ui.available_width();
        let (curve_w, side_w) = ((w * 0.58).floor(), (w * 0.42 - 12.0).floor());
        let seg = app.antenna.band.zip(app.antenna.mode).and_then(|(b, m)| BANDS[b].segment(m));
        let curve: PlotPoints = app.tune.curve.iter().map(|&(f, s)| [f, s]).collect();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(t("SWR across the band, live (the dip moves as you adjust)")).strong());
                Plot::new("tune_curve").width(curve_w).height(h - 26.0).allow_scroll(false).x_axis_label("MHz").include_y(1.0).include_y(4.0).show(ui, |p| {
                    p.hline(HLine::new("2:1", 2.0).color(Color32::from_gray(130)).width(1.0));
                    if let Some((x, z)) = seg {
                        let violet = Color32::from_rgb(170, 120, 230);
                        p.vline(VLine::new("segment start", x).color(violet).width(1.0));
                        p.vline(VLine::new("segment end", z).color(violet).width(1.0));
                    }
                    p.vline(VLine::new("target", target).color(Color32::from_rgb(255, 180, 0)).width(1.8));
                    if let Some((f, _)) = low {
                        p.vline(VLine::new("lowest", f).color(GREEN).width(1.0));
                    }
                    p.line(Line::new("SWR", curve).color(BLUE).width(2.2));
                });
            });
            ui.vertical(|ui| {
                ui.set_width(side_w);
                ui.label(RichText::new(t("SWR at the target over time")).strong());
                let pts: PlotPoints = app.tune.history.iter().enumerate().map(|(i, &s)| [i as f64, s.min(10.0)]).collect();
                Plot::new("tune_hist").width(side_w).height((h - 56.0) / 2.0).allow_scroll(false).allow_zoom(false).allow_drag(false).show_axes([false, true]).include_y(1.0).include_y(3.0).show(ui, |p| {
                    p.hline(HLine::new("2:1", 2.0).color(Color32::from_gray(120)).width(1.0));
                    p.line(Line::new("SWR", pts).color(BLUE).width(2.0));
                });
                ui.label(RichText::new(t("Resonance over time (MHz), aim for the amber line")).strong());
                let res: PlotPoints = app.tune.res_hist.iter().enumerate().map(|(i, &f)| [i as f64, f]).collect();
                Plot::new("tune_res").width(side_w).height((h - 56.0) / 2.0).allow_scroll(false).allow_zoom(false).allow_drag(false).show_axes([false, true]).y_axis_label("MHz").include_y(target).show(ui, |p| {
                    p.hline(HLine::new("target", target).color(Color32::from_rgb(255, 180, 0)).width(1.5));
                    p.line(Line::new("resonance", res).color(GREEN).width(2.0));
                });
            });
        });
    });
}
