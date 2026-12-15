//! Cable Check: length, loss and faults of a coax cable, from one sweep.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::diagram::{self, End};
use super::{App, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{Line, Plot, PlotPoints, VLine};
use nanovna::cable::{self, Analysis, FarEnd, CABLES};
use nanovna::tdr::{self, Kind, TdrSpec};
use nanovna::Sweep;

pub const TAG: u64 = 2000;

pub struct State {
    pub cable_idx: usize,
    pub vf: f64,
    pub max_len: f64,
    pub known_len: f64,
    pub measuring: bool,
    pub msg: String,
    /// The measured data is kept, so a changed velocity factor re-reads it at once.
    pub data: Option<(Sweep, TdrSpec)>,
    pub analysis: Option<Analysis>,
    /// Show the connection pictures. Closes by itself once there is a result.
    pub help: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { cable_idx: 0, vf: CABLES[0].vf, max_len: 30.0, known_len: 10.0, measuring: false, msg: String::new(), data: None, analysis: None, help: true }
    }
}

impl State {
    fn reanalyze(&mut self) {
        self.analysis = None;
        let Some((s, _)) = &self.data else { return };
        match cable::analyze(&s.freqs, &s.s11, self.vf) {
            Ok(a) => {
                self.msg.clear();
                self.analysis = Some(a)
            }
            Err(e) => self.msg = format!("{e:#}"),
        }
    }

    /// Developer aid: a made-up 12.3 m RG-58 with a bad connector at 4.1 m.
    pub fn demo(&mut self) {
        let spec = tdr::spec_for_range(self.max_len, self.vf);
        let (a, b) = tdr::synth(spec, self.vf, &[(4.1, -0.12), (12.3, 0.85)]);
        let n = a.len();
        self.help = false;
        self.data = Some((Sweep { freqs: a, s11: b, s21: vec![nanovna::complex::C::ZERO; n] }, spec));
        self.reanalyze();
    }
}

pub fn start(app: &mut App) {
    if !app.connected() {
        return;
    }
    let spec = tdr::spec_for_range(app.cable.max_len, app.cable.vf);
    app.send(Cmd::Cancel);
    app.send(Cmd::Once { start: spec.start(), stop: spec.stop(), points: spec.points, avg: 3, tag: TAG });
    app.cable.measuring = true;
    app.cable.msg.clear();
}

pub fn on_measure(app: &mut App, d: Sweep) {
    let spec = tdr::spec_for_range(app.cable.max_len, app.cable.vf);
    app.cable.measuring = false;
    app.cable.data = Some((d, spec));
    app.cable.reanalyze();
    app.cable.help = false;
}

fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(300.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(title).strong().size(15.0));
            ui.add_space(4.0);
            add(ui);
        });
    });
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        ui.label(RichText::new(t("1. Describe the cable")).strong());
        ui.horizontal(|ui| {
            ui.label(t("Cable type"));
            let cur = if app.cable.cable_idx < CABLES.len() { CABLES[app.cable.cable_idx].name } else { t("Other (set the factor)") };
            egui::ComboBox::from_id_salt("cabletype").width(190.0).selected_text(cur).show_ui(ui, |ui| {
                for (i, c) in CABLES.iter().enumerate() {
                    if ui.selectable_label(app.cable.cable_idx == i, c.name).clicked() {
                        app.cable.cable_idx = i;
                        app.cable.vf = c.vf;
                        app.cable.reanalyze();
                    }
                }
            });
            ui.add_space(10.0);
            ui.label(t("Velocity factor"));
            let r = ui.add(egui::DragValue::new(&mut app.cable.vf).range(0.30..=1.0).speed(0.002).fixed_decimals(3));
            if r.changed() {
                app.cable.cable_idx = CABLES.len();
                app.cable.reanalyze();
            }
            ui.add_space(10.0);
            ui.label(t("Longest cable you expect"));
            ui.add(egui::DragValue::new(&mut app.cable.max_len).range(1.0..=200.0).speed(0.5).suffix(" m"));
        });
        ui.label(RichText::new(t("The velocity factor says how fast the signal travels in the cable. It is on the datasheet; the numbers above are typical. Length is only as exact as this factor.")).small().weak());
        ui.add_space(8.0);

        ui.label(RichText::new(t("2. Connect and measure")).strong());
        ui.label(t("Screw the cable onto the S11 port (CH0, the right-hand connector). CH1 is not used."));
        let label = t(if app.cable.help { "▼ Hide the connection pictures" } else { "▶ Show how to connect (pictures)" });
        ui.toggle_value(&mut app.cable.help, label);
        if app.cable.help {
            ui.horizontal_wrapped(|ui| {
                diagram::cable(ui, End::Open, t("Length and loss: far end open"), true);
                diagram::cable(ui, End::Short, t("Or far end shorted"), true);
                diagram::cable(ui, End::Antenna, t("Faults only: any far end"), false);
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can = app.connected() && !app.cable.measuring;
            if ui.add_enabled(can, egui::Button::new(RichText::new(t("Measure cable")).size(18.0)).min_size(egui::vec2(180.0, 36.0))).clicked() {
                start(app);
            }
            if app.cable.measuring {
                ui.spinner();
                ui.label(t("Measuring…"));
            } else if !app.connected() {
                ui.label(RichText::new(t("Connect the analyzer to measure.")).color(AMBER));
            }
        });
        if !app.cable.msg.is_empty() {
            ui.label(RichText::new(app.cable.msg.clone()).color(RED));
        }
        ui.add_space(8.0);

        let Some(an) = &app.cable.analysis else {
            if app.cable.data.is_none() {
                ui.label(RichText::new(t("No measurement yet.")).weak());
            }
            return;
        };
        let spec = app.cable.data.as_ref().map(|d| d.1).unwrap();
        let vf = app.cable.vf;
        let range = spec.range_m(vf);
        let mut set_vf = None;

        ui.label(RichText::new(t("3. Result")).strong());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            card(ui, t("Length"), |ui| match (&an.fit, an.end) {
                (Some(f), Some(e)) => {
                    ui.label(RichText::new(format!("{:.2} m", f.length_m)).size(40.0).color(BLUE));
                    let far = match f.far_end {
                        FarEnd::Open => t("far end open"),
                        FarEnd::Short => t("far end shorted"),
                    };
                    ui.label(tf("{}, reflection {} %", vec![far.to_string(), format!("{:.0}", e.rho.abs() * 100.0)]));
                    if f.rms_rad > 0.3 {
                        ui.label(RichText::new(t("Uncertain: the far end does not look open or shorted.")).color(AMBER));
                    }
                    if f.length_m > range * 0.9 {
                        ui.label(RichText::new(t("Close to the limit. Raise \"Longest cable\" and measure again.")).color(AMBER));
                    }
                }
                _ => {
                    ui.label(RichText::new(t("No clear end")).size(22.0).color(AMBER));
                    ui.add(egui::Label::new(t("The cable may be longer than \"Longest cable\", or the far end is perfectly terminated. Leave it open and try again.")).wrap());
                }
            });
            card(ui, t("Loss (one way)"), |ui| match (&an.loss, &an.fit) {
                (Some(l), Some(f)) => {
                    egui::Grid::new("loss").spacing([16.0, 2.0]).show(ui, |ui| {
                        for fm in [14.0, 50.0, 144.0, 432.0, 1296.0] {
                            if fm <= spec.stop() as f64 / 1e6 {
                                let db = l.at_mhz(fm);
                                ui.label(format!("{fm:.0} MHz"));
                                ui.label(RichText::new(format!("{db:.2} dB")).strong());
                                ui.label(RichText::new(format!("{:.1} dB / 100 m", db / f.length_m.max(0.01) * 100.0)).weak());
                                ui.end_row();
                            }
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(t("Compare with the datasheet. Much higher means water or damage. Faults on the cable make this less exact.")).small().weak()).wrap());
                }
                _ => {
                    ui.label(t("Not measurable. Needs an open or shorted far end."));
                }
            });
            card(ui, t("Faults along the cable"), |ui| {
                let faults: Vec<_> = an.events.iter().filter(|e| an.end.is_none_or(|x| (x.dist_m - e.dist_m).abs() > 1e-9)).collect();
                if faults.is_empty() {
                    ui.label(RichText::new(t("✔ No faults found")).color(GREEN));
                }
                for e in faults {
                    let (what, col) = match e.kind {
                        Kind::High => (t("impedance up: a break, a loose or corroded connector"), AMBER),
                        Kind::Low => (t("impedance down: a crushed or wet section, a short, a T-piece"), BLUE),
                    };
                    ui.add(egui::Label::new(RichText::new(tf("At {} m: {}", vec![format!("{:.2}", e.dist_m), what.to_string()])).color(col)).wrap());
                    ui.add(egui::Label::new(RichText::new(tf("reflection {} %, the line after it measures {} ohm", vec![format!("{:+.0}", e.rho * 100.0), format!("{:.0}", e.z_after)])).small().weak()).wrap());
                }
                ui.label(RichText::new(tf("Detail: about {} m. Nearer faults blur together.", vec![format!("{:.2}", an.tdr.resolution_m)])).small().weak());
            });
        });
        ui.add_space(6.0);

        if let Some(f) = &an.fit {
            ui.horizontal(|ui| {
                ui.label(t("Know the real length?"));
                ui.add(egui::DragValue::new(&mut app.cable.known_len).range(0.1..=500.0).speed(0.05).suffix(" m"));
                let new_vf = cable::vf_from_length(vf, f.length_m, app.cable.known_len);
                if ui.button(tf("Set velocity factor to {}", vec![format!("{new_vf:.3}")])).clicked() && (0.3..=1.0).contains(&new_vf) {
                    set_vf = Some(new_vf);
                }
                ui.label(RichText::new(t("Measure a cable you have a tape measure for, then use it for the others of the same type.")).small().weak());
            });
            ui.add_space(6.0);
        }

        ui.label(RichText::new(t("Where the reflections are")).strong());
        let x_max = an.end.map_or(app.cable.max_len, |e| e.dist_m * 1.25).clamp(2.0, range);
        let pts: PlotPoints = an.tdr.dist_m.iter().zip(&an.tdr.step).take_while(|(d, _)| **d <= x_max).map(|(&d, &s)| [d, s]).collect();
        Plot::new("tdr").height(ui.available_height().max(260.0)).allow_scroll(false).x_axis_label(t("metres from the analyzer")).y_axis_label(t("reflection")).include_y(-0.5).include_y(1.1).include_x(0.0).include_x(x_max).show(ui, |p| {
            p.line(Line::new("reflection", pts).color(Color32::from_rgb(90, 200, 255)).width(2.0));
            for e in &an.events {
                let is_end = an.end.is_some_and(|x| (x.dist_m - e.dist_m).abs() < 1e-9);
                let col = if is_end { GREEN } else if e.kind == Kind::High { AMBER } else { BLUE };
                p.vline(VLine::new(if is_end { "end of cable" } else { "fault" }, e.dist_m).color(col).width(1.2));
            }
        });
        if let Some(v) = set_vf {
            app.cable.vf = v;
            app.cable.cable_idx = CABLES.len();
            app.cable.reanalyze();
        }
    });
}
