#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod antenna;
mod cablecheck;
mod chokecheck;
mod chokelibrary;
mod calibrate;
mod charts;
mod demo;
mod diagram;
mod filtercheck;
mod home;
mod i18n;
mod link;
mod matchhelper;
mod multiband;
mod partsmeter;
mod pick;
mod saved;
mod settings;
mod swrlog;
mod sound;
mod sv_table;
mod tune;
mod updatecheck;
mod widgets;

use i18n::{t, tf};
use eframe::egui::{self, Align, Color32, Layout, RichText};
use link::{Cmd, Msg};
use nanovna::cal::Cal;
use nanovna::{store, Sweep, VnaInfo};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

pub const GREEN: Color32 = Color32::from_rgb(90, 200, 120);
pub const AMBER: Color32 = Color32::from_rgb(240, 180, 60);
pub const RED: Color32 = Color32::from_rgb(240, 90, 80);
pub const BLUE: Color32 = Color32::from_rgb(90, 200, 255);

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Home,
    Antenna,
    Tune,
    Multiband,
    Cable,
    Choke,
    ChokeLib,
    Filter,
    Log,
    Match,
    Parts,
    Saved,
    Charts,
    Calibrate,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Home => t("Home"),
            Tab::Antenna => t("Antenna Check"),
            Tab::Tune => t("Tune Mode"),
            Tab::Multiband => t("Multi-band Scan"),
            Tab::Cable => t("Cable Check"),
            Tab::Choke => t("Choke Check"),
            Tab::ChokeLib => t("Choke Library"),
            Tab::Filter => t("Filter Check"),
            Tab::Log => t("SWR Over Time"),
            Tab::Match => t("Match Helper"),
            Tab::Parts => t("Parts Meter"),
            Tab::Saved => t("Saved Results"),
            Tab::Charts => t("Advanced: Charts"),
            Tab::Calibrate => t("Calibrate"),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Spec {
    pub start_mhz: f64,
    pub stop_mhz: f64,
    pub points: usize,
}

impl Spec {
    pub fn hz(&self) -> (u64, u64) {
        let (a, b) = if self.start_mhz < self.stop_mhz { (self.start_mhz, self.stop_mhz) } else { (self.stop_mhz, self.start_mhz) };
        let a = (a * 1e6).round();
        (a as u64, (b * 1e6).round().max(a + 1000.0) as u64)
    }
}

pub struct App {
    pub ports: Vec<String>,
    pub port: String,
    pub link: Option<(Sender<Cmd>, Receiver<Msg>)>,
    pub info: Option<VnaInfo>,
    pub status: String,
    pub manual_disconnect: bool,
    last_scan: Instant,
    started: Instant,

    pub tab: Tab,
    prev_tab: Tab,
    pub spec: Spec,
    pub live: bool,
    pub z0: f64,

    pub raw: Option<Sweep>,
    pub sweep: Option<Sweep>,
    pub cal_in_use: Option<String>,
    pub use_cal: bool,
    pub reference: Option<Sweep>,
    pub reference_name: Option<String>,
    pub marker: usize,
    pub sweeps_done: u64,

    pub cals: Vec<Cal>,
    pub antenna: antenna::State,
    pub tune: tune::State,
    pub scan: multiband::State,
    pub cable: cablecheck::State,
    pub choke: chokecheck::State,
    pub choke_lib: chokelibrary::State,
    pub filter: filtercheck::State,
    pub swrlog: swrlog::State,
    pub matcher: matchhelper::State,
    pub parts: partsmeter::State,
    pub saved: saved::State,
    pub wiz: calibrate::Wizard,
    pub saved_settings: settings::Settings,
    pub demo_view: bool,
    pub update: updatecheck::State,
}

/// `NANOVNA_SIM=sv4401a` (or `1` for the H4) runs the app against a simulated analyzer and
/// never looks at the real serial ports.
fn sim_kind() -> Option<String> {
    let v = std::env::var("NANOVNA_SIM").ok()?;
    Some(if v == "1" || v.is_empty() { "h4".to_string() } else { v })
}

pub fn nano_port() -> Option<String> {
    if let Some(k) = sim_kind() {
        return Some(format!("sim:{k}"));
    }
    serialport::available_ports().ok()?.into_iter().find_map(|p| {
        let is = matches!(&p.port_type, serialport::SerialPortType::UsbPort(u) if u.vid == 0x0483 && u.pid == 0x5740);
        (is && (p.port_name.contains("/cu.") || !p.port_name.contains("/tty."))).then_some(p.port_name)
    })
}

