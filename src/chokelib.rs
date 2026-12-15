//! A library of measured chokes: what was measured, how it was built, and what it can do.
use crate::choke::Reading;
use crate::complex::C;
use crate::store;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedChoke {
    pub id: String,
    pub name: String,
    pub created_unix: u64,
    pub freqs: Vec<u64>,
    /// Series impedance at each frequency.
    pub z: Vec<C>,
    /// The point was at the measuring limit, so the real value is at least this high.
    pub limited: Vec<bool>,
    /// Coil of coax (true) or a core with wire or coax through it (false).
    #[serde(default)]
    pub coax: bool,
    /// "FT240-43", "mix 31", ...
    #[serde(default)]
    pub core: String,
    /// Turns through the core (or the coil), 0 = not noted.
    #[serde(default)]
    pub turns: u32,
    /// Cable type, e.g. "RG-58".
    #[serde(default)]
    pub wire: String,
    #[serde(default)]
    pub note: String,
    /// Running number in a batch, 0 = none.
    #[serde(default)]
    pub serial: u32,
}

impl SavedChoke {
    pub fn readings(&self) -> Vec<Reading> {
        self.z.iter().zip(self.limited.iter().chain(std::iter::repeat(&false))).map(|(&z, &limited)| Reading { z, limited }).collect()
    }

    pub fn new(id: String, name: String, created_unix: u64, freqs: Vec<u64>, r: &[Reading]) -> Self {
        Self {
            id,
            name,
            created_unix,
            freqs,
            z: r.iter().map(|x| x.z).collect(),
            limited: r.iter().map(|x| x.limited).collect(),
            coax: false,
            core: String::new(),
            turns: 0,
            wire: String::new(),
            note: String::new(),
            serial: 0,
        }
    }

    /// Frequency and reading of the highest impedance.
    pub fn peak(&self) -> Option<(u64, Reading)> {
        crate::choke::peak(&self.freqs, &self.readings())
    }
}

pub fn dir() -> PathBuf {
    store::base().join("chokes")
}

fn safe(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

pub fn save_to(dir: &Path, c: &SavedChoke) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let p = dir.join(format!("{}.json", safe(&c.id)));
    std::fs::write(&p, serde_json::to_vec_pretty(c)?)?;
    Ok(p)
}

pub fn load_from(dir: &Path) -> Vec<SavedChoke> {
    let mut v: Vec<SavedChoke> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

pub fn save(c: &SavedChoke) -> Result<PathBuf> {
    save_to(&dir(), c)
}

/// Newest first.
pub fn load_all() -> Vec<SavedChoke> {
    load_from(&dir())
}

pub fn delete(id: &str) -> Result<()> {
    std::fs::remove_file(dir().join(format!("{}.json", safe(id)))).context("deleting choke")
}

#[derive(Clone, Copy, Debug)]
pub struct Recommendation {
    /// Turns that should put the resonance at the target (not rounded).
    pub turns: f64,
    /// How fast the resonance falls with turns: f ~ turns^exponent. About -1 to -2 is normal.
    pub exponent: f64,
}

/// From chokes built the same way with different turn counts, (turns, resonance Hz): how many
/// turns would put the resonance at `target_hz`. A straight line through ln f against ln turns,
/// so it is a rough guide for a few turns either side of what was measured.
pub fn recommend_turns(pts: &[(f64, f64)], target_hz: f64) -> Option<Recommendation> {
    let pts: Vec<(f64, f64)> = pts.iter().filter(|p| p.0 > 0.0 && p.1 > 0.0).map(|p| (p.0.ln(), p.1.ln())).collect();
    let n = pts.len() as f64;
    if pts.len() < 2 {
        return None;
    }
    let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx < 1e-9 {
        return None;
    }
    let b = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / sxx;
    if b > -0.15 {
        return None; // more turns must lower the resonance, or the data is useless
    }
    let a = my - b * mx;
    Some(Recommendation { turns: ((target_hz.ln() - a) / b).exp(), exponent: b })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(id: &str) -> SavedChoke {
        let freqs = vec![1_000_000, 2_000_000, 3_000_000];
        let r: Vec<Reading> = [(100.0, false), (5000.0, false), (900.0, true)].iter().map(|&(x, l)| Reading { z: C::new(x, 0.0), limited: l }).collect();
        let mut c = SavedChoke::new(id.into(), "FT240-43, 6 varv".into(), 1_700_000_000, freqs, &r);
        c.core = "FT240-43".into();
        c.turns = 6;
        c
    }

    #[test]
    fn saves_and_loads_back_newest_first() {
        let d = std::env::temp_dir().join(format!("nanovna-chokelib-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        save_to(&d, &one("0001")).unwrap();
        save_to(&d, &one("0002")).unwrap();
        let v = load_from(&d);
        assert_eq!(v.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["0002", "0001"]);
        assert_eq!(v[0].turns, 6);
        let r = v[0].readings();
        assert!(r[2].limited && !r[1].limited && (r[1].abs() - 5000.0).abs() < 1e-9);
        assert_eq!(v[0].peak().unwrap().0, 2_000_000);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn old_or_minimal_files_still_load() {
        let json = r#"{"id":"1","name":"x","created_unix":1,"freqs":[1],"z":[{"re":1.0,"im":0.0}],"limited":[false]}"#;
        let c: SavedChoke = serde_json::from_str(json).unwrap();
        assert!(c.core.is_empty() && c.turns == 0 && !c.coax);
    }

    #[test]
    fn turns_recommendation_follows_the_trend() {
        // resonance ~ 1/N^1.5: 4 turns 40 MHz, 8 turns would be 14.1 MHz
        let f = |n: f64| 40e6 * (4.0 / n).powf(1.5);
        let pts = [(4.0, f(4.0)), (5.0, f(5.0)), (6.0, f(6.0))];
        let r = recommend_turns(&pts, f(8.0)).unwrap();
        assert!((r.turns - 8.0).abs() < 0.05, "{r:?}");
        assert!((r.exponent + 1.5).abs() < 0.01);
        // one point is not a trend; a rising resonance makes no sense
        assert!(recommend_turns(&pts[..1], 10e6).is_none());
        assert!(recommend_turns(&[(4.0, 10e6), (8.0, 20e6)], 15e6).is_none());
    }
}
