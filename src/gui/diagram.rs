//! Connection drawings for the guided screens. Schematic, drawn in code: they show what goes
//! where, not what the parts look like. Same convention as the calibration guide: on the H4 the
//! ports are on top and CH0 (S11) is the right-hand connector.
use super::{AMBER, BLUE, GREEN, RED};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

pub const W: f32 = 420.0;
pub const H: f32 = 250.0;
const COPPER: Color32 = Color32::from_rgb(230, 150, 70);
const CH1_COL: Color32 = Color32::from_rgb(120, 220, 140);

#[derive(Clone, Copy, PartialEq)]
pub enum Dut {
    /// Short link where the choke will go (the through reference).
    Link,
    /// Wire or coax wound through a ferrite core.
    Ferrite,
    /// A coil of coax, centre conductor and shield joined at both ends.
    CoaxChoke,
    /// A filter (box with connectors) between the two ports.
    Filter,
}

#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Open,
    Short,
    Antenna,
}

fn txt(p: &Painter, pos: Pos2, a: Align2, s: &str, size: f32, col: Color32) {
    p.text(pos, a, super::i18n::t(s), FontId::proportional(size), col);
}

fn coax(p: &Painter, pts: Vec<Pos2>) {
    p.add(Shape::line(pts.clone(), Stroke::new(9.0, Color32::from_gray(95))));
    p.add(Shape::line(pts, Stroke::new(3.0, Color32::from_gray(190))));
}

fn wire(p: &Painter, pts: Vec<Pos2>) {
    p.add(Shape::line(pts, Stroke::new(3.5, COPPER)));
}

fn port(p: &Painter, pos: Pos2, name: &str, sub: &str, col: Color32) {
    p.circle_filled(pos, 12.0, Color32::from_gray(25));
    p.circle_stroke(pos, 12.0, Stroke::new(3.0, col));
    p.circle_filled(pos, 3.0, col);
    txt(p, pos + egui::vec2(0.0, 24.0), Align2::CENTER_CENTER, name, 13.0, col);
    txt(p, pos + egui::vec2(0.0, 40.0), Align2::CENTER_CENTER, sub, 11.0, col);
}