fn list_ports() -> Vec<String> {
    if sim_kind().is_some() {
        return nanovna::sim::Kind::all().iter().map(|(n, _)| format!("sim:{n}")).collect();
    }
    serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.port_name)
        .filter(|n| n.contains("/cu.usbmodem") || n.starts_with("COM") || n.contains("ttyACM"))
        .collect()
}

impl App {
    fn new() -> Self {
        let ports = list_ports();
        let mut app = Self {
            port: ports.first().cloned().unwrap_or_default(),
            ports,
            link: None,
            info: None,
            status: String::new(),
            manual_disconnect: false,
            last_scan: Instant::now() - Duration::from_secs(10),
            started: Instant::now(),
            tab: Tab::Home,
            prev_tab: Tab::Home,
            spec: Spec { start_mhz: 1.0, stop_mhz: 30.0, points: 101 },
            live: true,
            z0: 50.0,
            raw: None,
            sweep: None,
            cal_in_use: None,
            use_cal: true,
            reference: None,
            reference_name: None,
            marker: 0,
            sweeps_done: 0,
            cals: store::load_all(),
            antenna: antenna::State::default(),
            tune: tune::State::default(),
            scan: multiband::State::default(),
            cable: cablecheck::State::default(),
            choke: chokecheck::State::default(),
            choke_lib: chokelibrary::State::load(),
            filter: filtercheck::State::default(),
            swrlog: swrlog::State::default(),
            matcher: matchhelper::State::default(),
            parts: partsmeter::State::default(),
            saved: saved::State::load(),
            wiz: calibrate::Wizard::default(),
            saved_settings: Default::default(),
            demo_view: false,
            update: Default::default(),
        };
        settings::restore(&mut app);
        app.saved_settings = settings::snapshot(&app);
        // Developer aid: NANOVNA_TAB=home|antenna|tune|multiband|saved|charts|calibrate and
        // NANOVNA_STEP=open|short|load|verify|done (calibration guide).
        match std::env::var("NANOVNA_TAB").as_deref() {
            Ok("antenna") => app.tab = Tab::Antenna,
            Ok("tune") => app.tab = Tab::Tune,
            Ok("multiband") => app.tab = Tab::Multiband,
            Ok("cable") => app.tab = Tab::Cable,
            Ok("choke") => app.tab = Tab::Choke,
            Ok("chokelib") => app.tab = Tab::ChokeLib,
            Ok("filter") => app.tab = Tab::Filter,
            Ok("log") => app.tab = Tab::Log,
            Ok("match") => app.tab = Tab::Match,
            Ok("parts") => app.tab = Tab::Parts,
            Ok("saved") => app.tab = Tab::Saved,
            Ok("charts") => app.tab = Tab::Charts,
            Ok("calibrate") => app.tab = Tab::Calibrate,
            _ => {}
        }
        if let Ok(l) = std::env::var("NANOVNA_LANG") {
            i18n::set_code(&l);
        }
        if std::env::var("NANOVNA_CABLE_DEMO").is_ok() {
            app.cable.demo();
        }
        if std::env::var("NANOVNA_CHOKE_KIND").as_deref() == Ok("coax") {
            app.choke.kind = diagram::Dut::CoaxChoke;
        }
        if std::env::var("NANOVNA_CHOKE_DEMO").is_ok() {
            app.choke.demo();
        }
        if std::env::var("NANOVNA_CHOKELIB_DEMO").is_ok() {
            app.choke_lib.demo();
        }
        if std::env::var("NANOVNA_PARTS_DEMO").is_ok() {
            app.parts.demo();
        }
        if std::env::var("NANOVNA_LOG_DEMO").is_ok() {
            app.swrlog.demo();
        }
        if std::env::var("NANOVNA_FILTER_DEMO").is_ok() {
            app.filter.demo();
        }
        if std::env::var("NANOVNA_TUNE_DEMO").is_ok() {
            app.tune.demo = true;
        }
        demo::apply(&mut app);
        if let Ok(step) = std::env::var("NANOVNA_STEP") {
            app.wiz.debug_step(&step);
        }
        app
    }

    pub fn connected(&self) -> bool {
        self.info.is_some()
    }

    fn connect(&mut self, ctx: &egui::Context) {
        self.disconnect();
        let (cmd_tx, cmd_rx) = channel();
        let (msg_tx, msg_rx) = channel();
        let (name, c) = (self.port.clone(), ctx.clone());
        std::thread::spawn(move || link::worker(name, cmd_rx, msg_tx, c));
        self.link = Some((cmd_tx, msg_rx));
        self.status = tf("Connecting to {}…", vec![self.port.clone()]);
    }

