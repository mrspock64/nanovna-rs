//! A printable antenna report: one self-contained HTML page with a table, the notes and a
//! chart of every measurement. Open it in a browser and print it, or save it as PDF.
use crate::bands::BANDS;
use crate::choke::{self, Spec};
use crate::chokelib::SavedChoke;
use crate::results::SavedResult;
use crate::store::fmt_date;
use crate::vna::swr;
use std::fmt::Write;

pub struct Labels {
    pub title: &'static str,
    pub antenna: &'static str,
    pub made: &'static str,
    pub name: &'static str,
    pub date: &'static str,
    pub best: &'static str,
    pub at: &'static str,
    pub width: &'static str,
    pub cal: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub note: &'static str,
    pub chart: &'static str,
    pub summary_better: &'static str,
    pub summary_same: &'static str,
    pub footer: &'static str,
}

pub fn labels(sv: bool) -> Labels {
    if sv {
        Labels {
            title: "Antennrapport",
            antenna: "Antenn",
            made: "Skapad",
            name: "Mätning",
            date: "Datum",
            best: "Bästa SWR",
            at: "Vid (MHz)",
            width: "Bredd SWR ≤ 2 (kHz)",
            cal: "Kalibrerad",
            yes: "ja",
            no: "nej",
            note: "Anteckning",
            chart: "SWR över frekvens",
            summary_better: "Första mätningen hade bästa SWR {a} vid {fa} MHz. Senaste har {b} vid {fb} MHz.",
            summary_same: "Bara en mätning hittills.",
            footer: "Skapad med nanovna-rs. Mätningar utan kalibrering kan avvika, särskilt nära SWR 1.",
        }
    } else {
        Labels {
            title: "Antenna report",
            antenna: "Antenna",
            made: "Created",
            name: "Measurement",
            date: "Date",
            best: "Best SWR",
            at: "At (MHz)",
            width: "Width SWR ≤ 2 (kHz)",
            cal: "Calibrated",
            yes: "yes",
            no: "no",
            note: "Note",
            chart: "SWR over frequency",
            summary_better: "The first measurement had a best SWR of {a} at {fa} MHz. The latest has {b} at {fb} MHz.",
            summary_same: "Only one measurement so far.",
            footer: "Made with nanovna-rs. Measurements without calibration can be off, especially near SWR 1.",
        }
    }
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const COLORS: [&str; 6] = ["#2e8bff", "#ff7a1f", "#1fbf75", "#d6409f", "#c9a400", "#8a5be0"];

fn chart(items: &[&SavedResult]) -> String {
    let (w, h, l, r, t, b) = (900.0, 360.0, 56.0, 16.0, 14.0, 40.0);
    let fmin = items.iter().filter_map(|x| x.freqs.first()).copied().min().unwrap_or(0) as f64 / 1e6;
    let fmax = items.iter().filter_map(|x| x.freqs.last()).copied().max().unwrap_or(1) as f64 / 1e6;
    let span = (fmax - fmin).max(1e-6);
    let (ymin, ymax) = (1.0, 4.0);
    let px = |f: f64| l + (f - fmin) / span * (w - l - r);
    let py = |s: f64| t + (1.0 - (s.clamp(ymin, ymax) - ymin) / (ymax - ymin)) * (h - t - b);
    let mut o = String::new();
    let _ = write!(o, "<svg viewBox=\"0 0 {w} {h}\" width=\"100%\" xmlns=\"http://www.w3.org/2000/svg\" font-family=\"sans-serif\" font-size=\"12\">");
    for s in [1.0, 1.5, 2.0, 3.0, 4.0] {
        let y = py(s);
        let (dash, col) = if s == 2.0 { ("", "#999") } else { (" stroke-dasharray=\"3 4\"", "#ddd") };
        let _ = write!(o, "<line x1=\"{l}\" x2=\"{}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"{col}\"{dash}/><text x=\"{}\" y=\"{:.1}\" text-anchor=\"end\" fill=\"#666\">{s}</text>", w - r, l - 6.0, y + 4.0);
    }
    for k in 0..=5 {
        let f = fmin + span * k as f64 / 5.0;
        let _ = write!(o, "<text x=\"{:.1}\" y=\"{}\" text-anchor=\"middle\" fill=\"#666\">{f:.2}</text>", px(f), h - 18.0);
    }
    let _ = write!(o, "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#666\">MHz</text>", (l + w - r) / 2.0, h - 2.0);
    for (k, x) in items.iter().enumerate() {
        let pts: Vec<String> = x.freqs.iter().zip(&x.s11).map(|(&f, &g)| format!("{:.1},{:.1}", px(f as f64 / 1e6), py(swr(g)))).collect();
        let _ = write!(o, "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"2\" points=\"{}\"/>", COLORS[k % COLORS.len()], pts.join(" "));
    }
    o.push_str("</svg>");
    o
}

/// The report for `antenna` ("" = no name), oldest measurement first.
pub fn html(antenna: &str, items: &[SavedResult], sv: bool, now_unix: u64) -> String {
    let lb = labels(sv);
    let mut v: Vec<&SavedResult> = items.iter().collect();
    v.sort_by_key(|x| x.created_unix);
    let mut o = String::new();
    let _ = write!(
        o,
        "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{} {}</title><style>\
body{{font-family:-apple-system,Helvetica,Arial,sans-serif;max-width:960px;margin:2em auto;padding:0 1em;color:#1b1b1b}}\
h1{{margin-bottom:0}}.meta{{color:#666;margin-top:.2em}}table{{border-collapse:collapse;width:100%;margin:1em 0}}\
th,td{{border-bottom:1px solid #ddd;padding:6px 8px;text-align:left;vertical-align:top}}th{{background:#f4f4f4}}\
.sw{{display:inline-block;width:12px;height:12px;border-radius:2px;margin-right:6px}}.note{{color:#444;font-size:.92em}}\
.sum{{background:#f1f6ff;border-left:4px solid #2e8bff;padding:8px 12px;margin:1em 0}}footer{{color:#888;font-size:.85em;margin-top:2em}}\
@media print{{body{{margin:0}}}}</style></head><body>",
        if sv { "sv" } else { "en" },
        lb.title,
        esc(antenna)
    );
    let _ = write!(o, "<h1>{}</h1><p class=\"meta\">{}: <b>{}</b> &middot; {}: {}</p>", lb.title, lb.antenna, esc(if antenna.is_empty() { "-" } else { antenna }), lb.made, fmt_date(now_unix));
    if let (Some(first), Some(last)) = (v.first(), v.last()) {
        let msg = match (v.len() > 1, first.best(), last.best()) {
            (true, Some((a, fa)), Some((b, fb))) => lb
                .summary_better
                .replace("{a}", &format!("{:.2}", a.min(99.9)))
                .replace("{fa}", &format!("{:.3}", fa as f64 / 1e6))
                .replace("{b}", &format!("{:.2}", b.min(99.9)))
                .replace("{fb}", &format!("{:.3}", fb as f64 / 1e6)),
            _ => lb.summary_same.to_string(),
        };
        let _ = write!(o, "<div class=\"sum\">{msg}</div>");
    }
    let _ = write!(o, "<h2>{}</h2>{}", lb.chart, chart(&v));
    let _ = write!(o, "<table><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>", lb.name, lb.date, lb.best, lb.at, lb.width, lb.cal);
    for (k, x) in v.iter().enumerate() {
        let (b, f) = x.best().map(|(b, f)| (format!("{:.2}", b.min(99.9)), format!("{:.3}", f as f64 / 1e6))).unwrap_or_default();
        let wd = x.band_below(2.0).map(|(a, b)| format!("{:.0}", (b - a) as f64 / 1e3)).unwrap_or_else(|| "-".into());
        let _ = write!(
            o,
            "<tr><td><span class=\"sw\" style=\"background:{}\"></span>{}</td><td>{}</td><td>{b}</td><td>{f}</td><td>{wd}</td><td>{}</td></tr>",
            COLORS[k % COLORS.len()],
            esc(&x.name),
            fmt_date(x.created_unix),
            if x.calibrated { lb.yes } else { lb.no }
        );
        if !x.note.trim().is_empty() {
            let _ = write!(o, "<tr><td colspan=\"6\" class=\"note\"><b>{}:</b> {}</td></tr>", lb.note, esc(x.note.trim()).replace('\n', "<br>"));
        }
    }
    let _ = write!(o, "</table><footer>{}</footer></body></html>", lb.footer);
    o
}


fn fmt_ohm(z: f64) -> String {
    if z >= 1000.0 { format!("{:.1} k\u{3a9}", z / 1000.0) } else { format!("{z:.0} \u{3a9}") }
}

fn rating_sv(r: choke::Rating) -> &'static str {
    match r {
        choke::Rating::Excellent => "Utmärkt",
        choke::Rating::Good => "Bra",
        choke::Rating::Fair => "Hyfsad",
        choke::Rating::Poor => "Svag",
    }
}

