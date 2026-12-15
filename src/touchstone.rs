//! Touchstone writer (RI format, 50 ohm).
use num_like::C;
use std::fmt::Write;

pub mod num_like {
    pub use crate::complex::C;
}

pub fn s1p(freqs: &[u64], s11: &[C]) -> String {
    let mut out = String::from("# HZ S RI R 50\n");
    for (f, s) in freqs.iter().zip(s11) {
        let _ = writeln!(out, "{f} {:.9} {:.9}", s.re, s.im);
    }
    out
}

/// Two-port file. The NanoVNA only measures S11 and S21 (one direction), so S12 and S22
/// are written as zero, which is the same convention other NanoVNA tools use.
pub fn s2p(freqs: &[u64], s11: &[C], s21: &[C]) -> String {
    let mut out = String::from("# HZ S RI R 50\n");
    for ((f, a), b) in freqs.iter().zip(s11).zip(s21) {
        let _ = writeln!(out, "{f} {:.9} {:.9} {:.9} {:.9} 0 0 0 0", a.re, a.im, b.re, b.im);
    }
    out
}
