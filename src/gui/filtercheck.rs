//! Filter Check: insertion loss, centre frequency, bandwidth and Q of a filter, crystal or trap.
use super::diagram::{self, Dut, Mistake};
use super::i18n::{t, tf};
use super::link::Cmd;
use super::{App, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, Line, Plot, PlotPoints, VLine};
use nanovna::bands::BANDS;
use nanovna::filter::{self, Kind, Summary, FLOOR_DB};
use nanovna::Sweep;

pub const TAG_THRU: u64 = 2200;
pub const TAG_FILTER: u64 = 2201;
const POINTS: usize = 401;

const RANGES: &[(&str, f64, f64)] = &[("1 to 30 MHz", 1.0, 30.0), ("1 to 60 MHz", 1.0, 60.0), ("Up to 150 MHz", 1.0, 150.0)];

pub struct State {
    pub start_mhz: f64,
    pub stop_mhz: f64,
    /// The through: frequencies and |S21|. Kept so a zoomed-in sweep can reuse it.
    pub thru: Option<(Vec<u64>, Vec<f64>)>,
    /// Frequencies and level (dB) of the filter alone.
    pub data: Option<(Vec<u64>, Vec<f64>)>,
    /// 0 idle, 1 measuring the through, 2 measuring the filter
    pub busy: u8,
    pub msg: String,
    pub help: bool,
    /// Frequency (MHz) of the reading box. 0 = follow the peak.
    pub probe_mhz: f64,
}

impl Default for State {
    fn default() -> Self {
        Self { start_mhz: 1.0, stop_mhz: 30.0, thru: None, data: None, busy: 0, msg: String::new(), help: true, probe_mhz: 0.0 }
    }
}

impl State {
    fn hz(&self) -> (u64, u64) {
        let (a, b) = if self.start_mhz < self.stop_mhz { (self.start_mhz, self.stop_mhz) } else { (self.stop_mhz, self.start_mhz) };
        let a = (a * 1e6).round();
        (a as u64, (b * 1e6).round().max(a + 1000.0) as u64)
    }

    fn thru_covers(&self) -> bool {
        let (a, b) = self.hz();
        self.thru.as_ref().is_some_and(|(f, _)| f.len() > 1 && f[0] <= a && *f.last().unwrap() >= b)
    }

    /// Developer aid: a made-up 40 m band-pass filter (fourth-order response, Q 12, 1.8 dB loss).
    pub fn demo(&mut self) {
        self.start_mhz = 5.0;
        self.stop_mhz = 9.5;
        let (a, b) = self.hz();
        let freqs: Vec<u64> = (0..POINTS as u64).map(|i| a + (b - a) * i / (POINTS as u64 - 1)).collect();
        let f0 = 7.1e6;
        let db: Vec<f64> = freqs
            .iter()
            .map(|&f| {
                let x = 12.0 * (f as f64 / f0 - f0 / f as f64);
                -1.8 - 10.0 * (1.0 + x.powi(4)).log10()
            })
            .collect();
        self.help = false;
        self.thru = Some((freqs.clone(), vec![1.0; POINTS]));
        self.data = Some((freqs, db));
    }
}

fn measure(app: &mut App, tag: u64) {
    let (a, b) = app.filter.hz();
    app.send(Cmd::Cancel);
    app.send(Cmd::Once { start: a, stop: b, points: POINTS, avg: 4, tag });
    app.filter.busy = if tag == TAG_THRU { 1 } else { 2 };
    app.filter.msg.clear();
}

pub fn on_measure(app: &mut App, tag: u64, d: Sweep) {
    app.filter.busy = 0;
    if tag == TAG_THRU {
        app.filter.thru = Some((d.freqs, d.s21.iter().map(|c| c.abs()).collect()));
        app.filter.data = None;
        return;
    }
    let Some(thru) = &app.filter.thru else { return };
    let g = filter::gain_db(&d.freqs, &d.s21, thru);
    let (f, v): (Vec<u64>, Vec<f64>) = d.freqs.iter().zip(g).filter_map(|(&f, g)| g.map(|g| (f, g))).unzip();
    if f.len() < 5 {
        app.filter.msg = t("The through was measured for another range. Measure the through again.").into();
        return;
    }
    app.filter.data = Some((f, v));
    app.filter.probe_mhz = 0.0;
    app.filter.help = false;
}