/// Body at the bottom of the picture. Returns (CH1, CH0).
fn device(p: &Painter, r: Rect, ch1_used: bool) -> (Pos2, Pos2) {
    let body = Rect::from_min_max(Pos2::new(r.center().x - 150.0, r.bottom() - 84.0), Pos2::new(r.center().x + 150.0, r.bottom() - 6.0));
    p.rect_filled(body, 12.0, Color32::from_gray(45));
    p.rect_stroke(body, 12.0, Stroke::new(2.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
    let ch0 = Pos2::new(body.center().x + 90.0, body.top());
    let ch1 = Pos2::new(body.center().x - 90.0, body.top());
    port(p, ch0, "CH0", "S11", BLUE);
    port(p, ch1, "CH1", if ch1_used { "S21" } else { "not used" }, if ch1_used { CH1_COL } else { Color32::from_gray(110) });
    txt(p, Pos2::new(body.center().x, body.bottom() - 14.0), Align2::CENTER_CENTER, "NanoVNA", 15.0, Color32::from_gray(130));
    (ch1, ch0)
}

fn frame(ui: &mut egui::Ui, title: &str, active: bool) -> (Painter, Rect) {
    let (resp, p) = ui.allocate_painter(egui::vec2(W, H), egui::Sense::hover());
    let r = resp.rect;
    let col = if active { BLUE } else { Color32::from_gray(70) };
    p.rect_stroke(r, 10.0, Stroke::new(if active { 2.5 } else { 1.0 }, col), egui::StrokeKind::Inside);
    txt(&p, r.left_top() + egui::vec2(12.0, 14.0), Align2::LEFT_CENTER, title, 15.0, if active { Color32::WHITE } else { Color32::from_gray(160) });
    (p, r)
}

/// The choke fixture: both ports used, the part under test between them.
pub fn bench(ui: &mut egui::Ui, dut: Dut, title: &str, active: bool) {
    let (p, r) = frame(ui, title, active);
    let (ch1, ch0) = device(&p, r, true);
    let cx = r.center().x;
    let yc = r.top() + 112.0;
    let half = match dut {
        Dut::Link => 26.0,
        Dut::Ferrite => 44.0,
        Dut::CoaxChoke => 80.0,
        Dut::Filter => 58.0,
    };
    coax(&p, vec![ch1, Pos2::new(ch1.x, yc), Pos2::new(cx - half, yc)]);
    coax(&p, vec![ch0, Pos2::new(ch0.x, yc), Pos2::new(cx + half, yc)]);
    txt(&p, Pos2::new(ch1.x - 12.0, (ch1.y + yc) / 2.0), Align2::RIGHT_CENTER, "short coax", 11.0, Color32::from_gray(150));
    txt(&p, Pos2::new(ch0.x + 12.0, (ch0.y + yc) / 2.0), Align2::LEFT_CENTER, "short coax", 11.0, Color32::from_gray(150));
    match dut {
        Dut::Link => {
            wire(&p, vec![Pos2::new(cx - half, yc), Pos2::new(cx + half, yc)]);
            txt(&p, Pos2::new(cx, yc - 22.0), Align2::CENTER_CENTER, "short link", 13.0, COPPER);
            txt(&p, Pos2::new(cx, yc - 40.0), Align2::CENTER_CENTER, "(the part you test goes here later)", 11.0, Color32::from_gray(150));
        }
        Dut::Ferrite => {
            let bg = ui.visuals().panel_fill;
            p.circle_filled(Pos2::new(cx, yc), 34.0, Color32::from_rgb(78, 70, 70));
            p.circle_filled(Pos2::new(cx, yc), 13.0, bg);
            wire(&p, vec![Pos2::new(cx - half, yc), Pos2::new(cx - 30.0, yc)]);
            wire(&p, vec![Pos2::new(cx + 30.0, yc), Pos2::new(cx + half, yc)]);
            for k in 0..4 {
                let a = -2.6 + k as f32 * 0.55;
                let (s, c) = a.sin_cos();
                wire(&p, vec![Pos2::new(cx + c * 38.0, yc + s * 38.0), Pos2::new(cx + c * 9.0, yc + s * 9.0)]);
            }
            txt(&p, Pos2::new(cx, yc - 52.0), Align2::CENTER_CENTER, "ferrite core, wire through it", 13.0, COPPER);
        }
        Dut::Filter => {
            let body = Rect::from_center_size(Pos2::new(cx, yc), egui::vec2(116.0, 56.0));
            p.rect_filled(body, 6.0, Color32::from_rgb(70, 76, 92));
            p.rect_stroke(body, 6.0, Stroke::new(2.0, Color32::from_gray(170)), egui::StrokeKind::Inside);
            txt(&p, Pos2::new(cx, yc), Align2::CENTER_CENTER, "FILTER", 15.0, Color32::WHITE);
            txt(&p, Pos2::new(cx - 40.0, yc + 40.0), Align2::CENTER_CENTER, "IN", 11.0, Color32::from_gray(160));
            txt(&p, Pos2::new(cx + 40.0, yc + 40.0), Align2::CENTER_CENTER, "OUT", 11.0, Color32::from_gray(160));
            txt(&p, Pos2::new(cx, yc - 42.0), Align2::CENTER_CENTER, "filter, crystal or trap", 13.0, COPPER);
        }
        Dut::CoaxChoke => {
            for k in 0..3 {
                let c = Pos2::new(cx - 38.0 + k as f32 * 38.0, yc);
                let pts: Vec<Pos2> = (0..=24).map(|i| {
                    let a = i as f32 / 24.0 * std::f32::consts::TAU;
                    c + egui::vec2(a.cos() * 24.0, a.sin() * 22.0)
                }).collect();
                p.add(Shape::line(pts.clone(), Stroke::new(7.0, Color32::from_gray(95))));
                p.add(Shape::line(pts, Stroke::new(2.5, Color32::from_gray(190))));
            }
            wire(&p, vec![Pos2::new(cx - half, yc), Pos2::new(cx - 62.0, yc)]);
            wire(&p, vec![Pos2::new(cx + 62.0, yc), Pos2::new(cx + half, yc)]);
            for x in [cx - half, cx + half] {
                p.circle_filled(Pos2::new(x, yc), 6.0, COPPER);
            }
            txt(&p, Pos2::new(cx, yc - 44.0), Align2::CENTER_CENTER, "coax choke (a coil of coax)", 13.0, COPPER);
            txt(&p, Pos2::new(cx, yc - 62.0), Align2::CENTER_CENTER, "orange dots: centre wire and shield joined", 11.0, COPPER);
        }
    }
}

/// Cable Check: one cable on CH0, a long coil, and what sits on the far end.
pub fn cable(ui: &mut egui::Ui, end: End, title: &str, active: bool) {
    let (p, r) = frame(ui, title, active);
    let (_, ch0) = device(&p, r, false);
    let yc = r.top() + 84.0;
    let cx = r.center().x + 30.0;
    let mut pts = vec![ch0, Pos2::new(ch0.x, yc + 20.0)];
    // a few loops of cable, drawn as a wavy run to the right
    for i in 0..=36 {
        let t = i as f32 / 36.0;
        pts.push(Pos2::new(ch0.x - 18.0 - t * 90.0, yc + 20.0 - (t * 20.0) + (t * std::f32::consts::TAU * 3.0).sin() * 16.0));
    }
    let tip = *pts.last().unwrap();
    coax(&p, pts);
    txt(&p, Pos2::new(ch0.x + 14.0, ch0.y - 40.0), Align2::LEFT_CENTER, "the cable you test", 12.0, Color32::from_gray(160));
    let _ = cx;
    match end {
        End::Open => {
            p.circle_stroke(tip + egui::vec2(-12.0, 0.0), 6.0, Stroke::new(2.0, Color32::from_gray(210)));
            txt(&p, tip + egui::vec2(-12.0, -26.0), Align2::CENTER_CENTER, "far end OPEN", 13.0, Color32::WHITE);
            txt(&p, tip + egui::vec2(-12.0, -42.0), Align2::CENTER_CENTER, "(nothing connected)", 11.0, Color32::from_gray(150));
        }
        End::Short => {
            p.line_segment([tip + egui::vec2(-6.0, -9.0), tip + egui::vec2(-6.0, 9.0)], Stroke::new(5.0, AMBER));
            txt(&p, tip + egui::vec2(-12.0, -26.0), Align2::CENTER_CENTER, "far end SHORTED", 13.0, Color32::WHITE);
            txt(&p, tip + egui::vec2(-12.0, -42.0), Align2::CENTER_CENTER, "(centre and shield joined)", 11.0, Color32::from_gray(150));
        }
        End::Antenna => {
            let a = tip + egui::vec2(-12.0, 0.0);
            p.line_segment([a, a + egui::vec2(0.0, -30.0)], Stroke::new(3.0, Color32::from_gray(210)));
            p.line_segment([a + egui::vec2(-12.0, -42.0), a + egui::vec2(0.0, -30.0)], Stroke::new(3.0, Color32::from_gray(210)));
            p.line_segment([a + egui::vec2(12.0, -42.0), a + egui::vec2(0.0, -30.0)], Stroke::new(3.0, Color32::from_gray(210)));
            txt(&p, a + egui::vec2(0.0, -58.0), Align2::CENTER_CENTER, "antenna or any load", 12.0, Color32::WHITE);
        }
    }
}

#[derive(Clone, Copy)]
pub enum Mistake {
    Good,
    LongLeads,
    GroundGap,
}

/// Small do / don't cards.
pub fn mistake(ui: &mut egui::Ui, m: Mistake) {
    let (resp, p) = ui.allocate_painter(egui::vec2(200.0, 110.0), egui::Sense::hover());
    let r = resp.rect;
    let (ok, label) = match m {
        Mistake::Good => (true, "Short, straight leads"),
        Mistake::LongLeads => (false, "Long or looped leads"),
        Mistake::GroundGap => (false, "Grounds not joined"),
    };
    let col = if ok { GREEN } else { RED };
    p.rect_stroke(r, 8.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Inside);
    txt(&p, r.left_top() + egui::vec2(10.0, 14.0), Align2::LEFT_CENTER, &format!("{} {}", if ok { "✔" } else { "✗" }, super::i18n::t(label)), 13.0, col);
    let y = r.center().y + 8.0;
    let (a, b) = (Pos2::new(r.left() + 24.0, y), Pos2::new(r.right() - 24.0, y));
    let box_ = |c: Pos2| p.rect_filled(Rect::from_center_size(c, egui::vec2(16.0, 22.0)), 3.0, Color32::from_gray(60));
    box_(a);
    box_(b);
    match m {
        Mistake::Good => wire(&p, vec![a, b]),
        Mistake::LongLeads => {
            let pts: Vec<Pos2> = (0..=40).map(|i| {
                let t = i as f32 / 40.0;
                let x = a.x + t * (b.x - a.x);
                Pos2::new(x + (t * std::f32::consts::TAU * 2.0).sin() * 14.0, y - (t * std::f32::consts::PI).sin() * 34.0 - (t * std::f32::consts::TAU * 2.0).cos() * 6.0 + 6.0)
            }).collect();
            wire(&p, pts);
        }
        Mistake::GroundGap => {
            wire(&p, vec![a, b]);
            let (ga, gb) = (Pos2::new(a.x, y + 22.0), Pos2::new(b.x, y + 22.0));
            p.line_segment([ga, Pos2::new(ga.x + 50.0, ga.y)], Stroke::new(2.5, Color32::from_gray(170)));
            p.line_segment([Pos2::new(gb.x - 50.0, gb.y), gb], Stroke::new(2.5, Color32::from_gray(170)));
            txt(&p, Pos2::new(r.center().x, y + 22.0), Align2::CENTER_CENTER, "gap", 11.0, RED);
        }
    }
}