    fn disconnect(&mut self) {
        if let Some((tx, _)) = self.link.take() {
            let _ = tx.send(Cmd::Quit);
        }
        self.info = None;
    }

    pub fn send(&self, cmd: Cmd) {
        if let Some((tx, _)) = &self.link {
            let _ = tx.send(cmd);
        }
    }

    pub fn request_live(&self) {
        if self.connected() {
            let (a, b) = self.spec.hz();
            self.send(Cmd::Live { start: a, stop: b, points: self.spec.points, fast: false });
        }
    }

    /// Tune Mode sweeps a short, fast stretch around the target, centred on it (odd point
    /// count, so the middle point is exactly the target). The middle point is the reading;
    /// the rest draw the live curve that shows the dip move while the antenna is adjusted.
    pub fn tune_span(&self) -> (u64, u64, usize) {
        let t = self.antenna.target_mhz;
        let w = match self.antenna.band {
            Some(i) => (nanovna::bands::BANDS[i].stop - nanovna::bands::BANDS[i].start) * 1.5,
            None => t * 0.1,
        }
        .max(0.01);
        (((t - w / 2.0) * 1e6).round().max(1.0) as u64, ((t + w / 2.0) * 1e6).round() as u64, tune::POINTS)
    }

    /// Seconds since the app started (drives the developer demo).
    pub fn tune_clock(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    pub fn request_tune(&self) {
        if self.connected() {
            let (start, stop, points) = self.tune_span();
            self.send(Cmd::Live { start, stop, points, fast: true });
        }
    }

    /// Apply the best saved PC calibration to a raw sweep. Returns the (maybe corrected) sweep
    /// and the name of the calibration used.
    pub fn corrected(&self, raw: &Sweep) -> (Sweep, Option<String>) {
        let (Some(&a), Some(&b)) = (raw.freqs.first(), raw.freqs.last()) else { return (raw.clone(), None) };
        let best = self.cals.iter().filter(|c| self.use_cal && c.covers(a, b)).min_by_key(|c| c.range().1 - c.range().0);
        match best.and_then(|c| c.correct(&raw.freqs, &raw.s11).map(|s| (c.name.clone(), s))) {
            Some((name, s11)) => (Sweep { freqs: raw.freqs.clone(), s11, s21: raw.s21.clone() }, Some(name)),
            None => (raw.clone(), None),
        }
    }

    pub fn recompute(&mut self) {
        let Some(raw) = self.raw.clone() else { return };
        let (s, name) = self.corrected(&raw);
        self.sweep = Some(s);
        self.cal_in_use = name;
    }

    fn poll(&mut self) {
        let mut msgs = Vec::new();
        if let Some((_, rx)) = &self.link {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                Msg::Connected(i) => {
                    self.status = tf("Connected, firmware {}", vec![i.version.to_string()]);
                    self.info = Some(i);
                    self.apply_tab_mode();
                }
                Msg::Live(d) => match self.tab {
                    Tab::Antenna | Tab::Charts => {
                        self.sweeps_done += 1;
                        self.marker = self.marker.min(d.freqs.len().saturating_sub(1));
                        self.raw = Some(d);
                        self.recompute();
                        if !self.live && self.tab == Tab::Charts {
                            self.send(Cmd::Pause);
                        }
                    }
                    Tab::Tune => tune::on_sweep(self, &d),
                    _ => {}
                },
                Msg::Once(0, d) => self.wiz_measured(d),
                Msg::Once(cablecheck::TAG, d) => cablecheck::on_measure(self, d),
                Msg::Once(t @ (chokecheck::TAG_THRU | chokecheck::TAG_CHOKE | chokecheck::TAG_LEAK), d) => chokecheck::on_measure(self, t, d),
                Msg::Once(swrlog::TAG, d) => swrlog::on_measure(self, d),
                Msg::Once(matchhelper::TAG, d) => matchhelper::on_measure(self, d),
                Msg::Once(partsmeter::TAG, d) => partsmeter::on_measure(self, d),
                Msg::Once(t @ (filtercheck::TAG_THRU | filtercheck::TAG_FILTER), d) => filtercheck::on_measure(self, t, d),
                Msg::Once(tag, d) => multiband::on_band(self, tag, d),
                Msg::Error(e) => {
                    self.status = tf("Lost contact with the analyzer: {}", vec![e.to_string()]);
                    self.link = None;
                    self.info = None;
                    self.wiz.on_error(&e);
                    self.scan.running = false;
                    self.cable.measuring = false;
                    self.choke.busy = 0;
                    self.filter.busy = 0;
                    swrlog::stop(self);
                    self.matcher.busy = false;
                    self.parts.busy = false;
                }
            }
        }
    }

