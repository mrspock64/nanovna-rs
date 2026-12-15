//! Writes a demo data sheet (synthetic choke) to the path given: `cargo run --example sheet out.html`
use nanovna::choke::{Reading, Spec};
use nanovna::chokelib::SavedChoke;
use nanovna::complex::C;
fn main() {
    let out = std::env::args().nth(1).expect("output path");
    let freqs: Vec<u64> = (0..201).map(|i| 1_000_000 + i * 150_000).collect();
    let rs: Vec<Reading> = freqs
        .iter()
        .map(|&f| {
            let w = 2.0 * std::f64::consts::PI * f as f64;
            Reading { z: C::ONE / (C::new(1.0 / 7000.0, 0.0) + C::new(0.0, w * 3.0e-12 - 1.0 / (w * 40e-6))), limited: false }
        })
        .collect();
    let mut c = SavedChoke::new("1".into(), "FT240-43, 7 varv (DEMO)".into(), 1_797_000_000, freqs, &rs);
    c.core = "FT240-43".into();
    c.turns = 7;
    c.wire = "RG-58".into();
    c.note = "Demodata, inte en riktig mätning.".into();
    let spec = Spec { bands: vec![3, 5, 7], min_ohm: 2000.0 };
    std::fs::write(out, nanovna::report::choke_sheet(&c, &spec, 200.0, true, 1_797_100_000)).unwrap();
}
