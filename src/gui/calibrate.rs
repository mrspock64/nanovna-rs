//! The calibration guide: choose a range, then connect OPEN, SHORT and LOAD one at a time.
use super::i18n::{t, tf};
use super::link::Cmd;
use super::{App, AMBER, BLUE, GREEN, RED};
use nanovna::bands::BANDS;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, RichText, Stroke};
use nanovna::cal::{check_standard, verify_load, Cal, Grade, Std};
use nanovna::complex::C;
use nanovna::{store, Sweep};

const POINTS: usize = 201;
const AVERAGE: usize = 3;

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub start: u64,
    pub stop: u64,
    pub who: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset { id: "hf", name: "HF, all bands", start: 1_500_000, stop: 31_000_000, who: "160 m down to 10 m, plus CB. The one to pick for wire antennas and verticals." },
    Preset { id: "vhf-uhf", name: "VHF / UHF", start: 45_000_000, stop: 475_000_000, who: "6 m, 4 m, 2 m, airband, marine and 70 cm. Handhelds and mobile antennas." },
    Preset { id: "lora", name: "33 cm / LoRa", start: 800_000_000, stop: 1_000_000_000, who: "LoRa 868 and 915, 33 cm, GSM 900." },
    Preset { id: "wide", name: "Everything (rough)", start: 50_000, stop: 1_500_000_000, who: "The whole instrument in one go. Quick look only: less exact, because the points are far apart." },
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Choose,
    Measure(Std),
    Verify,
    Done,
}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Std(Std),
    Verify,
}

pub struct Wizard {
    pub step: Step,
    sel: usize,
    custom: (f64, f64),
    grid: (u64, u64),
    freqs: Vec<u64>,
    open: Option<Vec<C>>,
    short: Option<Vec<C>>,
    load: Option<Vec<C>>,
    pending: Option<Purpose>,
    warn: Option<String>,
    accepted: bool,
    cal: Option<Cal>,
    verify: Option<(f64, Grade)>,
    error: Option<String>,
    hint: Option<String>,
}

impl Default for Wizard {
    fn default() -> Self {
        Self {
            step: Step::Choose,
            sel: 0,
            custom: (14.0, 14.35),
            grid: (0, 0),
            freqs: vec![],
            open: None,
            short: None,
            load: None,
            pending: None,
            warn: None,
            accepted: false,
            cal: None,
            verify: None,
            error: None,
            hint: None,
        }
    }
}

