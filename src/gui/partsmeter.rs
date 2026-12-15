//! Parts Meter: inductance, capacitance, Q and self-resonance of a loose coil or capacitor.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::{App, AMBER, BLUE, GREEN};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{Line, Plot, PlotPoints, VLine};
use nanovna::calc::impedance;
use nanovna::parts::{self, Kind, Reading};
use nanovna::Sweep;

pub const TAG: u64 = 2500;
const POINTS: usize = 101;
const PRESETS: &[f64] = &[1.0, 3.5, 7.0, 10.0, 14.0, 28.0, 50.0];

pub struct State {
    pub freq_mhz: f64,
    pub busy: bool,
    pub msg: String,
    /// Frequencies (Hz), R and X of the part, and whether the numbers were calibrated.
    pub data: Option<(Vec<u64>, Vec<f64>, Vec<f64>, bool)>,
}

impl Default for State {
    fn default() -> Self {
        Self { freq_mhz: 7.0, busy: false, msg: String::new(), data: None }
    }
}

impl State {
    fn span(&self) -> (u64, u64) {
        (((self.freq_mhz / 3.0).max(0.05) * 1e6).round() as u64, ((self.freq_mhz * 3.0).min(1500.0) * 1e6).round() as u64)
    }

    /// Developer aid: a 4.7 uH coil with 7 pF across it and a little loss.
    pub fn demo(&mut self) {
        self.freq_mhz = 10.0;
        let (a, b) = self.span();
        let freqs: Vec<u64> = (0..POINTS as u64).map(|i| a + (b - a) * i / (POINTS as u64 - 1)).collect();
        let (l, c) = (4.7e-6, 7e-12);
        let (mut rs, mut xs) = (Vec::new(), Vec::new());
        for &f in &freqs {
            let w = 2.0 * std::f64::consts::PI * f as f64;
            let r_s = 0.9 * (1.0 + f as f64 / 10e6);
            let x = w * l / (1.0 - w * w * l * c);
            rs.push(r_s / (1.0 - w * w * l * c).powi(2));
            xs.push(x);
        }
        self.data = Some((freqs, rs, xs, true));
    }
}

fn measure(app: &mut App) {
    let (a, b) = app.parts.span();
    app.send(Cmd::Cancel);
    app.send(Cmd::Once { start: a, stop: b, points: POINTS, avg: 2, tag: TAG });
    app.parts.busy = true;
    app.parts.msg.clear();
}

pub fn on_measure(app: &mut App, d: Sweep) {
    app.parts.busy = false;
    let (s, cal) = app.corrected(&d);
    let (mut rs, mut xs) = (Vec::new(), Vec::new());
    for g in &s.s11 {
        let (r, x) = impedance(*g, 50.0);
        rs.push(if r.is_finite() { r } else { 1e6 });
        xs.push(if x.is_finite() { x } else { 0.0 });
    }
    app.parts.data = Some((s.freqs, rs, xs, cal.is_some()));
}

fn at(freqs: &[u64], v: &[f64], f: f64) -> Option<f64> {
    if freqs.len() < 2 || f < freqs[0] as f64 || f > *freqs.last()? as f64 {
        return None;
    }
    let i = freqs.partition_point(|&x| (x as f64) < f).clamp(1, freqs.len() - 1);
    let (f0, f1) = (freqs[i - 1] as f64, freqs[i] as f64);
    let t = if f1 > f0 { (f - f0) / (f1 - f0) } else { 0.0 };
    Some(v[i - 1] * (1.0 - t) + v[i] * t)
}

fn fmt_l(l: f64) -> String {
    if l < 1e-6 { format!("{:.1} nH", l * 1e9) } else { format!("{:.2} µH", l * 1e6) }
}

