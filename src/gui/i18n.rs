//! English / Swedish. `t("English text")` gives the Swedish text when Swedish is selected;
//! text with no translation stays English.
use std::sync::atomic::{AtomicBool, Ordering};

static SWEDISH: AtomicBool = AtomicBool::new(false);

pub fn sv() -> bool {
    SWEDISH.load(Ordering::Relaxed)
}
pub fn set_sv(on: bool) {
    SWEDISH.store(on, Ordering::Relaxed);
}
pub fn code() -> &'static str {
    if sv() { "sv" } else { "en" }
}
pub fn set_code(c: &str) {
    set_sv(c == "sv");
}

pub fn t(s: &str) -> &str {
    if !sv() {
        return s;
    }
    super::sv_table::lookup(s).unwrap_or(s)
}

/// Text with numbers in it: the template has `{}` where the arguments go, in order, in both
/// languages.
pub fn tf(template: &'static str, args: Vec<String>) -> String {
    let mut out = String::new();
    let mut rest = t(template);
    for a in args {
        match rest.find("{}") {
            Some(i) => {
                out.push_str(&rest[..i]);
                out.push_str(&a);
                rest = &rest[i + 2..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}