fn std_name(s: Std) -> &'static str {
    match s {
        Std::Open => t("OPEN"),
        Std::Short => t("SHORT"),
        Std::Load => t("LOAD"),
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn fmt_range(a: u64, b: u64) -> String {
    let f = |x: u64| if x >= 1_000_000 { format!("{} MHz", x as f64 / 1e6) } else { format!("{} kHz", x as f64 / 1e3) };
    tf("{} to {}", vec![f(a), f(b)])
}

impl Wizard {
    /// Jump to the range that covers a sweep the user is looking at.
    pub fn suggest(&mut self, start: u64, stop: u64) {
        *self = Wizard::default();
        if let Some(i) = PRESETS.iter().position(|p| start >= p.start && stop <= p.stop) {
            self.sel = i;
            self.hint = Some(tf("Suggested for what you were measuring ({}).", vec![t(PRESETS[i].name).to_string()]));
        } else {
            self.sel = PRESETS.len();
            let pad = (stop - start) as f64 * 0.1;
            self.custom = (((start as f64 - pad) / 1e6).max(0.05), (stop as f64 + pad) / 1e6);
            self.hint = Some(t("Suggested for what you were measuring.").into());
        }
    }

    pub fn debug_step(&mut self, name: &str) {
        self.grid = self.range();
        self.step = match name {
            "open" => Step::Measure(Std::Open),
            "short" => Step::Measure(Std::Short),
            "load" => Step::Measure(Std::Load),
            "verify" => Step::Verify,
            "done" => Step::Done,
            _ => Step::Choose,
        };
    }

    pub fn on_error(&mut self, e: &str) {
        if self.pending.take().is_some() {
            self.error = Some(tf("The measurement was interrupted: {}", vec![e.to_string()]));
        }
    }

    fn range(&self) -> (u64, u64) {
        if self.sel < PRESETS.len() {
            (PRESETS[self.sel].start, PRESETS[self.sel].stop)
        } else {
            let (a, b) = self.custom;
            ((a.min(b) * 1e6) as u64, ((a.max(b) * 1e6) as u64).max((a.min(b) * 1e6) as u64 + 100_000))
        }
    }

    fn cal_id(&self) -> String {
        if self.sel < PRESETS.len() {
            PRESETS[self.sel].id.into()
        } else {
            let (a, b) = self.range();
            format!("custom-{}-{}", a / 1000, b / 1000)
        }
    }

    fn cal_name(&self) -> String {
        if self.sel < PRESETS.len() {
            PRESETS[self.sel].name.into()
        } else {
            let (a, b) = self.range();
            fmt_range(a, b)
        }
    }

    fn measured(&self, s: Std) -> Option<&Vec<C>> {
        match s {
            Std::Open => self.open.as_ref(),
            Std::Short => self.short.as_ref(),
            Std::Load => self.load.as_ref(),
        }
    }
}

impl App {
    /// A calibration measurement arrived from the analyzer.
    pub fn wiz_measured(&mut self, sweep: Sweep) {
        let Some(purpose) = self.wiz.pending.take() else { return };
        self.wiz.error = None;
        match purpose {
            Purpose::Std(s) => {
                if self.wiz.freqs.is_empty() {
                    self.wiz.freqs = sweep.freqs.clone();
                } else if self.wiz.freqs != sweep.freqs {
                    self.wiz.error = Some(t("The analyzer returned different frequencies than before. Start over.").into());
                    return;
                }
                let earlier: Vec<(Std, &[C])> = [Std::Open, Std::Short, Std::Load]
                    .into_iter()
                    .filter(|&o| o != s)
                    .filter_map(|o| self.wiz.measured(o).map(|v| (o, v.as_slice())))
                    .collect();
                self.wiz.warn = check_standard(s, &sweep.s11, &earlier);
                self.wiz.accepted = self.wiz.warn.is_none();
                match s {
                    Std::Open => self.wiz.open = Some(sweep.s11),
                    Std::Short => self.wiz.short = Some(sweep.s11),
                    Std::Load => self.wiz.load = Some(sweep.s11),
                }
            }
            Purpose::Verify => {
                if let Some(cal) = &self.wiz.cal {
                    self.wiz.verify = verify_load(cal, &sweep.freqs, &sweep.s11);
                    if self.wiz.verify.is_none() {
                        self.wiz.error = Some(t("Could not evaluate the check.").into());
                    }
                }
            }
        }
    }

    fn wiz_measure(&mut self, purpose: Purpose) {
        let (a, b) = self.wiz.grid;
        self.wiz.pending = Some(purpose);
        self.wiz.error = None;
        self.wiz.warn = None;
        self.wiz.accepted = false;
        self.send(Cmd::Once { start: a, stop: b, points: POINTS, avg: AVERAGE, tag: 0 });
    }

    fn wiz_solve_and_save(&mut self) {
        let w = &self.wiz;
        let (Some(o), Some(s), Some(l)) = (&w.open, &w.short, &w.load) else { return };
        let fw = self.info.as_ref().map(|i| i.version.clone()).unwrap_or_default();
        match Cal::solve(&w.cal_id(), &w.cal_name(), &w.freqs, o, s, l, 0.0, &fw, now_unix()) {
            Ok(cal) => {
                if let Err(e) = store::save(&cal) {
                    self.wiz.error = Some(tf("Calibration made but could not be saved: {}", vec![format!("{e:#}")]));
                }
                self.cals.retain(|c| c.id != cal.id);
                self.cals.push(cal.clone());
                self.cals.sort_by_key(|c| c.range());
                self.wiz.cal = Some(cal);
                self.wiz.verify = None;
                self.wiz.step = Step::Verify;
                self.recompute();
            }
            Err(e) => {
                self.wiz.error = Some(format!("{e:#}"));
                self.wiz.step = Step::Measure(Std::Open);
                self.wiz.open = None;
                self.wiz.short = None;
                self.wiz.load = None;
            }
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(980.0);
        match app.wiz.step {
            Step::Choose => choose(app, ui),
            Step::Measure(s) => measure(app, ui, s),
            Step::Verify => verify(app, ui),
            Step::Done => done(app, ui),
        }
    });
}

fn header(ui: &mut egui::Ui, step: usize, title: &str) {
    ui.horizontal(|ui| {
        for i in 1..=5 {
            let (col, txt) = if i < step { (GREEN, "●") } else if i == step { (BLUE, "●") } else { (Color32::from_gray(90), "○") };
            ui.label(RichText::new(txt).color(col).size(16.0));
        }
        ui.label(RichText::new(tf("Step {} of 5", vec![step.to_string()])).weak());
    });
    ui.add_space(2.0);
    ui.heading(title);
    ui.add_space(6.0);
}

fn choose(app: &mut App, ui: &mut egui::Ui) {
    header(ui, 1, t("Calibrate: which frequencies?"));
    ui.label(
        t("Every analyzer, cable and connector adds small errors. Calibration measures three simple parts \
         (OPEN, SHORT and LOAD) so the app can subtract those errors. Afterwards SWR and impedance readings can be trusted. \
         It takes about two minutes and the result is saved on this computer."),
    );
    ui.add_space(6.0);
    egui::Frame::group(ui.style()).fill(Color32::from_rgb(30, 50, 70)).show(ui, |ui| {
        ui.label(
            t("Tip: calibrate at the exact spot where the antenna will connect. If you use an adapter or a cable, \
             put it on first and calibrate at its far end."),
        );
    });
    if let Some(h) = &app.wiz.hint {
        ui.add_space(4.0);
        ui.label(RichText::new(h.clone()).color(BLUE));
    }
    ui.add_space(8.0);

    for (i, p) in PRESETS.iter().enumerate() {
        card(app, ui, i, t(p.name), &fmt_range(p.start, p.stop), t(p.who), p.id);
    }
    // Custom
    let custom_id = {
        let (a, b) = app.wiz.range();
        format!("custom-{}-{}", a / 1000, b / 1000)
    };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.radio_value(&mut app.wiz.sel, PRESETS.len(), RichText::new(t("One band or your own range")).strong());
        ui.label(t("The most exact choice for a single band, since the points are close together."));
        if app.wiz.sel == PRESETS.len() {
            ui.horizontal_wrapped(|ui| {
                for b in BANDS {
                    if ui.small_button(b.name).clicked() {
                        let w = (b.stop - b.start) * 0.25;
                        app.wiz.custom = (b.start - w, b.stop + w);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut app.wiz.custom.0).speed(0.1).range(0.05..=1500.0).suffix(" MHz").prefix(t("from ")));
                ui.add(egui::DragValue::new(&mut app.wiz.custom.1).speed(0.1).range(0.05..=1500.0).suffix(" MHz").prefix(t("to ")));
            });
            if let Some(c) = app.cals.iter().find(|c| c.id == custom_id) {
                ui.label(RichText::new(tf("✔ Already calibrated {}", vec![store::fmt_date(c.created_unix)])).color(GREEN));
            }
        }
    });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let ok = app.connected();
        if ui.add_enabled(ok, egui::Button::new(RichText::new(t("Start calibration  →")).size(18.0)).min_size(egui::vec2(220.0, 38.0))).clicked() {
            let (a, b) = app.wiz.range();
            app.wiz.grid = (a, b);
            app.wiz.freqs.clear();
            app.wiz.open = None;
            app.wiz.short = None;
            app.wiz.load = None;
            app.wiz.cal = None;
            app.wiz.warn = None;
            app.wiz.error = None;
            app.wiz.step = Step::Measure(Std::Open);
        }
        if !ok {
            ui.label(RichText::new(t("Connect the analyzer first.")).color(AMBER));
        }
    });
    if let Some(e) = &app.wiz.error {
        ui.label(RichText::new(e.clone()).color(RED));
    }
}

