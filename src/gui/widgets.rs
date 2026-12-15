//! Pieces shared by Antenna Check and Tune Mode, so the two screens look and read alike.
use super::i18n::{t, tf};
use super::antenna::verdict;
use super::{AMBER, GREEN};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke};
use nanovna::bands::{Mode, BANDS};

fn mode_color(m: Mode) -> Color32 {
    match m {
        Mode::Cw => Color32::from_rgb(90, 160, 255),
        Mode::Digital => Color32::from_rgb(110, 200, 140),
        Mode::Ssb => Color32::from_rgb(240, 170, 80),
        Mode::Fm => Color32::from_rgb(170, 120, 230),
    }
}

/// The same SWR box on both screens.
pub fn swr_card(ui: &mut egui::Ui, title: &str, swr: Option<f64>) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(250.0);
        ui.vertical_centered(|ui| {
            ui.label(title);
            match swr {
                Some(s) => {
                    let (text, col) = verdict(s);
                    let shown = if s > 99.9 { ">99".to_string() } else { format!("{s:.2}") };
                    ui.label(egui::RichText::new(shown).size(64.0).color(col).strong());
                    ui.label(egui::RichText::new(text).color(col));
                }
                None => {
                    ui.label(egui::RichText::new("…").size(64.0));
                    ui.label(" ");
                }
            }
        });
    });
}

/// Plain-language advice from where the lowest SWR is compared with the target.
pub fn advice(best_swr: f64, best_mhz: f64, target: f64) -> (String, Color32) {
    if best_swr > 3.0 {
        return (t("No clear resonance here. Try a wider range, another band, or check the cable and connector.").into(), AMBER);
    }
    let pct = (best_mhz / target - 1.0) * 100.0;
    if pct.abs() < 0.5 {
        (t("The antenna is tuned right on your target.").into(), GREEN)
    } else if pct > 0.0 {
        (tf("Lowest SWR is {} % above the target: the antenna is a bit too short. Lengthen it by about {} %.", vec![format!("{pct:.1}"), format!("{pct:.1}")]), AMBER)
    } else {
        (tf("Lowest SWR is {} % below the target: the antenna is a bit too long. Shorten it by about {} %.", vec![format!("{:.1}", -pct), format!("{:.1}", -pct)]), AMBER)
    }
}

pub struct Strip {
    /// Frequency range drawn, MHz.
    pub range: (f64, f64),
    pub band: Option<usize>,
    pub target: f64,
    /// Frequency of the lowest SWR.
    pub best: Option<f64>,
    /// Where SWR is below 2:1.
    pub usable: Option<(f64, f64)>,
}

fn triangle(p: &egui::Painter, tip: Pos2, up: bool, col: Color32) {
    let d = if up { 10.0 } else { -10.0 };
    p.add(Shape::convex_polygon(vec![tip, tip + egui::vec2(-7.0, d), tip + egui::vec2(7.0, d)], col, Stroke::NONE));
}

