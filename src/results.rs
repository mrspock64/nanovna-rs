//! Saved measurements ("before" / "after" comparisons), stored as JSON files.
use crate::complex::C;
use crate::store;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedResult {
    pub id: String,
    pub name: String,
    pub created_unix: u64,
    pub freqs: Vec<u64>,
    pub s11: Vec<C>,
    pub calibrated: bool,
    pub cal_name: Option<String>,
    /// Which antenna this belongs to ("" = not filed under any). Older files have none.
    #[serde(default)]
    pub antenna: String,
    /// Free text: what was changed, weather, feedline...
    #[serde(default)]
    pub note: String,
}

impl SavedResult {
    /// (best SWR, frequency in Hz of that point)
    pub fn best(&self) -> Option<(f64, u64)> {
        self.freqs
            .iter()
            .zip(&self.s11)
            .map(|(&f, &g)| (crate::vna::swr(g), f))
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap())
    }
}

impl SavedResult {
    /// The stretch around the best point where the SWR stays under `limit`, as (low, high) Hz.
    /// None when even the best point is above the limit.
    pub fn band_below(&self, limit: f64) -> Option<(u64, u64)> {
        let sw: Vec<f64> = self.s11.iter().map(|&g| crate::vna::swr(g)).collect();
        let (i, &best) = sw.iter().enumerate().min_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
        if best > limit {
            return None;
        }
        let (mut lo, mut hi) = (i, i);
        while lo > 0 && sw[lo - 1] <= limit {
            lo -= 1;
        }
        while hi + 1 < sw.len() && sw[hi + 1] <= limit {
            hi += 1;
        }
        Some((self.freqs[lo], self.freqs[hi]))
    }
}

pub fn dir() -> PathBuf {
    store::base().join("results")
}

fn safe(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

pub fn save(r: &SavedResult) -> Result<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(&d).with_context(|| format!("creating {}", d.display()))?;
    let p = d.join(format!("{}.json", safe(&r.id)));
    std::fs::write(&p, serde_json::to_vec_pretty(r)?)?;
    Ok(p)
}

/// Newest first.
pub fn load_all() -> Vec<SavedResult> {
    let mut v: Vec<SavedResult> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

pub fn delete(id: &str) -> Result<()> {
    std::fs::remove_file(dir().join(format!("{}.json", safe(id)))).context("deleting result")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_point() {
        let r = SavedResult {
            id: "1".into(),
            name: "t".into(),
            created_unix: 0,
            freqs: vec![1, 2, 3],
            s11: vec![C::new(0.5, 0.0), C::new(0.1, 0.0), C::new(0.3, 0.0)],
            calibrated: true,
            cal_name: None,
            antenna: String::new(),
            note: String::new(),
        };
        let (swr, f) = r.best().unwrap();
        assert_eq!(f, 2);
        assert!((swr - 1.2222222).abs() < 1e-6);
    }

    #[test]
    fn usable_band_around_the_best_point() {
        let g = |x: f64| C::new(x, 0.0);
        // SWR: 3.0, 1.5, 1.22, 1.5, 3.0  (gamma 0.5, 0.2, 0.1, 0.2, 0.5)
        let r = SavedResult {
            id: "1".into(),
            name: "t".into(),
            created_unix: 0,
            freqs: vec![10, 20, 30, 40, 50],
            s11: vec![g(0.5), g(0.2), g(0.1), g(0.2), g(0.5)],
            calibrated: true,
            cal_name: None,
            antenna: String::new(),
            note: String::new(),
        };
        assert_eq!(r.band_below(2.0), Some((20, 40)));
        assert_eq!(r.band_below(1.1), None);
    }

    #[test]
    fn old_files_without_antenna_still_load() {
        let json = r#"{"id":"1","name":"x","created_unix":1,"freqs":[1],"s11":[{"re":0.1,"im":0.0}],"calibrated":false,"cal_name":null}"#;
        let r: SavedResult = serde_json::from_str(json).unwrap();
        assert!(r.antenna.is_empty() && r.note.is_empty());
    }
}