fn card(app: &mut App, ui: &mut egui::Ui, i: usize, name: &str, range: &str, who: &str, id: &str) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        // the group frame adds its own margins; leave room so the right-hand label isn't cut off
        ui.set_width((ui.available_width() - 22.0).max(100.0));
        ui.horizontal(|ui| {
            ui.radio_value(&mut app.wiz.sel, i, RichText::new(name).strong());
            ui.label(RichText::new(range).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(c) = app.cals.iter().find(|c| c.id == id).cloned() {
                    if ui.small_button(t("Delete")).clicked() {
                        let _ = store::delete(&c.id);
                        app.cals.retain(|x| x.id != c.id);
                        app.recompute();
                    }
                    ui.label(RichText::new(tf("✔ calibrated {}", vec![store::fmt_date(c.created_unix)])).color(GREEN));
                } else {
                    ui.label(RichText::new(t("not calibrated")).color(AMBER));
                }
            });
        });
        ui.label(who);
    });
}

fn info_for(s: Std) -> (&'static str, &'static str, &'static str) {
    match s {
        Std::Open => (
            "Leave the port empty, or fit the OPEN standard",
            "Take everything off the CH0 port (or the end of your adapter or cable). If your kit has an OPEN piece, screw it on. Otherwise a bare port is fine.",
            "An open circuit sends 100 % of the signal back, in step with the outgoing wave. It shows the app what a perfect reflection looks like.",
        ),
        Std::Short => (
            "Screw the SHORT onto the port",
            "Fit the SHORT: the little metal cap that connects the centre pin straight to the outer shell.",
            "A short circuit also reflects 100 %, but upside down. Together with the open it fixes the scale and the phase of every later reading.",
        ),
        Std::Load => (
            "Screw the 50 Ω LOAD onto the port",
            "Fit the LOAD: the terminator, usually marked 50 Ω. It soaks up the signal like a perfect antenna would.",
            "A perfect 50 Ω load reflects nothing. Whatever still comes back is the analyzer's own leakage, which the app then removes.",
        ),
    }
}

