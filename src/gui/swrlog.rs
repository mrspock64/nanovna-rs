//! SWR Over Time: log the SWR at one frequency for minutes or hours, to see how the antenna
//! behaves in rain, wind or heat. Also follows where the resonance sits.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::widgets::swr_card;
use super::{App, AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, Line, Plot, PlotPoints};
use nanovna::store;
use nanovna::swrlog::{self, Sample};
use nanovna::vna::swr;
use nanovna::Sweep;
use std::io::Write;
use std::time::{Duration, Instant};

pub const TAG: u64 = 2300;
const POINTS: usize = 21;
pub const INTERVALS: [(u64, &str); 6] = [(2, "2 s"), (5, "5 s"), (10, "10 s"), (30, "30 s"), (60, "1 min"), (300, "5 min")];

pub struct State {
    pub freq_mhz: f64,
    pub interval_s: u64,
    pub running: bool,
    pub samples: Vec<Sample>,
    started: Option<Instant>,
    last_sent: Instant,
    pending: bool,
    file: Option<std::path::PathBuf>,
    pub msg: String,
}

impl Default for State {
    fn default() -> Self {
        Self { freq_mhz: 14.2, interval_s: 10, running: false, samples: Vec::new(), started: None, last_sent: Instant::now(), pending: false, file: None, msg: String::new() }
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl State {
    /// Sweep a little either side of the frequency: 4 % wide, the middle point is the reading.
    fn span(&self) -> (u64, u64) {
        let w = (self.freq_mhz * 0.04).max(0.02);
        (((self.freq_mhz - w / 2.0).max(0.01) * 1e6).round() as u64, ((self.freq_mhz + w / 2.0) * 1e6).round() as u64)
    }

    /// Developer aid: two hours of made-up drift (rain at 50 minutes, the resonance creeping down).
    pub fn demo(&mut self) {
        self.freq_mhz = 14.2;
        self.interval_s = 60;
        self.samples = (0..121)
            .map(|i| {
                let m = i as f64;
                let wet = if m > 50.0 { 1.0 - (-(m - 50.0) / 12.0).exp() } else { 0.0 };
                let swr = 1.18 + 0.34 * wet + 0.04 * (m / 7.0).sin();
                let mhz = 14.19 - 0.07 * wet - 0.004 * (m / 9.0).sin();
                Sample { t_s: m * 60.0, unix: 1_797_000_000 + i * 60, swr, best_swr: swr - 0.08, best_mhz: mhz, calibrated: true }
            })
            .collect();
    }
}

fn start(app: &mut App) {
    let l = &mut app.swrlog;
    if l.samples.is_empty() || l.started.is_none() {
        l.started = Some(Instant::now());
        let name = format!("swr-log-{}.csv", store::fmt_date(now_unix()));
        let dir = store::base().join("logs");
        let _ = std::fs::create_dir_all(&dir);
        // never overwrite an earlier log the same day
        let mut p = dir.join(&name);
        let mut k = 2;
        while p.exists() {
            p = dir.join(name.replace(".csv", &format!("-{k}.csv")));
            k += 1;
        }
        let _ = std::fs::write(&p, swrlog::CSV_HEADER);
        l.file = Some(p);
    } else {
        // continuing after a pause: keep the time axis running from where it stopped
        let last = l.samples.last().map(|s| s.t_s).unwrap_or(0.0);
        l.started = Some(Instant::now() - Duration::from_secs_f64(last));
    }
    l.running = true;
    l.pending = false;
    l.last_sent = Instant::now() - Duration::from_secs(3600);
    l.msg.clear();
}

pub fn stop(app: &mut App) {
    app.swrlog.running = false;
    app.swrlog.pending = false;
}

fn request(app: &mut App) {
    let (a, b) = app.swrlog.span();
    app.send(Cmd::Cancel);
    app.send(Cmd::Once { start: a, stop: b, points: POINTS, avg: 1, tag: TAG });
    app.swrlog.pending = true;
    app.swrlog.last_sent = Instant::now();
}

pub fn on_measure(app: &mut App, d: Sweep) {
    app.swrlog.pending = false;
    if !app.swrlog.running || d.freqs.len() < 3 {
        return;
    }
    let (s, cal) = app.corrected(&d);
    let mid = s.s11.len() / 2;
    let Some((bi, bs)) = s.s11.iter().map(|&g| swr(g)).enumerate().min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()) else { return };
    let l = &mut app.swrlog;
    let t_s = l.started.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
    let sample = Sample { t_s, unix: now_unix(), swr: swr(s.s11[mid]), best_swr: bs, best_mhz: s.freqs[bi] as f64 / 1e6, calibrated: cal.is_some() };
    if let Some(p) = &l.file {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(p) {
            let _ = f.write_all(swrlog::csv_line(&sample).as_bytes());
        }
    }
    l.samples.push(sample);
}

fn export(samples: &[Sample]) -> String {
    let path = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(format!("nanovna-swr-log-{}.csv", store::fmt_date(now_unix())));
    match std::fs::write(&path, swrlog::csv(samples)) {
        Ok(()) => tf("Exported {}", vec![path.display().to_string()]),
        Err(e) => tf("Export failed: {}", vec![e.to_string()]),
    }
}

fn fmt_dur(s: f64) -> String {
    let s = s as u64;
    if s >= 3600 {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // Take the next reading when it is time.
    if app.swrlog.running {
        if app.connected() && !app.swrlog.pending && app.swrlog.last_sent.elapsed() >= Duration::from_secs(app.swrlog.interval_s) {
            request(app);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    let running = app.swrlog.running;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(2.0);
        ui.label(RichText::new(t("1. What to watch")).strong());
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Frequency"));
            ui.add_enabled(!running, egui::DragValue::new(&mut app.swrlog.freq_mhz).range(0.1..=1400.0).speed(0.01).suffix(" MHz").max_decimals(3));
            if app.antenna.target_mhz > 0.0
                && ui.add_enabled(!running, egui::Button::new(tf("use Antenna Check target ({} MHz)", vec![format!("{:.3}", app.antenna.target_mhz)]))).clicked()
            {
                app.swrlog.freq_mhz = app.antenna.target_mhz;
            }
            ui.add_space(10.0);
            ui.label(t("Reading every"));
            ui.add_enabled_ui(!running, |ui| {
                for (s, name) in INTERVALS {
                    ui.selectable_value(&mut app.swrlog.interval_s, s, t(name));
                }
            });
        });
        ui.label(RichText::new(t("Leave the antenna as it is and let it run. It stops if you leave this screen. Every reading is also written to a file as it comes in, so nothing is lost.")).weak());
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            if !running {
                let label = if app.swrlog.samples.is_empty() { t("▶ Start logging") } else { t("▶ Continue") };
                if ui.add_enabled(app.connected(), egui::Button::new(RichText::new(label).size(16.0)).min_size(egui::vec2(170.0, 34.0))).clicked() {
                    start(app);
                }
            } else if ui.add(egui::Button::new(RichText::new(t("⏸ Stop")).size(16.0)).min_size(egui::vec2(170.0, 34.0))).clicked() {
                stop(app);
            }
            if !app.swrlog.samples.is_empty() {
                if ui.add_enabled(!running, egui::Button::new(t("Clear"))).clicked() {
                    app.swrlog.samples.clear();
                    app.swrlog.started = None;
                    app.swrlog.file = None;
                }
                if ui.button(t("Export .csv")).clicked() {
                    app.swrlog.msg = export(&app.swrlog.samples);
                }
            }
            if running {
                ui.spinner();
                ui.label(tf("Logging… {} readings", vec![app.swrlog.samples.len().to_string()]));
            } else if !app.connected() && app.swrlog.samples.is_empty() {
                ui.label(RichText::new(t("Connect the analyzer to measure.")).color(AMBER));
            }
        });
        if !app.swrlog.msg.is_empty() {
            ui.label(RichText::new(app.swrlog.msg.clone()).color(GREEN));
        }
        if let Some(p) = &app.swrlog.file {
            ui.label(RichText::new(tf("Saving to {}", vec![p.display().to_string()])).small().weak());
        }
        ui.add_space(8.0);

