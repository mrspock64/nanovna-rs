//! Match Helper: which coil and capacitor bring an antenna to 50 ohm.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::{App, AMBER, BLUE, GREEN};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Stroke};
use nanovna::calc::impedance;
use nanovna::complex::C;
use nanovna::matching::{self, Layout, Part, Solution};
use nanovna::vna::swr;
use nanovna::Sweep;

pub const TAG: u64 = 2400;
const POINTS: usize = 21;

pub struct State {
    pub freq_mhz: f64,
    pub r: f64,
    pub x: f64,
    pub busy: bool,
    pub msg: String,
    pub calibrated: Option<bool>,
}

impl Default for State {
    fn default() -> Self {
        Self { freq_mhz: 7.1, r: 25.0, x: 0.0, busy: false, msg: String::new(), calibrated: None }
    }
}

impl State {
    fn span(&self) -> (u64, u64) {
        let w = (self.freq_mhz * 0.04).max(0.02);
        (((self.freq_mhz - w / 2.0).max(0.01) * 1e6).round() as u64, ((self.freq_mhz + w / 2.0) * 1e6).round() as u64)
    }
}

fn measure(app: &mut App) {
    let (a, b) = app.matcher.span();
    app.send(Cmd::Cancel);
    app.send(Cmd::Once { start: a, stop: b, points: POINTS, avg: 3, tag: TAG });
    app.matcher.busy = true;
    app.matcher.msg.clear();
}

fn take(app: &mut App, s: &Sweep, cal: bool) {
    let mid = s.s11.len() / 2;
    let (r, x) = impedance(s.s11[mid], 50.0);
    if r.is_finite() && x.is_finite() {
        app.matcher.r = (r.max(0.1) * 10.0).round() / 10.0;
        app.matcher.x = (x * 10.0).round() / 10.0;
        app.matcher.calibrated = Some(cal);
        app.matcher.freq_mhz = s.freqs[mid] as f64 / 1e6;
    }
}

pub fn on_measure(app: &mut App, d: Sweep) {
    app.matcher.busy = false;
    if d.freqs.len() < 3 {
        return;
    }
    let (s, cal) = app.corrected(&d);
    take(app, &s, cal.is_some());
}

fn fmt_part(p: Part) -> String {
    match p {
        Part::L(l) => {
            if l < 1e-6 {
                let n = l * 1e9;
                format!("{} nH", if n >= 100.0 { format!("{n:.0}") } else { format!("{n:.1}") })
            } else {
                format!("{:.2} µH", l * 1e6)
            }
        }
        Part::C(c) => {
            if c < 1e-9 {
                let p = c * 1e12;
                format!("{} pF", if p >= 100.0 { format!("{p:.0}") } else { format!("{p:.1}") })
            } else {
                format!("{:.2} nF", c * 1e9)
            }
        }
    }
}

fn part_name(p: Part) -> &'static str {
    if p.is_coil() { t("coil") } else { t("capacitor") }
}

fn letter(p: Part) -> &'static str {
    if p.is_coil() { "L" } else { "C" }
}