fn measure(app: &mut App, ui: &mut egui::Ui, s: Std) {
    let idx = match s { Std::Open => 2, Std::Short => 3, Std::Load => 4 };
    header(ui, idx, &tf("Connect the {}", vec![std_name(s).to_string()]));
    let (title, what, why) = info_for(s);
    let busy = app.wiz.pending.is_some();
    let have = app.wiz.measured(s).is_some() && !busy;

    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        ui.label(RichText::new(t(title)).size(20.0).strong());
        ui.add_space(4.0);
        ui.label(t(what));
        ui.add_space(6.0);
        ui.label(RichText::new(t("Why?")).strong());
        ui.label(t(why));
        ui.add_space(6.0);
        ui.label(RichText::new(t("Hand-tight only, no wrench, and keep the cable still while it measures.")).weak());
        ui.add_space(12.0);

        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Measuring… don't touch anything."));
            });
        } else {
            let label = if have { t("Measure again").to_string() } else { tf("Measure {}", vec![std_name(s).to_string()]) };
            if ui.add_enabled(app.connected(), egui::Button::new(RichText::new(label).size(18.0)).min_size(egui::vec2(220.0, 38.0))).clicked() {
                app.wiz_measure(Purpose::Std(s));
            }
        }
        if have {
            ui.add_space(8.0);
            let mean = {
                let v = app.wiz.measured(s).unwrap();
                v.iter().map(|c| c.abs()).sum::<f64>() / v.len() as f64
            };
            match app.wiz.warn.clone() {
                None => {
                    ui.label(RichText::new(tf("✔ Looks like a {}. {} % of the signal came back.", vec![std_name(s).to_string(), format!("{:.0}", mean * 100.0)])).color(GREEN));
                }
                Some(w) => {
                    ui.label(RichText::new(format!("⚠ {w}")).color(AMBER));
                    if !app.wiz.accepted && ui.small_button(t("It is correct, use it anyway")).clicked() {
                        app.wiz.accepted = true;
                    }
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(app.wiz.accepted, egui::Button::new(RichText::new(t("Next  →")).size(18.0)).min_size(egui::vec2(120.0, 34.0))).clicked() {
                    app.wiz.warn = None;
                    app.wiz.accepted = false;
                    match s {
                        Std::Open => app.wiz.step = Step::Measure(Std::Short),
                        Std::Short => app.wiz.step = Step::Measure(Std::Load),
                        Std::Load => app.wiz_solve_and_save(),
                    }
                }
            });
        }
        if let Some(e) = &app.wiz.error {
            ui.add_space(6.0);
            ui.label(RichText::new(e.clone()).color(RED));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.small_button(t("Cancel")).clicked() {
                app.wiz = Wizard::default();
            }
            if s != Std::Open && ui.small_button(t("← Back")).clicked() && !busy {
                app.wiz.step = Step::Measure(if s == Std::Load { Std::Short } else { Std::Open });
                app.wiz.warn = None;
                app.wiz.accepted = app.wiz.measured(if s == Std::Load { Std::Short } else { Std::Open }).is_some();
            }
        });

        draw_device(&mut cols[1], s, busy);
    });
}