        let Some(st) = swrlog::stats(&app.swrlog.samples) else {
            ui.label(RichText::new(t("No readings yet.")).weak());
            return;
        };
        let samples = app.swrlog.samples.clone();
        let total = samples.last().map(|s| s.t_s).unwrap_or(0.0);
        ui.label(RichText::new(t("2. Result")).strong());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                swr_card(ui, &tf("SWR at {} MHz now", vec![format!("{:.3}", app.swrlog.freq_mhz)]), Some(st.last));
                egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(230.0);
                    egui::Grid::new("log_stats").spacing([12.0, 4.0]).show(ui, |ui| {
                        let mut r = |k: &str, v: String, c: Color32| {
                            ui.label(RichText::new(k).weak());
                            ui.label(RichText::new(v).color(c).strong());
                            ui.end_row();
                        };
                        r(t("Time logged"), fmt_dur(total), Color32::WHITE);
                        r(t("Lowest"), format!("{:.2}", st.min), GREEN);
                        r(t("Highest"), format!("{:.2}", st.max), if st.max > 2.0 { AMBER } else { Color32::WHITE });
                        r(t("Average"), format!("{:.2}", st.mean), Color32::WHITE);
                        r(t("Change since start"), format!("{}{:.2}", if st.drift >= 0.0 { "+" } else { "−" }, st.drift.abs()), if st.drift.abs() > 0.3 { RED } else { Color32::WHITE });
                        r(t("Resonance moved"), format!("{}{:.0} kHz", if st.shift_mhz >= 0.0 { "+" } else { "−" }, st.shift_mhz.abs() * 1000.0), Color32::WHITE);
                    });
                    if samples.iter().any(|s| !s.calibrated) {
                        ui.add(egui::Label::new(RichText::new(t("Some readings were taken without calibration, so the exact values can be off. The change over time still shows.")).small().color(AMBER)).wrap());
                    }
                });
            });
            ui.vertical(|ui| {
                let (unit, div) = if total > 7200.0 { (t("hours"), 3600.0) } else { (t("minutes"), 60.0) };
                ui.label(RichText::new(t("SWR over time")).strong());
                let h = (ui.available_height() * 0.55).max(220.0);
                let pts: PlotPoints = samples.iter().map(|s| [s.t_s / div, s.swr.min(10.0)]).collect();
                Plot::new("log_swr").height(h).allow_scroll(false).x_axis_label(unit).y_axis_min_width(46.0).include_y(1.0).include_y(2.5).show(ui, |p| {
                    p.hline(HLine::new("2:1", 2.0).color(Color32::from_gray(120)).width(1.0));
                    p.line(Line::new("SWR", pts).color(BLUE).width(2.0));
                });
                ui.label(RichText::new(t("Where the lowest SWR is (the resonance), MHz")).strong());
                let pts: PlotPoints = samples.iter().map(|s| [s.t_s / div, s.best_mhz]).collect();
                Plot::new("log_res").height(h * 0.7).allow_scroll(false).x_axis_label(unit).y_axis_min_width(46.0).show(ui, |p| {
                    p.hline(HLine::new(t("your frequency"), app.swrlog.freq_mhz).color(Color32::from_gray(120)).width(1.0));
                    p.line(Line::new(t("resonance"), pts).color(Color32::from_rgb(255, 170, 80)).width(2.0));
                });
            });
        });
    });
}
