//! Choke Check: impedance of a common-mode choke, balun or ferrite from S21.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::diagram::{self, Dut, Mistake};
use super::{App, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, Line, Plot, PlotPoints};
use nanovna::bands::BANDS;
use nanovna::choke::{self, Rating, Reading};
use nanovna::complex::C;
use nanovna::Sweep;

const TAG_THRU: u64 = 2100;
const TAG_CHOKE: u64 = 2101;
const POINTS: usize = 201;

const RANGES: &[(&str, f64, f64)] = &[("160 m to 10 m", 1.0, 30.0), ("160 m to 6 m", 1.0, 60.0), ("Up to 2 m", 1.0, 150.0)];

pub struct State {
    pub start_mhz: f64,
    pub stop_mhz: f64,
    pub thru: Option<(Vec<u64>, Vec<C>)>,
    pub data: Option<(Vec<u64>, Vec<Reading>)>,
    /// 0 idle, 1 measuring the through, 2 measuring the choke
    pub busy: u8,
    pub msg: String,
    pub kind: Dut,
    /// Show the connection pictures. Closes by itself once there is a result.
    pub help: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { start_mhz: 1.0, stop_mhz: 30.0, thru: None, data: None, busy: 0, msg: String::new(), kind: Dut::Ferrite, help: true }
    }
}

impl State {
    fn hz(&self) -> (u64, u64) {
        ((self.start_mhz * 1e6).round() as u64, (self.stop_mhz * 1e6).round() as u64)
    }

    fn thru_matches(&self) -> bool {
        let (a, b) = self.hz();
        self.thru.as_ref().is_some_and(|(f, _)| f.first() == Some(&a) && f.last() == Some(&b))
    }

    /// Developer aid: a made-up ferrite choke (parallel R-L-C) and a lossless through.
    pub fn demo(&mut self) {
        // NANOVNA_CHOKE_DEMO=weak gives a poor choke so the rating colours can be shown.
        let weak = std::env::var("NANOVNA_CHOKE_DEMO").as_deref() == Ok("weak");
        let (r_par, l_h) = if weak { (700.0, 6e-6) } else { (6000.0, 27e-6) };
        let (a, b) = self.hz();
        let freqs: Vec<u64> = (0..POINTS as u64).map(|i| a + (b - a) * i / (POINTS as u64 - 1)).collect();
        let one = vec![C::ONE; POINTS];
        let s21: Vec<C> = freqs
            .iter()
            .map(|&f| {
                let w = 2.0 * std::f64::consts::PI * f as f64;
                let y = C::new(1.0 / r_par, 0.0) + C::new(0.0, w * 2.0e-12 - 1.0 / (w * l_h));
                let z = C::ONE / y;
                C::new(100.0, 0.0) / (C::new(100.0, 0.0) + z)
            })
            .collect();
        self.help = false;
        self.thru = Some((freqs.clone(), one.clone()));
        self.data = Some((freqs, choke::series(&s21, &one)));
    }
}

fn measure(app: &mut App, tag: u64) {
    let (a, b) = app.choke.hz();
    app.send(Cmd::Cancel);
    app.send(Cmd::Once { start: a, stop: b, points: POINTS, avg: 4, tag });
    app.choke.busy = if tag == TAG_THRU { 1 } else { 2 };
    app.choke.msg.clear();
}

pub fn on_measure(app: &mut App, tag: u64, d: Sweep) {
    app.choke.busy = 0;
    if tag == TAG_THRU {
        app.choke.thru = Some((d.freqs, d.s21));
        app.choke.data = None;
        return;
    }
    match &app.choke.thru {
        Some((f, t)) if *f == d.freqs => {
            let r = choke::series(&d.s21, t);
            app.choke.data = Some((d.freqs, r));
            app.choke.help = false;
        }
        _ => app.choke.msg = t("The through was measured for another range. Measure the through again.").into(),
    }
}

fn fmt_z(z: f64) -> String {
    if z >= 1000.0 {
        format!("{:.1} kΩ", z / 1000.0)
    } else {
        format!("{z:.0} Ω")
    }
}