fn fmt_f(hz: f64) -> String {
    if hz >= 1e6 {
        format!("{:.3} MHz", hz / 1e6)
    } else {
        format!("{:.1} kHz", hz / 1e3)
    }
}

fn db(v: f64) -> String {
    format!("{} dB", format!("{v:.1}").replace('-', "−"))
}

fn row(ui: &mut egui::Ui, label: &str, value: RichText) {
    ui.label(RichText::new(label).weak());
    ui.label(value);
    ui.end_row();
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        ui.label(RichText::new(t("1. Frequency range")).strong());
        ui.horizontal_wrapped(|ui| {
            for (name, a, b) in RANGES {
                if ui.selectable_label((app.filter.start_mhz, app.filter.stop_mhz) == (*a, *b), t(name)).clicked() {
                    app.filter.start_mhz = *a;
                    app.filter.stop_mhz = *b;
                }
            }
            ui.add_space(10.0);
            ui.add(egui::DragValue::new(&mut app.filter.start_mhz).range(0.05..=1400.0).speed(0.05).suffix(" MHz"));
            ui.label(t("to"));
            ui.add(egui::DragValue::new(&mut app.filter.stop_mhz).range(0.1..=1500.0).speed(0.05).suffix(" MHz"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t("Around a band:")).weak());
            for b in BANDS {
                if ui.small_button(b.name).clicked() {
                    let w = (b.stop - b.start).max(0.2);
                    app.filter.start_mhz = ((b.start - w).max(0.1) * 1000.0).round() / 1000.0;
                    app.filter.stop_mhz = ((b.stop + w) * 1000.0).round() / 1000.0;
                }
            }
        });
        ui.label(RichText::new(t("Start wide to find the filter, then use Zoom in on the result for the details.")).weak());
        ui.add_space(6.0);

        ui.label(RichText::new(t("2. Measure the fixture without the filter, then with it")).strong());
        ui.label(RichText::new(t("The filter sits between the two ports: CH0 (S11) into its input and CH1 (S21) on its output. Pictures are schematic examples.")).weak());
        let ok_thru = app.filter.thru_covers();
        ui.horizontal(|ui| {
            let idle = app.connected() && app.filter.busy == 0;
            if ui.add_enabled(idle, egui::Button::new(RichText::new(t("A. Measure through")).size(16.0)).min_size(egui::vec2(190.0, 34.0))).clicked() {
                measure(app, TAG_THRU);
            }
            ui.label(if ok_thru { RichText::new(t("✔ done (replace the filter by a short link)")).color(GREEN) } else { RichText::new(t("replace the filter by a short link first")).weak() });
        });
        ui.horizontal(|ui| {
            let idle = app.connected() && app.filter.busy == 0 && ok_thru;
            if ui.add_enabled(idle, egui::Button::new(RichText::new(t("B. Measure filter")).size(16.0)).min_size(egui::vec2(190.0, 34.0))).clicked() {
                measure(app, TAG_FILTER);
            }
            if app.filter.busy != 0 {
                ui.spinner();
                ui.label(t("Measuring…"));
            } else if !app.connected() {
                ui.label(RichText::new(t("Connect the analyzer to measure.")).color(AMBER));
            } else if !ok_thru {
                ui.label(RichText::new(t("Do A first (and again if you widen the range).")).weak());
            } else {
                ui.label(RichText::new(t("put the filter in the fixture")).weak());
            }
        });
        if !app.filter.msg.is_empty() {
            ui.label(RichText::new(app.filter.msg.clone()).color(RED));
        }
        ui.add_space(6.0);
        let label = t(if app.filter.help { "▼ Hide the connection pictures" } else { "▶ Show how to connect (pictures)" });
        ui.toggle_value(&mut app.filter.help, label);
        if app.filter.help {
            ui.horizontal_wrapped(|ui| {
                diagram::bench(ui, Dut::Link, t("A. Through: a short link instead of the filter"), !ok_thru);
                diagram::bench(ui, Dut::Filter, t("B. Filter in place"), ok_thru);
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                diagram::mistake(ui, Mistake::Good);
                diagram::mistake(ui, Mistake::LongLeads);
                diagram::mistake(ui, Mistake::GroundGap);
            });
            ui.label(RichText::new(t("Use the same short coax pieces and adapters for the through and the filter. A filter with a different impedance than 50 Ω will read wrong at the edges.")).small().weak());
        }
        ui.add_space(8.0);

        let Some((freqs, levels)) = app.filter.data.clone() else {
            if app.filter.thru.is_none() {
                ui.label(RichText::new(t("No measurement yet.")).weak());
            }
            return;
        };
        let Some(s) = filter::summarize(&freqs, &levels) else { return };
        ui.label(RichText::new(t("3. Result")).strong());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.vertical(|ui| {
                numbers(app, ui, &freqs, &levels, &s);
            });
            ui.vertical(|ui| {
                ui.label(RichText::new(t("Response across the range")).strong());
                plot(ui, &freqs, &levels, &s);
            });
        });
    });
}

