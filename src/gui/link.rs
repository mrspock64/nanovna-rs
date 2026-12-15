//! Background thread that owns the serial port so the UI never blocks.
use eframe::egui;
use nanovna::{Sweep, Vna, VnaInfo};
use serialport::SerialPort;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::Duration;

pub enum Cmd {
    /// Sweep again and again until told otherwise. `fast` skips reading the frequencies back
    /// (used by Tune Mode, which only needs the reflection at one frequency).
    Live { start: u64, stop: u64, points: usize, fast: bool },
    Pause,
    /// One averaged measurement, queued behind earlier ones. The answer carries `tag`.
    Once { start: u64, stop: u64, points: usize, avg: usize, tag: u64 },
    /// Forget queued measurements and stop live sweeping.
    Cancel,
    Quit,
}

pub enum Msg {
    Connected(VnaInfo),
    Live(Sweep),
    Once(u64, Sweep),
    Error(String),
}

fn average(mut sweeps: Vec<Sweep>) -> Sweep {
    let n = sweeps.len() as f64;
    let mut acc = sweeps.remove(0);
    for s in &sweeps {
        for i in 0..acc.s11.len() {
            acc.s11[i] = acc.s11[i] + s.s11[i];
            acc.s21[i] = acc.s21[i] + s.s21[i];
        }
    }
    for i in 0..acc.s11.len() {
        acc.s11[i] = acc.s11[i].scale(1.0 / n);
        acc.s21[i] = acc.s21[i].scale(1.0 / n);
    }
    acc
}

pub fn worker(port_name: String, rx: Receiver<Cmd>, tx: Sender<Msg>, ctx: egui::Context) {
    let say = |m: Msg| {
        let ok = tx.send(m).is_ok();
        ctx.request_repaint();
        ok
    };
    let port: Box<dyn SerialPort> = match serialport::new(&port_name, 115_200).timeout(Duration::from_millis(100)).open() {
        Ok(p) => p,
        Err(e) => {
            say(Msg::Error(format!("Could not open {port_name}: {e}")));
            return;
        }
    };
    let mut vna = match Vna::new(port) {
        Ok(v) => v,
        Err(e) => {
            say(Msg::Error(format!("{e:#}")));
            return;
        }
    };
    say(Msg::Connected(vna.info.clone()));
    let mut live: Option<(u64, u64, usize, bool)> = None;
    let mut queue: VecDeque<(u64, u64, usize, usize, u64)> = VecDeque::new();
    loop {
        loop {
            match rx.try_recv() {
                Ok(Cmd::Live { start, stop, points, fast }) => live = Some((start, stop, points, fast)),
                Ok(Cmd::Pause) => live = None,
                Ok(Cmd::Once { start, stop, points, avg, tag }) => {
                    live = None;
                    queue.push_back((start, stop, points, avg, tag));
                }
                Ok(Cmd::Cancel) => {
                    live = None;
                    queue.clear();
                }
                Ok(Cmd::Quit) | Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => break,
            }
        }
        if let Some((a, b, n, avg, tag)) = queue.pop_front() {
            let res: anyhow::Result<Vec<Sweep>> = (0..avg.max(1)).map(|_| vna.sweep(a, b, n)).collect();
            match res {
                Ok(v) => {
                    if !say(Msg::Once(tag, average(v))) {
                        return;
                    }
                }
                Err(e) => {
                    say(Msg::Error(format!("{e:#}")));
                    return;
                }
            }
            continue;
        }
        match live {
            Some((a, b, n, fast)) => {
                let r = if fast { vna.sweep_fast(a, b, n) } else { vna.sweep(a, b, n) };
                match r {
                    Ok(d) => {
                        if !say(Msg::Live(d)) {
                            return;
                        }
                    }
                    Err(e) => {
                        say(Msg::Error(format!("{e:#}")));
                        return;
                    }
                }
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}