fn rating_color(r: Rating) -> Color32 {
    match r {
        Rating::Excellent | Rating::Good => GREEN,
        Rating::Fair => AMBER,
        Rating::Poor => RED,
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        ui.label(RichText::new(t("1. What are you measuring?")).strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut app.choke.kind, Dut::Ferrite, t("Ferrite core with wire or coax through it"));
            ui.selectable_value(&mut app.choke.kind, Dut::CoaxChoke, t("Coax choke (a coil of coax)"));
        });
        ui.label(RichText::new(match app.choke.kind {
            Dut::CoaxChoke => t("Join the centre wire and the shield of the choke cable at each end, and use them as one wire through the fixture. That is the path the common-mode current takes."),
            _ => t("Use the same wire or coax that will carry the signal, wound through the core the way you will use it."),
        }).weak());
        ui.label(RichText::new(t("The choke sits in series between the two ports, CH0 (S11) and CH1 (S21). Pictures are schematic examples.")).weak());
        ui.add_space(6.0);

        ui.label(RichText::new(t("2. Frequency range")).strong());
        ui.horizontal(|ui| {
            for (name, a, b) in RANGES {
                if ui.selectable_label((app.choke.start_mhz, app.choke.stop_mhz) == (*a, *b), t(name)).clicked() {
                    app.choke.start_mhz = *a;
                    app.choke.stop_mhz = *b;
                }
            }
            ui.add_space(10.0);
            ui.add(egui::DragValue::new(&mut app.choke.start_mhz).range(0.1..=1400.0).speed(0.1).suffix(" MHz"));
            ui.label(t("to"));
            ui.add(egui::DragValue::new(&mut app.choke.stop_mhz).range(0.2..=1500.0).speed(0.2).suffix(" MHz"));
        });
        ui.add_space(6.0);

        ui.label(RichText::new(t("3. Measure the fixture without the choke, then with it")).strong());
        let ok_thru = app.choke.thru_matches();
        ui.horizontal(|ui| {
            let idle = app.connected() && app.choke.busy == 0;
            if ui.add_enabled(idle, egui::Button::new(RichText::new(t("A. Measure through")).size(16.0)).min_size(egui::vec2(190.0, 34.0))).clicked() {
                measure(app, TAG_THRU);
            }
            ui.label(if ok_thru { RichText::new(t("✔ done (replace the choke by a short link)")).color(GREEN) } else { RichText::new(t("replace the choke by a short link first")).weak() });
        });
        ui.horizontal(|ui| {
            let idle = app.connected() && app.choke.busy == 0 && ok_thru;
            if ui.add_enabled(idle, egui::Button::new(RichText::new(t("B. Measure choke")).size(16.0)).min_size(egui::vec2(190.0, 34.0))).clicked() {
                measure(app, TAG_CHOKE);
            }
            if app.choke.busy != 0 {
                ui.spinner();
                ui.label(t("Measuring…"));
            } else if !app.connected() {
                ui.label(RichText::new(t("Connect the analyzer to measure.")).color(AMBER));
            } else if !ok_thru {
                ui.label(RichText::new(t("Do A first (and again if you change the range).")).weak());
            } else {
                ui.label(RichText::new(t("put the choke in the fixture")).weak());
            }
        });
        if !app.choke.msg.is_empty() {
            ui.label(RichText::new(app.choke.msg.clone()).color(RED));
        }
        ui.add_space(6.0);
        let label = t(if app.choke.help { "▼ Hide the connection pictures" } else { "▶ Show how to connect (pictures)" });
        ui.toggle_value(&mut app.choke.help, label);
        if app.choke.help {
            ui.horizontal_wrapped(|ui| {
                diagram::bench(ui, Dut::Link, t("A. Through: a short link instead of the choke"), !ok_thru);
                diagram::bench(ui, app.choke.kind, t("B. Choke in place"), ok_thru);
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                diagram::mistake(ui, Mistake::Good);
                diagram::mistake(ui, Mistake::LongLeads);
                diagram::mistake(ui, Mistake::GroundGap);
            });
            ui.label(RichText::new(t("Long leads add their own inductance and ruin the high end. Keep the through and the choke measurement as alike as possible: same leads, same positions.")).small().weak());
        }
        ui.add_space(8.0);

        let Some((freqs, rs)) = &app.choke.data else {
            if app.choke.thru.is_none() {
                ui.label(RichText::new(t("No measurement yet.")).weak());
            }
            return;
        };
        ui.label(RichText::new(t("4. Result")).strong());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            // Left: numbers. Right: the graph gets the rest of the width and height.
            ui.vertical(|ui| {
                egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(400.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t("Impedance on the amateur bands")).strong());
                        egui::Grid::new("bands").spacing([14.0, 3.0]).show(ui, |ui| {
                            for h in ["Band", "|Z|", "R", "X", ""] {
                                let h = t(h);
                                ui.label(RichText::new(h).weak());
                            }
                            ui.end_row();
                            for b in BANDS {
                                let Some(x) = choke::at(freqs, rs, b.center() * 1e6) else { continue };
                                let rt = choke::rate(x.abs());
                                ui.label(b.name);
                                let pre = if x.limited { "> " } else { "" };
                                ui.label(RichText::new(format!("{pre}{}", fmt_z(x.abs()))).strong().color(rating_color(rt)));
                                ui.label(RichText::new(fmt_z(x.z.re.abs())).weak());
                                ui.label(RichText::new(format!("{}{}", if x.z.im < 0.0 { "−" } else { "+" }, fmt_z(x.z.im.abs()))).weak());
                                ui.label(RichText::new(t(rt.label())).color(rating_color(rt)));
                                ui.end_row();
                            }
                        });
                        ui.add(egui::Label::new(RichText::new(t("About 5 kΩ or more is a good feedline choke. Resistance (R) is a plus: it turns the current into heat instead of only blocking it. Above about 30 kΩ the analyzer cannot measure (marked >).")).small().weak()).wrap());
                    });
                });
                egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(400.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t("Highest impedance (the choke's resonance)")).strong());
                        if let Some((f, x)) = choke::peak(freqs, rs) {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}{}", if x.limited { "> " } else { "" }, fmt_z(x.abs()))).size(30.0).color(BLUE));
                                ui.label(tf("at {} MHz", vec![format!("{:.2}", f as f64 / 1e6)]));
                            });
                            ui.add(egui::Label::new(RichText::new(t("It works best around its resonance, so that should fall on the band you need.")).small().weak()).wrap());
                        }
                    });
                });
            });
            ui.vertical(|ui| {
                ui.label(RichText::new(t("Impedance across the range")).strong());
                let mag: PlotPoints = freqs.iter().zip(rs).map(|(&f, r)| [f as f64 / 1e6, r.abs().max(1.0).log10()]).collect();
                let res: PlotPoints = freqs.iter().zip(rs).filter(|(_, r)| r.z.re > 1.0).map(|(&f, r)| [f as f64 / 1e6, r.z.re.log10()]).collect();
                Plot::new("choke_plot")
                    .height(ui.available_height().max(430.0))
                    .allow_scroll(false)
                    .x_axis_label("MHz")
                    .y_axis_label(t("ohm"))
                    .include_y(1.0)
                    .include_y(4.5)
                    .legend(egui_plot::Legend::default())
                    .y_axis_formatter(|m, _| fmt_z(10f64.powf(m.value)))
                    .show(ui, |p| {
                        p.hline(HLine::new(t("5 kΩ: good choke"), 5000f64.log10()).color(GREEN).width(1.0));
                        p.hline(HLine::new("1 kΩ", 1000f64.log10()).color(Color32::from_gray(110)).width(1.0));
                        p.line(Line::new("|Z|", mag).color(Color32::from_rgb(90, 200, 255)).width(2.0));
                        p.line(Line::new(t("R (resistive part)"), res).color(Color32::from_rgb(255, 170, 80)).width(1.5));
                    });
            });
        });
    });
}