fn numbers(app: &mut App, ui: &mut egui::Ui, freqs: &[u64], levels: &[f64], s: &Summary) {
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(410.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(t(s.kind.label())).size(22.0).strong().color(BLUE));
            ui.add_space(4.0);
            egui::Grid::new("filter_nums").spacing([14.0, 4.0]).show(ui, |ui| {
                let strong = |v: String| RichText::new(v).strong().size(16.0);
                match s.kind {
                    Kind::Bandpass => {
                        row(ui, t("Centre / peak"), strong(fmt_f(s.f0 as f64)));
                        row(ui, t("Insertion loss"), strong(db(-s.level_db)));
                        match (s.f_lo, s.f_hi) {
                            (Some(a), Some(b)) => {
                                row(ui, t("3 dB edges"), RichText::new(format!("{} … {}", fmt_f(a), fmt_f(b))));
                                row(ui, t("Bandwidth (3 dB)"), strong(fmt_f(b - a)));
                            }
                            _ => row(ui, t("Bandwidth (3 dB)"), RichText::new(t("outside the sweep: widen the range")).color(AMBER)),
                        }
                        if let Some(q) = s.q {
                            row(ui, "Q", strong(format!("{q:.1}")));
                        }
                        if let Some(sh) = s.shape {
                            row(ui, t("Shape (20 dB / 3 dB)"), RichText::new(format!("{sh:.1}")));
                        }
                    }
                    Kind::Lowpass => {
                        row(ui, t("Insertion loss"), strong(db(-s.level_db)));
                        match s.f_hi {
                            Some(f) => row(ui, t("Cut-off (3 dB)"), strong(fmt_f(f))),
                            None => row(ui, t("Cut-off (3 dB)"), RichText::new(t("outside the sweep: widen the range")).color(AMBER)),
                        }
                    }
                    Kind::Highpass => {
                        row(ui, t("Insertion loss"), strong(db(-s.level_db)));
                        match s.f_lo {
                            Some(f) => row(ui, t("Cut-off (3 dB)"), strong(fmt_f(f))),
                            None => row(ui, t("Cut-off (3 dB)"), RichText::new(t("outside the sweep: widen the range")).color(AMBER)),
                        }
                    }
                    Kind::Notch => {
                        let top = levels.iter().copied().fold(f64::MIN, f64::max);
                        row(ui, t("Notch at"), strong(fmt_f(s.f0 as f64)));
                        row(ui, t("Depth"), strong(db(top - s.level_db)));
                        if let (Some(a), Some(b)) = (s.f_lo, s.f_hi) {
                            row(ui, t("Width (3 dB)"), RichText::new(fmt_f(b - a)));
                        }
                        if let Some(q) = s.q {
                            row(ui, "Q", RichText::new(format!("{q:.1}")));
                        }
                    }
                }
            });
            if s.buried {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(t("The signal is down at the analyzer's noise floor. Check the connections, or this filter blocks everything in the range.")).color(RED)).wrap());
            }
            if levels.iter().any(|&l| l < FLOOR_DB + 5.0) {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(t("Levels below about −65 dB are mostly noise and leakage between the ports. Deeper rejection than that cannot be trusted.")).small().weak()).wrap());
            }
        });
    });
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(410.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(t("Level at a frequency")).strong());
            let (lo, hi) = (freqs[0] as f64 / 1e6, *freqs.last().unwrap() as f64 / 1e6);
            if app.filter.probe_mhz < lo || app.filter.probe_mhz > hi {
                app.filter.probe_mhz = s.f0 as f64 / 1e6;
            }
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut app.filter.probe_mhz).range(lo..=hi).speed((hi - lo) / 400.0).suffix(" MHz").max_decimals(4));
                if ui.small_button(t("peak")).clicked() {
                    app.filter.probe_mhz = s.f0 as f64 / 1e6;
                }
                if let Some(v) = filter::level_at(freqs, levels, app.filter.probe_mhz * 1e6) {
                    ui.label(RichText::new(db(v)).size(20.0).color(if v > -3.0 { GREEN } else { Color32::WHITE }));
                }
            });
            if matches!(s.kind, Kind::Bandpass) {
                let rej = |f: f64| filter::level_at(freqs, levels, f).map(|v| v - s.level_db);
                ui.add_space(4.0);
                ui.label(RichText::new(t("Rejection compared to the peak")).weak());
                ui.horizontal_wrapped(|ui| {
                    if let Some(v) = rej(freqs[0] as f64) {
                        ui.label(format!("{}: {}", fmt_f(freqs[0] as f64), db(v)));
                    }
                    if let Some(v) = rej(*freqs.last().unwrap() as f64) {
                        ui.label(format!("{}: {}", fmt_f(*freqs.last().unwrap() as f64), db(v)));
                    }
                });
            }
        });
    });
    if matches!(s.kind, Kind::Bandpass | Kind::Notch) {
        let idle = app.connected() && app.filter.busy == 0;
        let (a, b) = filter::zoom_range(s, (freqs[0], *freqs.last().unwrap()));
        let covered = app.filter.thru.as_ref().is_some_and(|(f, _)| f.len() > 1 && f[0] <= a && *f.last().unwrap() >= b);
        ui.horizontal(|ui| {
            if ui.add_enabled(idle && covered, egui::Button::new(RichText::new(t("🔍 Zoom in on the result")).size(15.0))).clicked() {
                app.filter.start_mhz = a as f64 / 1e6;
                app.filter.stop_mhz = b as f64 / 1e6;
                measure(app, TAG_FILTER);
            }
            if !covered {
                ui.label(RichText::new(t("Already as zoomed as the through allows. Measure the through over a narrower range for more detail.")).small().weak());
            } else {
                ui.label(RichText::new(tf("{} to {} MHz", vec![format!("{:.3}", a as f64 / 1e6), format!("{:.3}", b as f64 / 1e6)])).small().weak());
            }
        });
    }
}

