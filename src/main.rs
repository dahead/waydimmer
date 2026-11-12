mod backend;
mod icon;
mod tray;

use std::sync::mpsc;

use anyhow::{Result, bail};
use clap::{Parser, ValueEnum};
use ksni::blocking::TrayMethods as _;

use backend::{Backend, Backlight, Ddc, Hyprsunset};

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
enum Kind {
    /// Hardware (DDC/CI + Backlight), sonst hyprsunset-Gamma
    Auto,
    /// Externe Monitore per DDC/CI (benötigt Zugriff auf /dev/i2c-*)
    Ddc,
    /// Interne Panels über /sys/class/backlight + logind
    Backlight,
    /// Software-Dimmung über hyprsunset (alle Ausgänge)
    Gamma,
}

/// Tray-Icon für Wayland/Hyprland: Mausrad dimmt alle Displays.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Zu verwendende Backends (kommagetrennt)
    #[arg(short, long, value_enum, value_delimiter = ',', default_value = "auto")]
    backend: Vec<Kind>,

    /// Schrittweite pro Mausrad-Raste in Prozent
    #[arg(short, long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(1..=50))]
    step: u8,

    /// Minimale Helligkeit in Prozent (Default: 0 bei Hardware, 20 bei Gamma)
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..=100))]
    min: Option<u8>,

    /// Scrollrichtung umkehren (falls der Tray-Host andersherum zählt)
    #[arg(short, long)]
    invert: bool,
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
            log::info!("DDC/CI: keine Monitore gefunden (Mitglied der Gruppe `i2c`? Modul `i2c-dev` geladen?)");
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
        log::info!("Noch kein Backend verfügbar, neuer Versuch in 1 s …");
        std::thread::sleep(std::time::Duration::from_secs(1));
        backends = detect(&args.backend);
    }
    if backends.is_empty() {
        bail!("Kein Helligkeits-Backend verfügbar (siehe Log oben).");
    }
    let labels: Vec<String> = backends.iter().map(|b| b.label()).collect();
    let only_gamma = labels.iter().all(|l| l.starts_with("Gamma"));
    let min = args.min.unwrap_or(if only_gamma { 20 } else { 0 });

    let level = backends.iter_mut().find_map(|b| b.get()).unwrap_or(100).max(min);
    log::info!("Start-Helligkeit: {level} %");

    let (tx, rx) = mpsc::channel::<u8>();
    let tray = tray::DimTray {
        level,
        step: args.step,
        min,
        invert: args.invert,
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
        log::debug!("Helligkeit gesetzt: {target} %");
    }
    Ok(())
}