    /// What the analyzer should be doing for the screen the user is on.
    fn apply_tab_mode(&mut self) {
        self.send(Cmd::Cancel);
        match self.tab {
            Tab::Antenna | Tab::Charts => self.request_live(),
            Tab::Tune => {
                self.tune.reset();
                self.request_tune();
            }
            Tab::Multiband => multiband::start(self),
            _ => {}
        }
    }

    fn conn_chip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.connected() {
            let (name, tested) = self.info.as_ref().map(|i| (i.profile.name.to_string(), i.profile.tested)).unwrap_or_default();
            let sim = if self.port.starts_with("sim:") { "SIM " } else { "" };
            let why = self.info.as_ref().map(|i| i.profile.evidence.join("\n")).unwrap_or_default();
            ui.label(RichText::new(format!("● {sim}{name}")).color(GREEN)).on_hover_text(format!("{}\n{why}", t("Recognised by:")));
            if !tested {
                ui.label(RichText::new(t("(not tested on real hardware)")).small().color(AMBER));
            }
            if self.port.starts_with("sim:") {
                let cur = nanovna::sim::scenario();
                egui::ComboBox::from_id_salt("sim_scen").width(200.0).selected_text(format!("{} {}", t("Connected:"), cur.name())).show_ui(ui, |ui| {
                    for s in nanovna::sim::Scenario::all() {
                        let on = std::mem::discriminant(&s) == std::mem::discriminant(&cur);
                        if ui.selectable_label(on, s.name()).clicked() {
                            nanovna::sim::set_scenario(s);
                        }
                    }
                });
            }
            if ui.small_button(t("Disconnect")).clicked() {
                self.disconnect();
                self.manual_disconnect = true;
                self.status = t("Disconnected").into();
            }
        } else if self.link.is_some() {
            ui.spinner();
            ui.label(t("Connecting…"));
        } else {
            ui.label(RichText::new(t("○ Not connected")).color(AMBER));
            if ui.add_enabled(!self.port.is_empty(), egui::Button::new(t("Connect"))).clicked() {
                self.manual_disconnect = false;
                self.connect(ctx);
            }
            if ui.small_button(t("Simulator")).on_hover_text(t("Try the app without an analyzer. The simulator makes up demo data.")).clicked() {
                self.port = "sim:h4".to_string();
                self.manual_disconnect = false;
                self.connect(ctx);
            }
        }
    }

    fn cal_chip(&mut self, ui: &mut egui::Ui, compact: bool) {
        if matches!(self.tab, Tab::Home | Tab::Saved | Tab::Multiband | Tab::Cable | Tab::Choke | Tab::ChokeLib | Tab::Filter | Tab::Log | Tab::Match | Tab::Parts | Tab::Calibrate) {
            return;
        }
        match &self.cal_in_use {
            Some(n) => {
                let full = tf("✔ Calibrated: {}", vec![n.to_string()]);
                if compact {
                    ui.label(RichText::new("✔").color(GREEN)).on_hover_text(full);
                } else {
                    ui.label(RichText::new(full).color(GREEN));
                }
            }
            None => {
                let full = t("⚠ Not calibrated for this sweep");
                if compact {
                    ui.label(RichText::new("⚠").color(AMBER)).on_hover_text(full);
                } else {
                    ui.label(RichText::new(full).color(AMBER));
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll();
        settings::save_if_changed(self);

        // Find and connect to a NanoVNA on our own, and again after it is replugged.
        if self.link.is_none() && !self.manual_disconnect {
            if self.last_scan.elapsed() > Duration::from_secs(2) {
                self.last_scan = Instant::now();
                self.ports = list_ports();
                if let Some(p) = nano_port() {
                    self.port = p;
                    self.connect(&ctx);
                }
            }
            ctx.request_repaint_after(Duration::from_secs(2));
        }

        if self.tab != self.prev_tab {
            if self.tab != Tab::Log {
                swrlog::stop(self);
            }
            self.prev_tab = self.tab;
            self.apply_tab_mode();
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if self.tab == Tab::Home {
                    ui.heading(t("NanoVNA"));
                } else {
                    if ui.add(egui::Button::new(RichText::new(t("← Home")).size(16.0)).min_size(egui::vec2(90.0, 28.0))).clicked() {
                        self.tab = Tab::Home;
                    }
                    ui.heading(self.tab.title());
                }
                ui.separator();
                self.conn_chip(ui, &ctx);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let sv = i18n::sv();
                    if ui.button(if sv { "🇬🇧 English" } else { "🇸🇪 Svenska" }).clicked() {
                        i18n::set_sv(!sv);
                    }
                    // keep the calibration chip from running over the other controls in narrow windows
                    let compact = ui.available_width() < 360.0;
                    self.cal_chip(ui, compact);
                });
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Home => home::show(self, ui),
            Tab::Calibrate => calibrate::show(self, ui),
            Tab::Saved => saved::show(self, ui),
            Tab::Cable => cablecheck::show(self, ui),
            Tab::Choke => chokecheck::show(self, ui),
            Tab::ChokeLib => chokelibrary::show(self, ui),
            Tab::Filter => filtercheck::show(self, ui),
            Tab::Log => swrlog::show(self, ui),
            Tab::Match => matchhelper::show(self, ui),
            Tab::Parts => partsmeter::show(self, ui),
            _ if !self.connected() && !(matches!(self.tab, Tab::Tune | Tab::Antenna) && self.tune.demo) && !self.demo_view => disconnected(self, ui, &ctx),
            Tab::Antenna => antenna::show(self, ui),
            Tab::Tune => tune::show(self, ui),
            Tab::Multiband => multiband::show(self, ui),
            Tab::Charts => charts::show(self, ui),
        });
    }
}