fn plot(ui: &mut egui::Ui, freqs: &[u64], levels: &[f64], s: &Summary) {
    let pts: PlotPoints = freqs.iter().zip(levels).map(|(&f, &l)| [f as f64 / 1e6, l.max(-90.0)]).collect();
    let top = levels.iter().copied().fold(f64::MIN, f64::max);
    Plot::new("filter_plot")
        .height(ui.available_height().max(430.0))
        .allow_scroll(false)
        .x_axis_label("MHz")
        .y_axis_label("dB")
        .include_y(top.max(0.0) + 2.0)
        .include_y(levels.iter().copied().fold(f64::MAX, f64::min).max(-90.0) - 2.0)
        .legend(egui_plot::Legend::default())
        .show(ui, |p| {
            p.hline(HLine::new(t("noise floor"), FLOOR_DB).color(Color32::from_rgb(200, 90, 90)).width(1.0));
            p.hline(HLine::new("−3 dB", top - 3.0).color(Color32::from_gray(120)).width(1.0));
            if matches!(s.kind, Kind::Bandpass | Kind::Notch) {
                p.vline(VLine::new(t("centre"), s.f0 as f64 / 1e6).color(Color32::from_rgb(255, 170, 80)).width(1.0));
            }
            for f in [s.f_lo, s.f_hi].into_iter().flatten() {
                p.vline(VLine::new("−3 dB", f / 1e6).color(GREEN).width(1.0));
            }
            p.line(Line::new("S21", pts).color(Color32::from_rgb(90, 200, 255)).width(2.0));
        });
}