fn choke_chart(c: &SavedChoke, spec: &Spec) -> String {
    let rs = c.readings();
    let (w, h, l, r, t, b) = (900.0, 380.0, 60.0, 16.0, 14.0, 40.0);
    let fmin = c.freqs.first().copied().unwrap_or(0) as f64 / 1e6;
    let fmax = c.freqs.last().copied().unwrap_or(1) as f64 / 1e6;
    let span = (fmax - fmin).max(1e-6);
    let top = rs.iter().map(|x| x.abs()).fold(1000.0, f64::max).max(spec.min_ohm * 1.5).max(30_000.0);
    let (lo, hi) = (10f64.log10(), top.log10().ceil());
    let px = |f: f64| l + (f - fmin) / span * (w - l - r);
    let py = |z: f64| t + (1.0 - (z.max(10.0).log10() - lo) / (hi - lo)) * (h - t - b);
    let mut o = String::new();
    let _ = write!(o, "<svg viewBox=\"0 0 {w} {h}\" width=\"100%\" xmlns=\"http://www.w3.org/2000/svg\" font-family=\"sans-serif\" font-size=\"12\">");
    for &bi in &spec.bands {
        if let Some(bd) = BANDS.get(bi) {
            if bd.stop >= fmin && bd.start <= fmax {
                let (a, z) = (px(bd.start.max(fmin)), px(bd.stop.min(fmax)));
                let _ = write!(o, "<rect x=\"{a:.1}\" y=\"{t}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#2e8bff\" opacity=\"0.13\"/><text x=\"{:.1}\" y=\"{}\" text-anchor=\"middle\" fill=\"#2e6fb8\">{}</text>", (z - a).max(3.0), h - t - b, (a + z) / 2.0, t + 12.0, bd.name);
            }
        }
    }
    let mut k = 10f64;
    while k <= 10f64.powf(hi) * 1.001 {
        let y = py(k);
        let _ = write!(o, "<line x1=\"{l}\" x2=\"{}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"#ddd\"/><text x=\"{}\" y=\"{:.1}\" text-anchor=\"end\" fill=\"#666\">{}</text>", w - r, l - 6.0, y + 4.0, fmt_ohm(k));
        k *= 10.0;
    }
    let y = py(spec.min_ohm);
    let _ = write!(o, "<line x1=\"{l}\" x2=\"{}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"#d33\" stroke-dasharray=\"6 4\"/>", w - r);
    for q in 0..=6 {
        let f = fmin + span * q as f64 / 6.0;
        let _ = write!(o, "<text x=\"{:.1}\" y=\"{}\" text-anchor=\"middle\" fill=\"#666\">{f:.1}</text>", px(f), h - 18.0);
    }
    let _ = write!(o, "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#666\">MHz</text>", (l + w - r) / 2.0, h - 2.0);
    let line = |vals: Vec<(f64, f64)>, col: &str, wd: f64| {
        let pts: Vec<String> = vals.iter().map(|&(f, z)| format!("{:.1},{:.1}", px(f), py(z))).collect();
        format!("<polyline fill=\"none\" stroke=\"{col}\" stroke-width=\"{wd}\" points=\"{}\"/>", pts.join(" "))
    };
    o.push_str(&line(c.freqs.iter().zip(&rs).filter(|(_, x)| x.z.re > 10.0).map(|(&f, x)| (f as f64 / 1e6, x.z.re)).collect(), "#ff9a3c", 1.5));
    o.push_str(&line(c.freqs.iter().zip(&rs).map(|(&f, x)| (f as f64 / 1e6, x.abs())).collect(), "#1b6fd8", 2.5));
    o.push_str("</svg>");
    o
}

/// A one-page data sheet for a choke, judged against `spec`. `zcm` is the common-mode loop
/// impedance assumed for the attenuation estimate.
pub fn choke_sheet(c: &SavedChoke, spec: &Spec, zcm: f64, sv: bool, now_unix: u64) -> String {
    let tr = |en: &'static str, s: &'static str| if sv { s } else { en };
    let rs = c.readings();
    let v = choke::verdict(&c.freqs, &rs, spec);
    let mut o = String::new();
    let _ = write!(
        o,
        "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{} {}</title><style>\
body{{font-family:-apple-system,Helvetica,Arial,sans-serif;max-width:960px;margin:2em auto;padding:0 1em;color:#1b1b1b}}\
h1{{margin-bottom:0}}.meta{{color:#666;margin-top:.2em}}table{{border-collapse:collapse;width:100%;margin:.6em 0 1em}}\
th,td{{border-bottom:1px solid #ddd;padding:6px 8px;text-align:left}}th{{background:#f4f4f4}}\
.pass{{background:#e6f7ee;border-left:6px solid #1fbf75}}.fail{{background:#fdeaea;border-left:6px solid #e04444}}\
.verdict{{padding:10px 14px;margin:1em 0;font-size:1.1em}}.ok{{color:#0c7a49;font-weight:600}}.bad{{color:#c22;font-weight:600}}\
.kv td:first-child{{color:#666;width:260px}}footer{{color:#888;font-size:.85em;margin-top:2em}}@media print{{body{{margin:0}}}}</style></head><body>",
        if sv { "sv" } else { "en" },
        tr("Choke data sheet", "Choke-datablad"),
        esc(&c.name)
    );
    let mut meta = vec![format!("{}: {}", tr("Measured", "Uppmätt"), fmt_date(c.created_unix))];
    if !c.core.is_empty() {
        meta.push(format!("{}: {}", tr("Core", "Kärna"), esc(&c.core)));
    }
    if c.turns > 0 {
        meta.push(format!("{}: {}", tr("Turns", "Varv"), c.turns));
    }
    if !c.wire.is_empty() {
        meta.push(format!("{}: {}", tr("Cable", "Kabel"), esc(&c.wire)));
    }
    meta.push(if c.coax { tr("Coax coil", "Koaxspole").to_string() } else { tr("Core with wire/coax through it", "Kärna med tråd/koax genom").to_string() });
    if c.serial > 0 {
        meta.push(format!("{} {}", tr("Serial", "Serienr"), c.serial));
    }
    let _ = write!(o, "<h1>{}</h1><p class=\"meta\">{}</p>", esc(&c.name), meta.join(" &middot; "));
    let names: Vec<&str> = spec.bands.iter().filter_map(|&i| BANDS.get(i)).map(|b| b.name).collect();
    let _ = write!(
        o,
        "<div class=\"verdict {}\"><b>{}</b> &mdash; {} {} {} {}</div>",
        if v.pass { "pass" } else { "fail" },
        if v.pass { tr("PASS", "GODKÄND") } else { tr("FAIL", "UNDERKÄND") },
        tr("requirement: at least", "krav: minst"),
        fmt_ohm(spec.min_ohm),
        tr("across the whole of", "över hela"),
        names.join(", ")
    );
    // bands
    let _ = write!(o, "<h2>{}</h2><table><tr><th>{}</th><th>{}</th><th>R</th><th>X</th><th>{}</th><th>{} ({} {})</th><th></th></tr>", tr("Impedance per band", "Impedans per band"), tr("Band", "Band"), tr("Lowest |Z| in band", "Lägsta |Z| i bandet"), tr("Rating", "Betyg"), tr("Current cut", "Strömdämpning"), tr("loop", "slinga"), fmt_ohm(zcm));
    for bc in &v.bands {
        let bd = &BANDS[bc.band];
        let (z, cut, rt) = match bc.worst {
            Some(wz) => {
                let center = choke::at(&c.freqs, &rs, bd.center() * 1e6).unwrap_or(wz);
                let r = choke::rate(wz.abs());
                let _ = center;
                (format!("{}{}", if wz.limited { "&gt; " } else { "" }, fmt_ohm(wz.abs())), format!("{:.0} dB", choke::attenuation_db(wz.z, zcm)), if sv { rating_sv(r) } else { r.label() })
            }
            None => ("-".into(), "-".into(), "-"),
        };
        let (rr, xx) = match choke::at(&c.freqs, &rs, bd.center() * 1e6) {
            Some(x) => (fmt_ohm(x.z.re.abs()), format!("{}{}", if x.z.im < 0.0 { "\u{2212}" } else { "+" }, fmt_ohm(x.z.im.abs()))),
            None => ("-".into(), "-".into()),
        };
        let _ = write!(o, "<tr><td>{}</td><td>{z}</td><td>{rr}</td><td>{xx}</td><td>{rt}</td><td>{cut}</td><td class=\"{}\">{}</td></tr>", bd.name, if bc.ok { "ok" } else { "bad" }, if bc.ok { "\u{2714}" } else { "\u{2717}" });
    }
    o.push_str("</table>");
    let _ = write!(o, "<h2>{}</h2>{}", tr("Impedance across the range", "Impedans över området"), choke_chart(c, spec));
    let _ = write!(o, "<p style=\"color:#666;font-size:.9em\"><span style=\"color:#1b6fd8\">&#9632;</span> |Z| &nbsp; <span style=\"color:#ff9a3c\">&#9632;</span> R &nbsp; <span style=\"color:#d33\">- - -</span> {}</p>", tr("requirement", "krav"));
    // key numbers
    let _ = write!(o, "<h2>{}</h2><table class=\"kv\">", tr("Key numbers", "Nyckeltal"));
    if let Some((f, p)) = choke::peak(&c.freqs, &rs) {
        let _ = write!(o, "<tr><td>{}</td><td>{}{} {} {:.2} MHz</td></tr>", tr("Highest impedance (resonance)", "Högsta impedans (resonans)"), if p.limited { "&gt; " } else { "" }, fmt_ohm(p.abs()), tr("at", "vid"), f as f64 / 1e6);
    }
    let us: Vec<String> = choke::usable(&c.freqs, &rs, spec.min_ohm).iter().map(|&(a, b)| format!("{:.2}\u{2013}{:.2} MHz", a as f64 / 1e6, b as f64 / 1e6)).collect();
    let _ = write!(o, "<tr><td>{} {}</td><td>{}</td></tr>", tr("Usable range, at least", "Användbart område, minst"), fmt_ohm(spec.min_ohm), if us.is_empty() { "-".to_string() } else { us.join(", ") });
    if let Some(m) = choke::fit(&c.freqs, &rs) {
        let ex: Vec<String> = m.usable(spec.min_ohm, 0.1e6, 300e6).iter().map(|&(a, b)| format!("{:.2}\u{2013}{:.1} MHz", a / 1e6, b / 1e6)).collect();
        let _ = write!(o, "<tr><td>{}</td><td>R = {}, L = {:.1} &micro;H, C = {:.1} pF, f0 = {:.2} MHz ({} &plusmn;{:.1} dB)</td></tr>", tr("Model (R || L || C)", "Modell (R || L || C)"), fmt_ohm(m.r), m.l * 1e6, m.c * 1e12, m.f0() / 1e6, tr("fit", "passning"), m.rms_db);
        if !ex.is_empty() {
            let _ = write!(o, "<tr><td>{}</td><td>{}</td></tr>", tr("Usable range predicted by the model", "Användbart område enligt modellen"), ex.join(", "));
        }
    }
    o.push_str("</table>");
    if !c.note.trim().is_empty() {
        let _ = write!(o, "<h2>{}</h2><p>{}</p>", tr("Note", "Anteckning"), esc(c.note.trim()).replace('\n', "<br>"));
    }
    let _ = write!(
        o,
        "<footer>{} {} {}. {}</footer></body></html>",
        tr("Made with nanovna-rs,", "Skapad med nanovna-rs,"),
        fmt_date(now_unix),
        tr("Series impedance from S21 against a through reference.", "Serieimpedans från S21 mot en genomgångsreferens."),
        tr("The current cut is an estimate for a common-mode loop of the stated impedance. The real loop is not known.", "Strömdämpningen är en uppskattning för en slinga med angiven impedans. Den verkliga slingan är okänd.")
    );
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complex::C;

    fn res(name: &str, t: u64, g: f64, note: &str) -> SavedResult {
        SavedResult {
            id: t.to_string(),
            name: name.into(),
            created_unix: t,
            freqs: vec![14_000_000, 14_100_000, 14_200_000],
            s11: vec![C::new(0.5, 0.0), C::new(g, 0.0), C::new(0.4, 0.0)],
            calibrated: true,
            cal_name: None,
            antenna: "Dipol 20 m".into(),
            note: note.into(),
        }
    }

    #[test]
    fn report_has_the_parts_and_escapes_text() {
        let items = [res("Före <kapning>", 1_700_000_000, 0.4, "regn & blåst"), res("Efter", 1_700_100_000, 0.05, "")];
        let h = html("Dipol & co", &items, true, 1_700_200_000);
        assert!(h.contains("Antennrapport") && h.contains("Dipol &amp; co"));
        assert!(h.contains("Före &lt;kapning&gt;") && h.contains("regn &amp; blåst"));
        assert!(h.contains("<svg") && h.matches("<polyline").count() == 2);
        // first best 2.33, last best 1.11
        assert!(h.contains("2.33") && h.contains("1.11"));
        let en = html("x", &items[..1], false, 0);
        assert!(en.contains("Antenna report") && en.contains("Only one measurement"));
    }

    #[test]
    fn choke_sheet_has_verdict_bands_and_chart() {
        use crate::choke::Reading;
        let freqs: Vec<u64> = (0..151).map(|i| 1_000_000 + i * 200_000).collect();
        let r: Vec<Reading> = freqs
            .iter()
            .map(|&f| {
                let w = 2.0 * std::f64::consts::PI * f as f64;
                Reading { z: C::ONE / (C::new(1.0 / 8000.0, 0.0) + C::new(0.0, w * 6.5e-12 - 1.0 / (w * 20e-6))), limited: false }
            })
            .collect();
        let mut c = SavedChoke::new("1".into(), "FT240-43 <6 varv>".into(), 1_700_000_000, freqs, &r);
        c.core = "FT240-43".into();
        c.turns = 6;
        let spec = Spec { bands: vec![5], min_ohm: 3000.0 };
        let h = choke_sheet(&c, &spec, 200.0, true, 1_700_100_000);
        assert!(h.contains("GODKÄND") && h.contains("20m") && h.contains("<svg") && h.contains("FT240-43 &lt;6 varv&gt;"));
        assert!(h.contains("Modell") && h.contains("Kärna"));
        let bad = choke_sheet(&c, &Spec { bands: vec![5, 9], min_ohm: 3000.0 }, 200.0, false, 0);
        assert!(bad.contains("FAIL") && bad.contains("Choke data sheet"));
    }
}