/// A map of the band: its CW / digital / SSB / FM parts, your target, the lowest-SWR point and
/// the stretch under 2:1. Returns the frequency (MHz) if the user clicked on it.
pub fn band_strip(ui: &mut egui::Ui, s: &Strip) -> Option<f64> {
    let (resp, p) = ui.allocate_painter(egui::vec2(ui.available_width(), 88.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("Click to move the target here"));
    let r = resp.rect.shrink2(egui::vec2(8.0, 0.0));
    let (lo, hi) = s.range;
    if hi <= lo || r.width() < 50.0 {
        return None;
    }
    let x = |f: f64| r.left() + ((f - lo) / (hi - lo)) as f32 * r.width();
    let track = Rect::from_min_max(Pos2::new(r.left(), r.top() + 30.0), Pos2::new(r.right(), r.top() + 50.0));
    p.rect_filled(track, 3.0, Color32::from_gray(30));
    if let Some(i) = s.band {
        let b = &BANDS[i];
        let (a, z) = (x(b.start).max(r.left()), x(b.stop).min(r.right()));
        if z > a {
            let in_band = Rect::from_min_max(Pos2::new(a, track.top()), Pos2::new(z, track.bottom()));
            p.rect_filled(in_band, 0.0, Color32::from_gray(66));
            for &(m, s0, s1) in b.plan {
                let (xa, xz) = (x(s0).max(a), x(s1).min(z));
                if xz > xa {
                    let seg = Rect::from_min_max(Pos2::new(xa, track.top()), Pos2::new(xz, track.bottom()));
                    p.rect_filled(seg, 0.0, mode_color(m).gamma_multiply(0.6));
                    if xz - xa > 120.0 {
                        p.text(seg.center(), Align2::CENTER_CENTER, m.label(), FontId::proportional(12.0), Color32::WHITE);
                    }
                }
            }
            p.rect_stroke(in_band, 0.0, Stroke::new(1.0, Color32::from_gray(150)), egui::StrokeKind::Inside);
            p.text(Pos2::new(a + 4.0, track.center().y), Align2::LEFT_CENTER, format!("{:.3}", b.start), FontId::proportional(11.0), Color32::from_gray(235));
            p.text(Pos2::new(z - 4.0, track.center().y), Align2::RIGHT_CENTER, format!("{:.3}", b.stop), FontId::proportional(11.0), Color32::from_gray(235));
        }
    }
    if let Some((a, z)) = s.usable {
        let bar = Rect::from_min_max(Pos2::new(x(a).max(r.left()), track.bottom() + 3.0), Pos2::new(x(z).min(r.right()).max(x(a) + 3.0), track.bottom() + 8.0));
        p.rect_filled(bar, 2.0, GREEN);
    }
    let tx = x(s.target).clamp(r.left(), r.right());
    triangle(&p, Pos2::new(tx, track.top() - 1.0), false, AMBER);
    p.text(Pos2::new(tx.clamp(r.left() + 70.0, r.right() - 70.0), r.top() + 8.0), Align2::CENTER_CENTER, tf("target {} MHz", vec![format!("{:.3}", s.target)]), FontId::proportional(13.0), AMBER);
    if let Some(b) = s.best {
        let bx = x(b).clamp(r.left(), r.right());
        triangle(&p, Pos2::new(bx, track.bottom() + 10.0), true, GREEN);
        p.text(Pos2::new(bx.clamp(r.left() + 90.0, r.right() - 90.0), r.top() + 80.0), Align2::CENTER_CENTER, tf("lowest SWR at {} MHz", vec![format!("{b:.3}")]), FontId::proportional(13.0), GREEN);
    }
    if s.usable.is_some() {
        p.text(Pos2::new(r.right(), r.top() + 62.0), Align2::RIGHT_CENTER, t("green bar: SWR below 2:1"), FontId::proportional(11.0), GREEN);
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            return Some((lo + ((pos.x - r.left()) / r.width()) as f64 * (hi - lo)).clamp(lo, hi));
        }
    }
    None
}

fn dip_card(ui: &mut egui::Ui, side: f32, title: &str, what: &str, col: Color32) {
    let (resp, p) = ui.allocate_painter(egui::vec2(205.0, 128.0), egui::Sense::hover());
    let r = resp.rect;
    p.rect_stroke(r, 8.0, Stroke::new(1.0, Color32::from_gray(70)), egui::StrokeKind::Inside);
    p.text(r.left_top() + egui::vec2(10.0, 14.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), Color32::from_gray(210));
    let plot = Rect::from_min_max(Pos2::new(r.left() + 12.0, r.top() + 30.0), Pos2::new(r.right() - 12.0, r.bottom() - 30.0));
    let cx = plot.center().x;
    let xd = cx + side * plot.width() * 0.22;
    let pts: Vec<Pos2> = (0..=60)
        .map(|i| {
            let px = plot.left() + i as f32 / 60.0 * plot.width();
            let d = (px - xd) / (plot.width() * 0.17);
            Pos2::new(px, plot.bottom() - plot.height() * 0.9 * (1.0 - (-d * d).exp()))
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(2.5, Color32::from_rgb(90, 200, 255))));
    let mut y = plot.top();
    while y < plot.bottom() {
        p.line_segment([Pos2::new(cx, y), Pos2::new(cx, (y + 5.0).min(plot.bottom()))], Stroke::new(1.5, AMBER));
        y += 9.0;
    }
    p.circle_filled(Pos2::new(xd, plot.bottom()), 4.0, GREEN);
    p.text(Pos2::new(r.center().x, r.bottom() - 14.0), Align2::CENTER_CENTER, what, FontId::proportional(13.0), col);
}

/// How to read the SWR curve, with the amber line as your target.
pub fn tune_guide(ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        dip_card(ui, -1.0, t("Dip left of the amber line"), t("Antenna too LONG: shorten it"), AMBER);
        dip_card(ui, 0.0, t("Dip on the amber line"), t("Tuned: leave it alone"), GREEN);
        dip_card(ui, 1.0, t("Dip right of the amber line"), t("Antenna too SHORT: lengthen it"), AMBER);
    });
    ui.label(egui::RichText::new(t("The dip is the antenna's resonance, the green dot its lowest SWR, the amber line your target. A rule of thumb for simple dipoles and verticals.")).small().weak());
}
