//! Developer aids for demos and screenshots: made-up measurements, never real ones.
//! NANOVNA_MULTI_DEMO, NANOVNA_CHARTS_DEMO and NANOVNA_SAVED_DEMO fill the matching screen
//! with a synthetic antenna so it can be shown without a connected analyzer.
use super::multiband::BandResult;
use super::App;
use nanovna::bands::BANDS;
use nanovna::complex::C;
use nanovna::results::SavedResult;
use nanovna::vna::swr;
use nanovna::Sweep;

/// Reflection coefficient of a made-up antenna with series resonances at `res` (MHz).
fn gamma(f_mhz: f64, res: &[f64], r: f64, q: f64) -> C {
    let fr = res.iter().copied().min_by(|a, b| (f_mhz / a).ln().abs().total_cmp(&(f_mhz / b).ln().abs())).unwrap_or(f_mhz);
    let z = C::new(r, q * (f_mhz / fr - fr / f_mhz));
    (z - C::new(50.0, 0.0)) / (z + C::new(50.0, 0.0))
}

fn sweep(a: u64, b: u64, n: usize, res: &[f64], r: f64, q: f64) -> Sweep {
    let freqs: Vec<u64> = (0..n).map(|i| a + ((b - a) as f64 * i as f64 / (n - 1) as f64).round() as u64).collect();
    let s11 = freqs.iter().map(|&f| gamma(f as f64 / 1e6, res, r, q)).collect();
    Sweep { freqs, s11, s21: vec![C::ZERO; n] }
}

pub fn apply(app: &mut App) {
    let env = |k: &str| std::env::var(k).is_ok();
    if env("NANOVNA_MULTI_DEMO") {
        app.demo_view = true;
        // A fan dipole-ish antenna: good on 40, 20 and 10 m, passable on 15 m, hopeless elsewhere.
        let res = [7.08, 14.14, 21.4, 28.6, 145.0];
        app.scan.results = BANDS
            .iter()
            .map(|b| {
                let s = sweep((b.start * 1e6) as u64, (b.stop * 1e6) as u64, 41, &res, 46.0, 130.0);
                Some(BandResult { swrs: s.s11.iter().map(|g| swr(*g)).collect(), freqs: s.freqs, calibrated: true })
            })
            .collect();
        app.scan.done = BANDS.len();
    }
    if env("NANOVNA_CHARTS_DEMO") {
        app.demo_view = true;
        app.live = false;
        let (a, b) = app.spec.hz();
        let raw = sweep(a, b, app.spec.points, &[14.12], 46.0, 3000.0);
        app.raw = Some(raw);
        app.recompute();
        app.marker = app.marker.min(app.spec.points.saturating_sub(1));
    }
    if env("NANOVNA_SAVED_DEMO") {
        let mk = |id: &str, name: &str, fr: f64, r: f64, age: u64, ant: &str, note: &str| {
            let s = sweep(14_000_000, 14_350_000, 71, &[fr], r, 150.0);
            SavedResult { id: id.into(), name: name.into(), created_unix: 1_797_000_000 - age, freqs: s.freqs, s11: s.s11, calibrated: true, cal_name: Some("HF, alla band".into()), antenna: ant.into(), note: note.into() }
        };
        app.saved.items = vec![
            mk("d", "Vertikal 20 m", 14.22, 52.0, 200, "Vertikal 20 m", "Nya radialer."),
            mk("c", "Dipol efter kapning", 14.18, 49.0, 0, "Dipol 20 m", "Kapade 12 cm per sida."),
            mk("b", "Dipol före kapning", 13.92, 44.0, 3600, "Dipol 20 m", "Torrt väder, kabel 15 m RG-213."),
            mk("a", "Dipol, första försöket", 13.70, 40.0, 90000, "Dipol 20 m", ""),
        ];
        app.saved.reset_shown();
    }
}