/// The two parts in place, from the radio on the left to the antenna on the right.
fn draw(ui: &mut egui::Ui, s: &Solution) {
    let (resp, p) = ui.allocate_painter(egui::vec2(400.0, 128.0), egui::Sense::hover());
    let r = resp.rect;
    let line = Stroke::new(2.0, Color32::from_gray(180));
    let y = r.top() + 44.0;
    let gy = r.bottom() - 14.0;
    let (xr, xa) = (r.left() + 34.0, r.right() - 30.0);
    p.text(Pos2::new(xr - 4.0, y + 24.0), Align2::CENTER_CENTER, t("Radio"), FontId::proportional(13.0), Color32::from_gray(170));
    p.text(Pos2::new(xa + 4.0, y + 24.0), Align2::CENTER_CENTER, t("Antenna"), FontId::proportional(13.0), Color32::from_gray(170));
    p.circle_filled(Pos2::new(xr, y), 5.0, BLUE);
    p.circle_filled(Pos2::new(xa, y), 5.0, GREEN);
    let (series_x, shunt_x) = match s.layout {
        Layout::ShuntAtAntenna => (r.left() + 110.0, r.left() + 270.0),
        Layout::SeriesAtAntenna => (r.left() + 270.0, r.left() + 120.0),
    };
    let wire = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], line);
    };
    // main wire, broken by the series box when there is one
    match s.series {
        Some(part) => {
            let (a, b) = (series_x - 30.0, series_x + 30.0);
            wire(Pos2::new(xr, y), Pos2::new(a, y));
            wire(Pos2::new(b, y), Pos2::new(xa, y));
            let bx = Rect::from_min_max(Pos2::new(a, y - 12.0), Pos2::new(b, y + 12.0));
            p.rect_filled(bx, 4.0, Color32::from_rgb(60, 66, 80));
            p.rect_stroke(bx, 4.0, Stroke::new(1.5, Color32::from_gray(200)), egui::StrokeKind::Inside);
            p.text(bx.center(), Align2::CENTER_CENTER, letter(part), FontId::proportional(15.0), Color32::WHITE);
            p.text(Pos2::new(series_x, y - 24.0), Align2::CENTER_CENTER, fmt_part(part), FontId::proportional(14.0), Color32::from_rgb(255, 190, 110));
        }
        None => wire(Pos2::new(xr, y), Pos2::new(xa, y)),
    }
    if let Some(part) = s.shunt {
        wire(Pos2::new(shunt_x, y), Pos2::new(shunt_x, y + 14.0));
        let bx = Rect::from_min_max(Pos2::new(shunt_x - 12.0, y + 14.0), Pos2::new(shunt_x + 12.0, y + 50.0));
        p.rect_filled(bx, 4.0, Color32::from_rgb(60, 66, 80));
        p.rect_stroke(bx, 4.0, Stroke::new(1.5, Color32::from_gray(200)), egui::StrokeKind::Inside);
        p.text(bx.center(), Align2::CENTER_CENTER, letter(part), FontId::proportional(15.0), Color32::WHITE);
        wire(Pos2::new(shunt_x, y + 50.0), Pos2::new(shunt_x, gy));
        p.line_segment([Pos2::new(shunt_x - 14.0, gy), Pos2::new(shunt_x + 14.0, gy)], Stroke::new(2.5, Color32::from_gray(190)));
        p.text(Pos2::new(shunt_x + 20.0, y + 32.0), Align2::LEFT_CENTER, fmt_part(part), FontId::proportional(14.0), Color32::from_rgb(255, 190, 110));
    }
    p.circle_filled(Pos2::new(shunt_x, y), 3.0, Color32::from_gray(200));
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        ui.label(RichText::new(t("1. The antenna's impedance")).strong());
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Frequency"));
            ui.add(egui::DragValue::new(&mut app.matcher.freq_mhz).range(0.1..=1400.0).speed(0.01).suffix(" MHz").max_decimals(3));
            ui.label("R");
            ui.add(egui::DragValue::new(&mut app.matcher.r).range(0.1..=5000.0).speed(0.5).suffix(" Ω").max_decimals(1));
            ui.label("X");
            ui.add(egui::DragValue::new(&mut app.matcher.x).range(-5000.0..=5000.0).speed(0.5).suffix(" Ω").max_decimals(1));
        });
        ui.horizontal_wrapped(|ui| {
            let idle = app.connected() && !app.matcher.busy;
            if ui.add_enabled(idle, egui::Button::new(RichText::new(t("Measure the antenna now")).size(15.0))).clicked() {
                measure(app);
            }
            if app.matcher.busy {
                ui.spinner();
                ui.label(t("Measuring…"));
            } else if !app.connected() {
                ui.label(RichText::new(t("Not connected: type the numbers in yourself, or connect to measure.")).color(AMBER));
            }
            if let Some(s) = app.sweep.clone() {
                let f = app.matcher.freq_mhz * 1e6;
                let covers = s.freqs.first().is_some_and(|&a| a as f64 <= f) && s.freqs.last().is_some_and(|&b| b as f64 >= f);
                if covers && ui.button(t("Use the latest Antenna Check sweep")).clicked() {
                    let i = s.freqs.partition_point(|&x| (x as f64) < f).min(s.freqs.len() - 1);
                    let (r, x) = impedance(s.s11[i], 50.0);
                    if r.is_finite() && x.is_finite() {
                        app.matcher.r = (r.max(0.1) * 10.0).round() / 10.0;
                        app.matcher.x = (x * 10.0).round() / 10.0;
                        app.matcher.calibrated = Some(app.cal_in_use.is_some());
                    }
                }
            }
        });
        match app.matcher.calibrated {
            Some(true) => {
                ui.label(RichText::new(t("✔ measured with calibration")).color(GREEN));
            }
            Some(false) => {
                ui.label(RichText::new(t("⚠ measured without calibration: the numbers can be off. Calibrate first for a trustworthy match.")).color(AMBER));
            }
            None => {}
        }
        ui.label(RichText::new(t("Measure at the antenna end of the feedline, or calibrate at the end of the feedline. Then the parts belong at that end too.")).weak());
        ui.add_space(8.0);

        let (r, x, f) = (app.matcher.r, app.matcher.x, app.matcher.freq_mhz * 1e6);
        let g = (C::new(r, x) - C::new(50.0, 0.0)) / (C::new(r, x) + C::new(50.0, 0.0));
        ui.label(RichText::new(tf("Now: {} Ω, SWR {}", vec![format!("{r:.1} {}j{:.1}", if x < 0.0 { "−" } else { "+" }, x.abs()), format!("{:.2}", swr(g).min(99.9))])).size(17.0));
        ui.add_space(6.0);

        ui.label(RichText::new(t("2. Parts that match it to 50 Ω")).strong());
        let sols = matching::solve(r, x, 50.0, f);
        if sols.is_empty() {
            ui.label(RichText::new(t("No answer for these numbers.")).color(AMBER));
            return;
        }
        if sols.iter().all(|s| s.series.is_none() && s.shunt.is_none()) {
            ui.label(RichText::new(t("✔ Already a good match: no parts needed.")).color(GREEN).size(17.0));
            return;
        }
        let q = matching::q(r, x, 50.0);
        ui.horizontal_wrapped(|ui| {
            for (k, s) in sols.iter().enumerate() {
                egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(410.0);
                    ui.vertical(|ui| {
                        let kind = match s.lowpass() {
                            Some(true) => t("low-pass: also keeps harmonics down"),
                            Some(false) => t("high-pass: lets harmonics through, blocks low frequencies"),
                            None => "",
                        };
                        ui.label(RichText::new(tf("Solution {}", vec![(k + 1).to_string()])).strong().color(BLUE));
                        if !kind.is_empty() {
                            ui.label(RichText::new(kind).small().weak());
                        }
                        draw(ui, s);
                        let line = |ui: &mut egui::Ui, what: &str, p: Option<Part>| {
                            ui.label(match p {
                                Some(p) => RichText::new(format!("{what}: {} {}", part_name(p), fmt_part(p))).size(15.0),
                                None => RichText::new(format!("{what}: {}", t("not needed"))).weak(),
                            });
                        };
                        line(ui, t("In the line (series)"), s.series);
                        line(ui, t("To ground (shunt)"), s.shunt);
                    });
                });
            }
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(tf("Q of the match is about {}. A higher Q gives a narrower match and parts that matter more. Use the nearest standard values, then trim with the analyzer: measure again with the parts in place.", vec![format!("{q:.1}")])).small().weak()).wrap());
    });
}
