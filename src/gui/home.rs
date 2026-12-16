//! Start screen: big tiles, like DipStick's main menu.
use super::i18n::{t, tf};
use super::{App, Tab, AMBER, BLUE, GREEN};
use eframe::egui::{self, Align2, Color32, FontId, RichText, Stroke};

fn tile(ui: &mut egui::Ui, size: egui::Vec2, title: &str, desc: &str, status: (String, Color32), accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, 12.0, if hover { Color32::from_gray(58) } else { Color32::from_gray(40) });
    p.rect_stroke(rect, 12.0, Stroke::new(if hover { 2.0 } else { 1.0 }, if hover { accent } else { Color32::from_gray(75) }), egui::StrokeKind::Inside);
    p.rect_filled(egui::Rect::from_min_size(rect.min + egui::vec2(16.0, 12.0), egui::vec2(34.0, 3.0)), 2.0, accent);
    p.text(rect.min + egui::vec2(16.0, 32.0), Align2::LEFT_CENTER, title, FontId::proportional(21.0), Color32::WHITE);
    let galley = p.layout(desc.to_owned(), FontId::proportional(13.5), Color32::from_gray(190), size.x - 32.0);
    p.galley(rect.min + egui::vec2(16.0, 50.0), galley, Color32::from_gray(190));
    // the status sits top right, so it never fights with the description
    p.text(rect.right_top() + egui::vec2(-14.0, 32.0), Align2::RIGHT_CENTER, status.0, FontId::proportional(12.5), status.1);
    resp.clicked()
}

fn step(ui: &mut egui::Ui, n: u32, ok: bool, text: &str) {
    let (col, mark) = if ok { (GREEN, "✔") } else { (AMBER, "○") };
    ui.label(RichText::new(format!("{mark}  {n}. {text}")).color(col).size(16.0));
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            step(ui, 1, app.connected(), t(if app.connected() { "Analyzer connected" } else { "Plug in the analyzer" }));
            ui.add_space(24.0);
            step(ui, 2, !app.cals.is_empty(), t(if app.cals.is_empty() { "Calibrate once (2 minutes)" } else { "Calibrated" }));
            ui.add_space(24.0);
            step(ui, 3, app.connected(), t("Measure your antenna"));
        });
        ui.add_space(12.0);

        let gap = 14.0;
        // As many columns as fit comfortably, so the whole menu stays in view on a small window.
        let cols = if ui.available_width() >= 1150.0 { 4 } else if ui.available_width() >= 700.0 { 3 } else { 2 };
        let w = ((ui.available_width() - (cols as f32 - 1.0) * gap) / cols as f32).floor().min(380.0);
        let size = egui::vec2(w, 112.0);
        let n_cal = app.cals.len();
        let n_saved = app.saved.items.len();
        let cal_status = if n_cal == 0 { (t("Not calibrated yet").to_string(), AMBER) } else { (tf("✔ {} range{} saved", vec![n_cal.to_string(), if super::i18n::sv() { String::new() } else if n_cal == 1 { String::new() } else { "s".into() }]), GREEN) };
        let saved_status = (tf("{} saved", vec![n_saved.to_string()]), Color32::from_gray(150));

        let tiles: [(Tab, &str, &str, (String, Color32), Color32); 13] = [
            (Tab::Antenna, t("Antenna Check"), t("Pick a band and see the SWR, the best frequency and how to trim the antenna."), (String::new(), BLUE), BLUE),
            (Tab::Tune, t("Tune Mode"), t("One big live SWR number while you adjust the antenna. Shows if you are getting better."), (String::new(), BLUE), Color32::from_rgb(120, 220, 120)),
            (Tab::Multiband, t("Multi-band Scan"), t("Measures every band in one go and shows which ones the antenna works on."), (String::new(), BLUE), Color32::from_rgb(255, 160, 80)),
            (Tab::Cable, t("Cable Check"), t("Length, loss and faults of a coax cable: where is the break, and is it still good?"), (String::new(), BLUE), Color32::from_rgb(80, 200, 200)),
            (Tab::Choke, t("Choke Check"), t("Impedance of a common-mode choke, balun or ferrite across the HF bands."), (String::new(), BLUE), Color32::from_rgb(230, 120, 160)),
            (Tab::ChokeLib, t("Choke Library"), t("Every choke you have measured: compare them, print data sheets, and find the right number of turns."), (String::new(), BLUE), Color32::from_rgb(230, 120, 160)),
            (Tab::Filter, t("Filter Check"), t("Insertion loss, bandwidth and Q of a filter, crystal or trap, measured with S21."), (String::new(), BLUE), Color32::from_rgb(240, 200, 90)),
            (Tab::Log, t("SWR Over Time"), t("Logs the SWR for minutes or hours: how the antenna behaves in rain, wind and heat."), (String::new(), BLUE), Color32::from_rgb(110, 200, 190)),
            (Tab::Match, t("Match Helper"), t("Which coil and capacitor bring the antenna to 50 Ω? Measures it and suggests the parts."), (String::new(), BLUE), Color32::from_rgb(240, 140, 110)),
            (Tab::Parts, t("Parts Meter"), t("Inductance, capacitance, Q and self-resonance of a loose coil or capacitor."), (String::new(), BLUE), Color32::from_rgb(150, 200, 255)),
            (Tab::Saved, t("Saved Results"), t("Keep measurements and compare before and after."), saved_status, Color32::from_rgb(170, 120, 230)),
            (Tab::Calibrate, t("Calibrate"), t("Removes the errors of cable and connectors, so the numbers can be trusted."), cal_status, AMBER),
            (Tab::Charts, t("Advanced"), t("Smith chart, impedance, S21 and markers for the full picture."), (String::new(), BLUE), Color32::from_gray(160)),
        ];
        for row in tiles.chunks(cols) {
            ui.horizontal(|ui| {
                for (tab, title, desc, status, accent) in row {
                    if tile(ui, size, title, desc, status.clone(), *accent) {
                        app.tab = *tab;
                    }
                    ui.add_space(gap - ui.spacing().item_spacing.x);
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }

        if !app.connected() {
            ui.add_space(6.0);
            ui.label(RichText::new(app.status.clone()).color(AMBER));
        }
        super::updatecheck::show(&mut app.update, ui);
    });
}
