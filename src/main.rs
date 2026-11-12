mod backend;
mod i18n;
mod icon;
mod tray;

use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Result, bail};
use clap::{Parser, ValueEnum};
use ksni::blocking::TrayMethods as _;

use backend::{Backend, Backlight, Ddc, Hyprsunset};
use i18n::Lang;

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum Kind {
    /// Hardware (DDC/CI + backlight), otherwise hyprsunset gamma
    Auto,
    /// External monitors via DDC/CI (needs access to /dev/i2c-*)
    Ddc,
    /// Internal panels via /sys/class/backlight + logind
    Backlight,
    /// Software dimming via hyprsunset (all outputs)
    Gamma,
}

/// Tray icon for Wayland/Hyprland: the mouse wheel dims all displays.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Backends to use (comma-separated)
    #[arg(short, long, value_enum, value_delimiter = ',', default_value = "auto")]
    backend: Vec<Kind>,

    /// Step per wheel notch in percent
    #[arg(short, long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(1..=50))]
    step: u8,

    /// Minimum brightness in percent (default: 0 for hardware, 20 for gamma)
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=100))]
    min: Option<u8>,

    /// Invert scroll direction (if the tray host reports it the other way round)
    #[arg(short, long)]
    invert: bool,

    /// UI language (default: choice from the tray menu, else the locale)
    #[arg(short, long, value_enum)]
    lang: Option<Lang>,
}

fn detect(kinds: &[Kind]) -> Vec<Box<dyn Backend>> {
    let mut out: Vec<Box<dyn Backend>> = Vec::new();
    let want = |k| kinds.contains(&Kind::Auto) || kinds.contains(&k);

    if want(Kind::Backlight) {
        out.extend(Backlight::detect().into_iter().map(|b| Box::new(b) as _));
    }
    if want(Kind::Ddc) {
        let ddc = Ddc::detect();
        if ddc.is_empty() {
            log::info!("DDC/CI: no monitors found (member of group `i2c`? module `i2c-dev` loaded?)");
        }
        out.extend(ddc.into_iter().map(|b| Box::new(b) as _));
    }
    let gamma = kinds.contains(&Kind::Gamma) || (kinds.contains(&Kind::Auto) && out.is_empty());
    if gamma && let Some(h) = Hyprsunset::detect() {
        out.push(Box::new(h));
    }
    out
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = Args::parse();

    // At login we may start before hyprsunset has created its socket – retry a bit.
    let mut backends = detect(&args.backend);
    for _ in 0..15 {
        if !backends.is_empty() {
            break;
        }
        log::info!("no backend available yet, retrying in 1 s …");
        std::thread::sleep(Duration::from_secs(1));
        backends = detect(&args.backend);
    }
    if backends.is_empty() {
        bail!("no brightness backend available (see log above)");
    }

    let labels = Lang::ALL.map(|l| backends.iter().map(|b| b.label(l)).collect()).to_vec();
    let only_gamma = backends.iter().all(|b| b.is_software());
    let min = args.min.unwrap_or(if only_gamma { 20 } else { 0 });

    let level = backends.iter_mut().find_map(|b| b.get()).unwrap_or(100).max(min);
    log::info!("initial brightness: {level} %");

    let (tx, rx) = mpsc::channel::<u8>();
    let tray = tray::DimTray {
        level,
        step: args.step,
        min,
        invert: args.invert,
        lang: args.lang.unwrap_or_else(Lang::load),
        backends: labels,
        tx,
        restore: if level < 100 { level } else { 50 },
    };
    let _handle = tray.spawn()?;

    // Worker: DDC writes take tens of milliseconds, so only ever apply the
    // most recent requested level and drop the intermediate ones.
    while let Ok(mut target) = rx.recv() {
        while let Ok(newer) = rx.try_recv() {
            target = newer;
        }
        for b in backends.iter_mut() {
            if let Err(e) = b.set(target) {
                log::warn!("{e:#}");
            }
        }
        log::debug!("brightness set: {target} %");
    }
    Ok(())
}
