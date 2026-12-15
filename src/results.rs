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
        };
        let (swr, f) = r.best().unwrap();
        assert_eq!(f, 2);
        assert!((swr - 1.2222222).abs() < 1e-6);
    }
}
