use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use nanovna::{touchstone, vna::swr, Vna};

#[derive(Parser)]
#[command(about = "NanoVNA-D / H4 / DipStick command line tool")]
struct Cli {
    /// Serial port (auto-detected if omitted)
    #[arg(short, long, global = true)]
    port: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List serial ports
    Ports,
    /// Show firmware version, info and supported commands
    Info,
    /// Send a raw shell command and print the reply (debugging)
    Raw { command: Vec<String> },
    /// Sweep once and print SWR before and after the saved PC calibration
    Compare {
        start: u64,
        stop: u64,
        #[arg(short = 'n', long, default_value_t = 101)]
        points: usize,
        /// Print every Nth point
        #[arg(long, default_value_t = 5)]
        every: usize,
    },
    /// Find breaks and faults along a cable (time-domain reflectometry)
    Tdr {
        /// Longest cable you expect, in metres
        #[arg(long, default_value_t = 30.0)]
        max_len: f64,
        /// Velocity factor (RG-58/RG-213 0.66, foam coax ~0.8)
        #[arg(long, default_value_t = 0.66)]
        vf: f64,
    },
    /// Measure a cable's length and loss (far end open or shorted)
    Cable {
        #[arg(long, default_value_t = 30.0)]
        max_len: f64,
        #[arg(long, default_value_t = 0.66)]
        vf: f64,
        /// Real length in metres, to work out the velocity factor
        #[arg(long)]
        known_len: Option<f64>,
    },
    /// Measure a choke / balun / ferrite in series between the ports (asks you to swap parts)
    Choke {
        #[arg(default_value_t = 1_000_000)]
        start: u64,
        #[arg(default_value_t = 60_000_000)]
        stop: u64,
        #[arg(short = 'n', long, default_value_t = 201)]
        points: usize,
    },
    /// Time repeated sweeps (how fast Tune Mode can update)
    Bench {
        #[arg(short = 'n', long, default_value_t = 2)]
        points: usize,
        #[arg(long, default_value_t = 20)]
        rounds: usize,
    },
    /// Run a sweep and print SWR, or save Touchstone (.s1p/.s2p) with --out
    Sweep {
        start: u64,
        stop: u64,
        #[arg(short = 'n', long, default_value_t = 101)]
        points: usize,
        #[arg(short, long)]
        out: Option<String>,
    },
}

fn avg2<P: std::io::Read + std::io::Write>(vna: &mut Vna<P>, start: u64, stop: u64, points: usize) -> Result<nanovna::Sweep> {
    let a = vna.sweep(start, stop, points)?;
    let b = vna.sweep(start, stop, points)?;
    let s21 = a.s21.iter().zip(&b.s21).map(|(&x, &y)| (x + y).scale(0.5)).collect();
    Ok(nanovna::Sweep { freqs: a.freqs, s11: a.s11, s21 })
}

