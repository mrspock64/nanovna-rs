//! Tune Mode beeps: the lower the SWR, the higher the pitch. Uses macOS `afplay` on tiny WAV
//! files made on first use; on other systems it stays silent.
use std::path::PathBuf;
use std::time::{Duration, Instant};

const STEPS: usize = 14;

fn dir() -> PathBuf {
    nanovna::store::base().join("sounds")
}

fn wav(freq: f64, ms: u32) -> Vec<u8> {
    let rate = 22050u32;
    let n = rate * ms / 1000;
    let mut pcm = Vec::with_capacity(n as usize * 2);
    for i in 0..n {
        let t = i as f64 / rate as f64;
        let fade = ((i.min(n - i) as f64) / (rate as f64 * 0.012)).min(1.0);
        let v = (std::f64::consts::TAU * freq * t).sin() * 0.5 * fade;
        pcm.extend_from_slice(&((v * i16::MAX as f64) as i16).to_le_bytes());
    }
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(&pcm);
    w
}

/// Pitch step for an SWR: step 0 (low tone) at SWR 5 and worse, the top step at SWR 1.
fn step(swr: f64) -> usize {
    let x = 1.0 - (swr.clamp(1.0, 5.0).ln() / 5f64.ln());
    ((x * (STEPS - 1) as f64).round() as usize).min(STEPS - 1)
}

pub struct Beeper {
    last: Instant,
}

impl Default for Beeper {
    fn default() -> Self {
        Self { last: Instant::now() - Duration::from_secs(1) }
    }
}

impl Beeper {
    pub fn beep(&mut self, swr: f64) {
        if self.last.elapsed() < Duration::from_millis(260) {
            return;
        }
        self.last = Instant::now();
        let i = step(swr);
        let file = dir().join(format!("tone{i}.wav"));
        if !file.exists() {
            let _ = std::fs::create_dir_all(dir());
            let freq = 300.0 * (2f64).powf(i as f64 / 4.0); // about 300 Hz up to 2.4 kHz
            let _ = std::fs::write(&file, wav(freq, 130));
        }
        std::thread::spawn(move || {
            play_file(&file);
        });
    }
}

/// Plays a short WAV with whatever the system provides (not tested on Windows/Linux hardware yet).
fn play_file(file: &std::path::Path) {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let _ = Command::new("afplay").arg(file).status();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let script = format!("(New-Object System.Media.SoundPlayer '{}').PlaySync()", file.display());
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let ok = Command::new("paplay").arg(file).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            let _ = Command::new("aplay").arg("-q").arg(file).status();
        }
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let _ = Stdio::null;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_swr_gives_higher_pitch() {
        assert!(step(1.0) > step(1.5) && step(1.5) > step(2.5) && step(2.5) > step(5.0));
        assert_eq!(step(50.0), 0);
        assert_eq!(step(0.5), STEPS - 1);
    }

    #[test]
    fn wav_has_a_valid_header_and_length() {
        let w = wav(440.0, 100);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        let data = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(data, w.len() - 44);
        assert_eq!(data, 22050 / 10 * 2);
    }
}
