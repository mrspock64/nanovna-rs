//! The NanoVNA shell: send `cmd\r`, device echoes it, prints result lines, then the prompt `ch> `.
use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// Anything we can talk to: a serial port, or the simulator.
pub trait Port: Read + Write + Send {}
impl<T: Read + Write + Send> Port for T {}

/// Open `name` as a serial port at 115200 baud, or as a simulated analyzer when it is `sim:<kind>`.
pub fn open_port(name: &str) -> Result<Box<dyn Port>> {
    if name.starts_with("sim:") {
        return match crate::sim::SimDevice::open(name) {
            Some(d) => Ok(Box::new(d)),
            None => bail!("unknown simulator `{name}` (try sim:h4, sim:sv4401a)"),
        };
    }
    let p = serialport::new(name, 115_200).timeout(Duration::from_millis(100)).open().with_context(|| format!("opening {name}"))?;
    Ok(Box::new(p))
}

pub const PROMPT: &[u8] = b"ch> ";

pub struct Shell<P: Read + Write> {
    port: P,
    /// True when stale bytes may be waiting (start of session, or after an error).
    dirty: bool,
    /// A prompt has been seen at the end of a reply.
    pub prompt_seen: bool,
    /// For devices whose prompt we do not know: a reply is finished after this long without
    /// new bytes (only once some have arrived).
    pub idle: Option<Duration>,
}

impl<P: Read + Write> Shell<P> {
    pub fn new(port: P) -> Self {
        Self { port, dirty: true, prompt_seen: false, idle: None }
    }

    /// Throw away anything already waiting (stale output from an earlier command).
    pub fn drain(&mut self) {
        let mut buf = [0u8; 256];
        let quiet_until = Instant::now() + Duration::from_millis(50);
        while Instant::now() < quiet_until {
            match self.port.read(&mut buf) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }

    /// Run one command and return its output lines (echo and prompt removed).
    pub fn exec(&mut self, cmd: &str, timeout: Duration) -> Result<Vec<String>> {
        let idle = self.idle;
        self.exec_with(cmd, timeout, idle)
    }

    /// Like `exec`, but also accepts a reply that simply stops (`idle` without new bytes).
    pub fn exec_with(&mut self, cmd: &str, timeout: Duration, idle: Option<Duration>) -> Result<Vec<String>> {
        let r = self.exec_inner(cmd, timeout, idle);
        if r.is_err() {
            self.dirty = true;
        }
        r
    }

    fn exec_inner(&mut self, cmd: &str, timeout: Duration, idle: Option<Duration>) -> Result<Vec<String>> {
        // Every reply is read up to its prompt, so the line is clean between commands.
        // Draining costs a full read timeout, so only do it when something went wrong.
        if self.dirty {
            self.drain();
            self.dirty = false;
        }
        self.port.write_all(format!("{cmd}\r").as_bytes())?;
        self.port.flush()?;

        let deadline = Instant::now() + timeout;
        let mut raw: Vec<u8> = Vec::new();
        let mut buf = [0u8; 1024];
        let mut last_rx = Instant::now();
        let mut by_prompt = true;
        loop {
            match self.port.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => {
                    raw.extend_from_slice(&buf[..n]);
                    last_rx = Instant::now();
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {}
                Err(e) => return Err(e).with_context(|| format!("reading reply to `{cmd}`")),
            }
            if raw.ends_with(PROMPT) {
                self.prompt_seen = true;
                break;
            }
            if let Some(q) = idle {
                if !raw.is_empty() && last_rx.elapsed() >= q {
                    by_prompt = false;
                    break;
                }
            }
            if Instant::now() > deadline {
                bail!("timeout waiting for reply to `{cmd}` (got {} bytes)", raw.len());
            }
        }
        if by_prompt {
            raw.truncate(raw.len() - PROMPT.len());
        }
        let text = String::from_utf8_lossy(&raw);
        Ok(text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && *l != cmd)
            .map(String::from)
            .collect())
    }

    /// Give back the underlying port (e.g. to read raw bytes after `capture`).
    pub fn into_inner(self) -> P {
        self.port
    }
}