fn find_port() -> Result<String> {
    let ports = serialport::available_ports()?;
    // STM32 CDC (stock NanoVNA-D / H4 / DipStick) is 0483:5740.
    for p in &ports {
        if let serialport::SerialPortType::UsbPort(u) = &p.port_type {
            if u.vid == 0x0483 && u.pid == 0x5740 {
                return Ok(p.port_name.clone());
            }
        }
    }
    bail!("no NanoVNA found (0483:5740); use --port. Seen: {:?}", ports.iter().map(|p| &p.port_name).collect::<Vec<_>>())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Cmd::Ports = cli.cmd {
        for p in serialport::available_ports()? {
            println!("{}  {:?}", p.port_name, p.port_type);
        }
        return Ok(());
    }
    let name = match cli.port { Some(p) => p, None => find_port()? };
    let port = nanovna::shell::open_port(&name)?;
    let mut vna = Vna::new(port)?;
    vna.set_usb(nanovna::device::usb_info(&name));
    match cli.cmd {
        Cmd::Ports => unreachable!(),
        Cmd::Compare { start, stop, points, every } => {
            let s = vna.sweep(start, stop, points)?;
            let cals = nanovna::store::load_all();
            let cal = cals
                .iter()
                .filter(|c| c.covers(start, stop))
                .min_by_key(|c| c.range().1 - c.range().0)
                .context("no saved calibration covers this range")?;
            let fixed = cal.correct(&s.freqs, &s.s11).context("calibration does not cover the sweep")?;
            println!("calibration: {} ({})", cal.name, nanovna::store::fmt_date(cal.created_unix));
            println!("{:>10}  {:>9}  {:>9}", "MHz", "SWR raw", "SWR cal");
            let (mut br, mut bc) = ((0usize, f64::INFINITY), (0usize, f64::INFINITY));
            for i in 0..s.freqs.len() {
                let (a, b) = (swr(s.s11[i]), swr(fixed[i]));
                if a < br.1 { br = (i, a) }
                if b < bc.1 { bc = (i, b) }
                if i % every.max(1) == 0 {
                    println!("{:>10.3}  {:>9.2}  {:>9.2}", s.freqs[i] as f64 / 1e6, a, b);
                }
            }
            println!("best raw: SWR {:.2} at {:.3} MHz", br.1, s.freqs[br.0] as f64 / 1e6);
            println!("best cal: SWR {:.2} at {:.3} MHz", bc.1, s.freqs[bc.0] as f64 / 1e6);
        }
        Cmd::Tdr { max_len, vf } => {
            let spec = nanovna::tdr::spec_for_range(max_len, vf);
            let s = vna.sweep(spec.start(), spec.stop(), spec.points)?;
            let a = nanovna::cable::analyze(&s.freqs, &s.s11, vf)?;
            println!("sweep {:.1}-{:.0} MHz, covers {:.0} m, detail about {:.2} m", spec.start() as f64 / 1e6, spec.stop() as f64 / 1e6, spec.range_m(vf), a.tdr.resolution_m);
            if a.events.is_empty() { println!("no reflections found (a well matched cable, or the far end is terminated)"); }
            for e in &a.events {
                let what = match e.kind { nanovna::tdr::Kind::High => "impedance up (open/break)", nanovna::tdr::Kind::Low => "impedance down (short/crush)" };
                println!("{:>7.2} m  reflection {:+.2}  line after: {:>6.0} ohm  {what}", e.dist_m, e.rho, e.z_after);
            }
        }
        Cmd::Cable { max_len, vf, known_len } => {
            let spec = nanovna::tdr::spec_for_range(max_len, vf);
            let s = vna.sweep(spec.start(), spec.stop(), spec.points)?;
            let a = nanovna::cable::analyze(&s.freqs, &s.s11, vf)?;
            let fit = a.fit.context("no clear end of the cable found")?;
            println!("far end: {}", match fit.far_end { nanovna::cable::FarEnd::Open => "open", nanovna::cable::FarEnd::Short => "shorted" });
            println!("rough length {:.2} m (time domain), fine length {:.3} m (phase fit, error {:.2} rad)", a.coarse_m.unwrap_or(0.0), fit.length_m, fit.rms_rad);
            if let Some(real) = known_len {
                println!("velocity factor for this cable: {:.3}", nanovna::cable::vf_from_length(vf, fit.length_m, real));
            }
            match a.loss {
                Some(l) => for f in [14.0, 50.0, 144.0, 432.0, 1296.0] {
                    if f <= spec.stop() as f64 / 1e6 { println!("loss at {:>6.0} MHz: {:.2} dB ({:.1} dB per 100 m)", f, l.at_mhz(f), l.at_mhz(f) / fit.length_m.max(0.01) * 100.0); }
                },
                None => println!("loss: not measurable (needs an open or shorted far end)"),
            }
        }
        Cmd::Choke { start, stop, points } => {
            let wait = |what: &str| -> Result<()> {
                println!("{what}  Press Enter when ready.");
                std::io::stdin().read_line(&mut String::new())?;
                Ok(())
            };
            wait("1/2: connect the THROUGH (the fixture with a short link where the choke goes).")?;
            let thru = avg2(&mut vna, start, stop, points)?;
            wait("2/2: now put the CHOKE in the fixture.")?;
            let d = avg2(&mut vna, start, stop, points)?;
            let r = nanovna::choke::series(&d.s21, &thru.s21);
            println!("{:>8}  {:>10}  {:>10}  {:>10}  rating", "MHz", "|Z|", "R", "X");
            for b in nanovna::bands::BANDS {
                if let Some(x) = nanovna::choke::at(&d.freqs, &r, b.center() * 1e6) {
                    let z = x.abs();
                    let lim = if x.limited { ">" } else { " " };
                    println!("{:>8.3}  {lim}{:>9.0}  {:>10.0}  {:>10.0}  {}  ({})", b.center(), z, x.z.re, x.z.im, nanovna::choke::rate(z).label(), b.name);
                }
            }
            if let Some((f, x)) = nanovna::choke::peak(&d.freqs, &r) {
                println!("highest impedance {:.0} ohm at {:.2} MHz{}", x.abs(), f as f64 / 1e6, if x.limited { " (beyond what S21 can measure)" } else { "" });
            }
        }
        Cmd::Bench { points, rounds } => {
            let t = std::time::Instant::now();
            for _ in 0..rounds {
                vna.sweep_fast(144_500_000, 144_501_000.max(144_500_000 + points as u64 * 500), points)?;
            }
            let per = t.elapsed().as_secs_f64() / rounds as f64;
            println!("{points} points: {:.0} ms per sweep ({:.1} per second)", per * 1000.0, 1.0 / per);
        }
        Cmd::Raw { command } => {
            for l in vna.raw(&command.join(" "))? { println!("{l}"); }
        }
        Cmd::Info => {
            let pr = &vna.info.profile;
            println!("model: {}{}", pr.name, if pr.tested { "" } else { "  (not tested on real hardware)" });
            for e in &pr.evidence { println!("  - {e}"); }
            println!("version: {}", vna.info.version);
            for l in &vna.info.info { println!("{l}"); }
            println!("scan mask: {}", vna.info.scan_mask);
            println!("commands: {}", vna.info.commands.join(" "));
        }
        Cmd::Sweep { start, stop, points, out } => {
            let s = vna.sweep(start, stop, points)?;
            match out {
                Some(path) => {
                    let text = if path.ends_with(".s2p") {
                        touchstone::s2p(&s.freqs, &s.s11, &s.s21)
                    } else {
                        touchstone::s1p(&s.freqs, &s.s11)
                    };
                    std::fs::write(&path, text)?;
                    println!("wrote {} points to {path}", s.freqs.len());
                }
                None => {
                    let (mut best_f, mut best) = (0, f64::INFINITY);
                    for (f, g) in s.freqs.iter().zip(&s.s11) {
                        let r = swr(*g);
                        println!("{f:>12} Hz  SWR {r:6.2}");
                        if r < best { best = r; best_f = *f; }
                    }
                    println!("best SWR {best:.2} at {best_f} Hz");
                }
            }
        }
    }
    Ok(())
}
