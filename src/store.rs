//! Saving calibrations as JSON files under ~/.config/nanovna-rs/calibrations/.
use crate::cal::Cal;
use anyhow::{Context, Result};
use std::path::PathBuf;

/// The user's home folder: `HOME` on Mac/Linux, `USERPROFILE` on Windows.
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Settings folder: `$XDG_CONFIG_HOME`, else `%APPDATA%` on Windows, else `~/.config`.
pub fn base() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { None })
        .unwrap_or_else(|| home_dir().join(".config"));
    base.join("nanovna-rs")
}

pub fn dir() -> PathBuf {
    base().join("calibrations")
}

fn safe(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn save(cal: &Cal) -> Result<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(&d).with_context(|| format!("creating {}", d.display()))?;
    let p = d.join(format!("{}.json", safe(&cal.id)));
    std::fs::write(&p, serde_json::to_vec_pretty(cal)?)?;
    Ok(p)
}

pub fn load_all() -> Vec<Cal> {
    let mut v: Vec<Cal> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by_key(|c: &Cal| c.range());
    v
}

pub fn delete(id: &str) -> Result<()> {
    std::fs::remove_file(dir().join(format!("{}.json", safe(id)))).context("deleting calibration")
}

/// "2026-12-15" from unix seconds (UTC), no date library needed.
pub fn fmt_date(unix: u64) -> String {
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", y + (m <= 2) as i64, m, d)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::fmt_date(0), "1970-01-01");
        assert_eq!(super::fmt_date(1_765_800_000), "2025-12-15");
    }
}
