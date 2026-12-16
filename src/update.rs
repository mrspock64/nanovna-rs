//! "Is there a newer version?" — asks GitHub for the latest published release.
//!
//! This only ever reads the public release list; it never downloads or installs anything,
//! and it runs only when the user presses the button.
use anyhow::{bail, Context, Result};
use std::time::Duration;

const API: &str = "https://api.github.com/repos/mrspock64/nanovna-rs/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/mrspock64/nanovna-rs/releases";

/// The version this program was built as.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// `"v1.2.3"` or `"1.2.3-rc1"` → `[1, 2, 3]`. Anything after a `-` or `+` is ignored.
fn parse(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

/// True when `latest` is a higher version than `current`. Unparseable input is never "newer".
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse(current), parse(latest)) {
        (Some(mut a), Some(mut b)) => {
            let n = a.len().max(b.len());
            a.resize(n, 0);
            b.resize(n, 0);
            b > a
        }
        _ => false,
    }
}

pub fn parse_release(json: &str) -> Result<Release> {
    let v: serde_json::Value = serde_json::from_str(json).context("not JSON")?;
    let tag = v.get("tag_name").and_then(|x| x.as_str()).context("no tag_name in the answer")?;
    let url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or(RELEASES_PAGE);
    Ok(Release { version: tag.trim_start_matches(['v', 'V']).to_string(), url: url.to_string() })
}

/// Ask GitHub for the newest published (non-draft, non-prerelease) release.
pub fn fetch_latest() -> Result<Release> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(8)))
        .http_status_as_error(false)
        .user_agent(format!("nanovna-rs/{}", current()))
        .build()
        .into();
    let mut resp = agent.get(API).header("Accept", "application/vnd.github+json").call().context("could not reach GitHub")?;
    match resp.status().as_u16() {
        200 => parse_release(&resp.body_mut().read_to_string()?),
        404 => bail!("no release has been published yet"),
        403 | 429 => bail!("GitHub is limiting requests right now, try again later"),
        s => bail!("GitHub answered {s}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.1.9", "0.2.0"));
        assert!(is_newer("0.9.0", "v1.0"));
        assert!(!is_newer("0.1.0", "v0.1.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("1.0.0", "1.0"));
    }

    #[test]
    fn ignores_suffixes_and_junk() {
        assert!(!is_newer("0.1.0", "0.1.0-rc1"));
        assert!(is_newer("0.1.0", "0.2.0-rc1"));
        assert!(!is_newer("0.1.0", "nightly"));
        assert!(!is_newer("", "1.0.0"));
    }

    #[test]
    fn reads_a_github_answer() {
        let r = parse_release(r#"{"tag_name":"v0.2.0","html_url":"https://example.org/r","draft":false}"#).unwrap();
        assert_eq!(r, Release { version: "0.2.0".into(), url: "https://example.org/r".into() });
        assert!(parse_release(r#"{"message":"Not Found"}"#).is_err());
        assert!(parse_release("nope").is_err());
    }
}