fn fmt_c(c: f64) -> String {
    if c < 1e-9 { format!("{:.1} pF", c * 1e12) } else { format!("{:.2} nF", c * 1e9) }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        ui.label(RichText::new(t("1. Connect the part")).strong());
        ui.label(RichText::new(t("Put the coil or capacitor straight across the S11 connector (CH0, the right-hand one), between the centre pin and the shell, with the shortest leads you can. Calibrate at that connector first for good numbers. CH1 is not used.")).weak());
        ui.add_space(4.0);
        ui.label(RichText::new(t("2. Pick the frequency you care about")).strong());
        ui.horizontal_wrapped(|ui| {
            for &f in PRESETS {
                if ui.selectable_label((app.parts.freq_mhz - f).abs() < 1e-9, format!("{f} MHz")).clicked() {
                    app.parts.freq_mhz = f;
                }
            }
            ui.add(egui::DragValue::new(&mut app.parts.freq_mhz).range(0.2..=500.0).speed(0.1).suffix(" MHz").max_decimals(3));
        });
        ui.horizontal(|ui| {
            let idle = app.connected() && !app.parts.busy;
            if ui.add_enabled(idle, egui::Button::new(RichText::new(t("Measure the part")).size(16.0)).min_size(egui::vec2(190.0, 34.0))).clicked() {
                measure(app);
            }
            if app.parts.busy {
                ui.spinner();
                ui.label(t("Measuring…"));
            } else if !app.connected() {
                ui.label(RichText::new(t("Connect the analyzer to measure.")).color(AMBER));
            }
        });
        ui.add_space(8.0);

        let Some((freqs, rs, xs, cal)) = app.parts.data.clone() else {
            ui.label(RichText::new(t("No measurement yet.")).weak());
            return;
        };
        let f = app.parts.freq_mhz * 1e6;
        let (Some(r), Some(x)) = (at(&freqs, &rs, f), at(&freqs, &xs, f)) else {
            ui.label(RichText::new(t("The measurement does not cover this frequency. Measure again.")).color(AMBER));
            return;
        };
        let rd: Reading = parts::reading(f, r, x);
        ui.label(RichText::new(t("3. Result")).strong());
        if !cal {
            ui.label(RichText::new(t("⚠ measured without calibration: the numbers can be off.")).color(AMBER));
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                egui::Frame::group(ui.style()).inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.vertical(|ui| {
                        match rd.kind {
                            Kind::Inductor(l) => {
                                ui.label(RichText::new(t("Coil (inductor)")).color(BLUE));
                                ui.label(RichText::new(fmt_l(l)).size(40.0).strong());
                            }
                            Kind::Capacitor(c) => {
                                ui.label(RichText::new(t("Capacitor")).color(BLUE));
                                ui.label(RichText::new(fmt_c(c)).size(40.0).strong());
                            }
                            Kind::Resistive => {
                                ui.label(RichText::new(t("Mostly resistive here")).color(AMBER));
                                ui.label(RichText::new(format!("{:.1} Ω", r)).size(40.0).strong());
                            }
                        }
                        ui.label(tf("at {} MHz", vec![format!("{:.3}", f / 1e6)]));
                        ui.add_space(4.0);
                        egui::Grid::new("part_nums").spacing([12.0, 4.0]).show(ui, |ui| {
                            ui.label(RichText::new(t("Resistance (loss)")).weak());
                            ui.label(format!("{:.2} Ω", r));
                            ui.end_row();
                            ui.label(RichText::new(t("Reactance")).weak());
                            ui.label(format!("{}{:.1} Ω", if x < 0.0 { "−" } else { "+" }, x.abs()));
                            ui.end_row();
                            if !matches!(rd.kind, Kind::Resistive) {
                                ui.label(RichText::new("Q").weak());
                                ui.label(RichText::new(if rd.q > 9999.0 { ">9999".into() } else { format!("{:.0}", rd.q) }).strong());
                                ui.end_row();
                            }
                        });
                        if let Some(srf) = parts::self_resonance(&freqs, &xs) {
                            ui.add_space(4.0);
                            ui.label(RichText::new(tf("Self-resonance near {} MHz", vec![format!("{:.2}", srf / 1e6)])).color(GREEN));
                            ui.add(egui::Label::new(RichText::new(t("Use a coil well below its self-resonance. Close to it the value you read is not the real inductance.")).small().weak()).wrap());
                        } else if matches!(rd.kind, Kind::Inductor(_)) {
                            ui.add(egui::Label::new(RichText::new(t("No self-resonance in the measured range, so the coil behaves like a coil here.")).small().weak()).wrap());
                        }
                    });
                });
            });
            ui.vertical(|ui| {
                ui.label(RichText::new(t("R (green) and X (red), Ω")).strong());
                let clip = |v: f64| v.clamp(-1500.0, 1500.0);
                let rp: PlotPoints = freqs.iter().zip(&rs).map(|(&f, &r)| [f as f64 / 1e6, clip(r)]).collect();
                let xp: PlotPoints = freqs.iter().zip(&xs).map(|(&f, &x)| [f as f64 / 1e6, clip(x)]).collect();
                Plot::new("parts_plot").height(ui.available_height().max(360.0)).allow_scroll(false).x_axis_label("MHz").y_axis_label("Ω").show(ui, |p| {
                    p.vline(VLine::new(t("your frequency"), f / 1e6).color(Color32::from_gray(120)).width(1.0));
                    p.line(Line::new("R", rp).color(Color32::from_rgb(120, 220, 120)).width(2.0));
                    p.line(Line::new("X", xp).color(Color32::from_rgb(255, 100, 100)).width(2.0));
                });
            });
        });
    });
}
