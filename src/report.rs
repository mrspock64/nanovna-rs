//! A printable antenna report: one self-contained HTML page with a table, the notes and a
//! chart of every measurement. Open it in a browser and print it, or save it as PDF.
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
}