/// A drawing of the analyzer with an arrow to the port to use (CH0 = reflection, S11).
fn draw_device(ui: &mut egui::Ui, s: Std, busy: bool) {
    let (resp, p) = ui.allocate_painter(egui::vec2(ui.available_width().min(420.0), 380.0), egui::Sense::hover());
    let r = resp.rect;
    let clock = ui.input(|i| i.time);
    if !busy {
        ui.ctx().request_repaint();
    }
    let body = egui::Rect::from_center_size(Pos2::new(r.center().x, r.bottom() - 120.0), egui::vec2(230.0, 230.0));
    p.rect_filled(body, 14.0, Color32::from_gray(45));
    p.rect_stroke(body, 14.0, Stroke::new(2.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
    let screen = body.shrink2(egui::vec2(18.0, 30.0)).translate(egui::vec2(0.0, 26.0));
    p.rect_filled(screen, 6.0, Color32::from_rgb(15, 30, 48));
    p.text(screen.center(), Align2::CENTER_CENTER, "NanoVNA", FontId::proportional(18.0), Color32::from_gray(120));

    // On the H4 held with the ports on top, CH0 (S11) is the RIGHT-hand connector.
    let ch0 = Pos2::new(body.right() - 58.0, body.top());
    let ch1 = Pos2::new(body.left() + 58.0, body.top());
    for (pos, name, active) in [(ch0, "CH0", true), (ch1, "CH1", false)] {
        let col = if active { BLUE } else { Color32::from_gray(110) };
        p.circle_filled(pos, 12.0, Color32::from_gray(25));
        p.circle_stroke(pos, 12.0, Stroke::new(3.0, col));
        p.circle_filled(pos, 3.0, col);
        p.text(pos + egui::vec2(0.0, 26.0), Align2::CENTER_CENTER, name, FontId::proportional(14.0), col);
    }
    p.text(ch0 + egui::vec2(0.0, 44.0), Align2::CENTER_CENTER, t("S11 / reflection"), FontId::proportional(12.0), BLUE);
    p.text(ch1 + egui::vec2(0.0, 44.0), Align2::CENTER_CENTER, t("not used"), FontId::proportional(12.0), Color32::from_gray(110));

    // The standard hovering above CH0, with a bobbing arrow pointing down at the port.
    let bob = ((clock * 3.0).sin() * 5.0) as f32;
    let icon = Pos2::new(ch0.x, ch0.y - 118.0 + if busy { 40.0 } else { bob });
    p.circle_filled(icon, 24.0, Color32::from_gray(60));
    p.circle_stroke(icon, 24.0, Stroke::new(2.0, Color32::from_gray(190)));
    match s {
        Std::Open => {
            p.circle_stroke(icon, 6.0, Stroke::new(2.0, Color32::from_gray(200)));
            p.text(icon + egui::vec2(0.0, 40.0), Align2::CENTER_CENTER, t("OPEN (nothing)"), FontId::proportional(13.0), Color32::WHITE);
        }
        Std::Short => {
            p.line_segment([icon + egui::vec2(-14.0, 0.0), icon + egui::vec2(14.0, 0.0)], Stroke::new(5.0, Color32::from_rgb(230, 180, 60)));
            p.text(icon + egui::vec2(0.0, 40.0), Align2::CENTER_CENTER, "SHORT", FontId::proportional(13.0), Color32::WHITE);
        }
        Std::Load => {
            let z = [(-16.0, 0.0), (-10.0, 0.0), (-7.0, -9.0), (-1.0, 9.0), (5.0, -9.0), (10.0, 0.0), (16.0, 0.0)];
            let pts: Vec<Pos2> = z.iter().map(|(x, y)| icon + egui::vec2(*x, *y)).collect();
            p.add(egui::Shape::line(pts, Stroke::new(2.5, Color32::from_rgb(120, 220, 120))));
            p.text(icon + egui::vec2(0.0, 40.0), Align2::CENTER_CENTER, t("50 Ω LOAD"), FontId::proportional(13.0), Color32::WHITE);
        }
    }
    let tip = Pos2::new(ch0.x, ch0.y - 14.0);
    let tail = Pos2::new(ch0.x, ch0.y - 56.0 + if busy { 0.0 } else { bob });
    if !busy {
        p.line_segment([tail, tip], Stroke::new(4.0, AMBER));
        p.add(egui::Shape::convex_polygon(vec![tip + egui::vec2(0.0, 8.0), tip + egui::vec2(-9.0, -8.0), tip + egui::vec2(9.0, -8.0)], AMBER, Stroke::NONE));
    }
}

fn verify(app: &mut App, ui: &mut egui::Ui) {
    header(ui, 5, t("Check the calibration"));
    ui.label(RichText::new(t("Calibration saved ✔")).color(GREEN).size(18.0));
    ui.add_space(6.0);
    ui.label(t("As a final test, measure the LOAD once more. After correction it should look like a perfect 50 Ω, which means almost nothing reflected."));
    ui.label(RichText::new(t("Leave the LOAD connected and press the button.")).strong());
    ui.add_space(10.0);
    let busy = app.wiz.pending.is_some();
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(t("Checking…"));
        });
    } else if ui.add_enabled(app.connected(), egui::Button::new(RichText::new(t("Check with LOAD")).size(18.0)).min_size(egui::vec2(220.0, 38.0))).clicked() {
        app.wiz_measure(Purpose::Verify);
    }
    if let Some((db, grade)) = app.wiz.verify {
        ui.add_space(10.0);
        let (txt, col) = match grade {
            Grade::Excellent => (t("Excellent: the calibration is accurate."), GREEN),
            Grade::Good => (t("Good: accurate enough for antenna work."), Color32::from_rgb(170, 210, 90)),
            Grade::Fair => (t("Fair: usable, but redo it if you need accuracy. Check that the connectors are clean and tight."), AMBER),
            Grade::Poor => (t("Poor: something went wrong. Calibrate again and make sure each piece is the right one and fully tightened."), RED),
        };
        ui.label(RichText::new(tf("Worst-case return loss {} dB over the whole range", vec![format!("{:.0}", db)])).size(18.0));
        ui.label(RichText::new(txt).color(col));
        ui.small(t("Return loss: higher is better. Above 30 dB means less than 0.1 % of the power comes back."));
    }
    if let Some(e) = &app.wiz.error {
        ui.label(RichText::new(e.clone()).color(RED));
    }
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let label = t(if app.wiz.verify.is_some() { "Finish  →" } else { "Skip the check  →" });
        if ui.add_enabled(!busy, egui::Button::new(label).min_size(egui::vec2(160.0, 32.0))).clicked() {
            app.wiz.step = Step::Done;
        }
        if app.wiz.verify.is_some_and(|(_, g)| matches!(g, Grade::Fair | Grade::Poor)) && ui.button(t("Calibrate again")).clicked() {
            app.wiz = Wizard::default();
        }
    });
}

fn done(app: &mut App, ui: &mut egui::Ui) {
    header(ui, 5, t("All done"));
    if let Some(c) = &app.wiz.cal {
        ui.label(RichText::new(tf("✔ {} is calibrated ({}).", vec![c.name.clone(), fmt_range(c.range().0, c.range().1)])).color(GREEN).size(18.0));
    }
    ui.add_space(6.0);
    ui.label(t("The app now applies this calibration by itself whenever your sweep stays inside that range. It is saved on this computer, so you do not have to redo it next time."));
    ui.add_space(6.0);
    egui::Frame::group(ui.style()).fill(Color32::from_rgb(30, 50, 70)).show(ui, |ui| {
        ui.label(t("Good to know: this calibration sits on top of whatever calibration the analyzer itself holds. If you recalibrate or change the calibration on the analyzer, redo this one too. Recalibrate if the cable, adapter or temperature changes a lot."));
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if ui.add(egui::Button::new(RichText::new(t("Measure an antenna")).size(16.0)).min_size(egui::vec2(200.0, 34.0))).clicked() {
            app.tab = super::Tab::Antenna;
            app.wiz = Wizard::default();
        }
        if ui.button(t("Calibrate another range")).clicked() {
            app.wiz = Wizard::default();
        }
    });
}