fn disconnected(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.vertical_centered(|ui| {
        ui.add_space(80.0);
        ui.label(RichText::new(t("No analyzer connected")).size(26.0));
        ui.add_space(10.0);
        if app.status.is_empty() { ui.label(t("Plug in your NanoVNA with the USB cable")); } else { ui.label(&app.status); }
        ui.add_space(6.0);
        ui.label(t("Plug the NanoVNA into this computer with a USB cable and switch it on.\nThe app finds it by itself."));
        ui.add_space(14.0);
        if app.ports.is_empty() {
            ui.label(RichText::new(t("No USB serial port found yet.")).color(AMBER));
        } else {
            ui.horizontal(|ui| {
                ui.add_space(ui.available_width() / 2.0 - 160.0);
                egui::ComboBox::from_id_salt("port").width(220.0).selected_text(app.port.clone()).show_ui(ui, |ui| {
                    for p in app.ports.clone() {
                        ui.selectable_value(&mut app.port, p.clone(), p);
                    }
                });
                if ui.button(t("Connect")).clicked() {
                    app.manual_disconnect = false;
                    app.connect(ctx);
                }
            });
        }
        ui.add_space(28.0);
        ui.separator();
        ui.add_space(12.0);
        ui.label(RichText::new(t("No analyzer at hand? Try the app with a simulated one.")).size(16.0));
        ui.label(RichText::new(t("The simulator makes up its own measurements (demo data, not a real antenna or part). Good for testing and for learning the app.")).small().weak());
        ui.add_space(8.0);
        let kinds = [("h4", "NanoVNA-H4 (DipStick)"), ("sv4401a", "SV4401A"), ("h", "NanoVNA-H"), ("d", "NanoVNA-D")];
        let id = ui.make_persistent_id("sim_pick");
        let mut pick: usize = ui.data_mut(|d| d.get_temp(id)).unwrap_or(0);
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() / 2.0 - 190.0).max(0.0));
            egui::ComboBox::from_id_salt("sim_kind").width(220.0).selected_text(kinds[pick].1).show_ui(ui, |ui| {
                for (i, (_, label)) in kinds.iter().enumerate() {
                    ui.selectable_value(&mut pick, i, *label);
                }
            });
            if ui.button(t("Start simulator")).clicked() {
                app.port = format!("sim:{}", kinds[pick].0);
                app.manual_disconnect = false;
                app.connect(ctx);
            }
        });
        ui.data_mut(|d| d.insert_temp(id, pick));
    });
}

fn main() -> eframe::Result {
    // NANOVNA_SIZE=WxH is a dev override for testing small windows.
    let size = std::env::var("NANOVNA_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.parse().ok()?, h.parse().ok()?])
        })
        .unwrap_or([1250.0, 820.0]);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size(size).with_min_inner_size([860.0, 560.0]).with_title("nanovna-rs"),
        ..Default::default()
    };
    eframe::run_native("nanovna-rs", opts, Box::new(|_cc| Ok(Box::new(App::new()))))
}
