mod autostart;
mod backend;
mod brightness;
mod dimmer;
mod i18n;
mod icon;
mod schedule;
mod screen;
mod settings;
mod state;
mod tray;
mod xdg;

use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Result, bail};
use clap::{Parser, ValueEnum};
use ksni::blocking::TrayMethods as _;

use autostart::{Autostart, AutostartUnit};
use backend::{Backend, Backlight, Ddc, Hyprsunset, Outputs};
use brightness::{Floor, Step};
use dimmer::Dimmer;
use i18n::Lang;
use schedule::TimeOfDay;
use settings::SettingsFile;
use state::StateFile;
use tray::DimTray;

/// How often auto mode checks whether a new time window has begun.
const SCHEDULE_CHECK: Duration = Duration::from_secs(30);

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

    /// Step per wheel notch in percent (1–50)
    #[arg(short, long, default_value = "5")]
    step: Step,

    /// Minimum brightness in percent (default: 0 for hardware, 20 for gamma)
    #[arg(short, long)]
    min: Option<Floor>,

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

/// Well-known session-bus name that marks the running instance.
const BUS_NAME: &str = "org.codeberg.dahead.waydimmer";

/// Claims `BUS_NAME` on the session bus. Returns `None` if another instance
/// already owns it. The returned connection must stay alive, since the name is
/// released when it closes (also when the process dies, so no stale locks).
/// Without a session bus the check is skipped (the tray would fail anyway).
fn claim_single_instance() -> Option<Option<zbus::blocking::Connection>> {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let conn = match zbus::blocking::Connection::session() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("session bus unavailable, skipping single-instance check: {e}");
            return Some(None);
        }
    };
    // zbus reports an occupied name as `Error::NameTaken` rather than `Exists`.
    match conn.request_name_with_flags(BUS_NAME, RequestNameFlags::DoNotQueue.into()) {
        Ok(RequestNameReply::Exists) | Err(zbus::Error::NameTaken) => None,
        Ok(_) => Some(Some(conn)),
        Err(e) => {
            log::warn!("could not claim {BUS_NAME}, skipping single-instance check: {e}");
            Some(Some(conn))
        }
    }
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = Args::parse();

    let Some(_instance) = claim_single_instance() else {
        log::info!("waydimmer is already running, exiting");
        return Ok(());
    };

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

    let mut outputs = Outputs::new(backends);
    let floor = args.min.unwrap_or_else(|| outputs.default_floor());

    let schedule = SettingsFile::locate().and_then(|file| {
        let schedule = file.schedule().inspect_err(|e| log::warn!("auto mode unavailable: {e:#}")).ok().flatten();
        match &schedule {
            Some(s) => {
                let windows: Vec<_> = s.windows().iter().map(ToString::to_string).collect();
                log::info!("auto mode schedule: {}", windows.join(", "));
            }
            None => log::info!("no auto mode schedule in {}", file.path().display()),
        }
        schedule
    });

    let state_file = StateFile::locate();
    if state_file.is_none() {
        log::warn!("neither XDG_STATE_HOME nor HOME is set, the state is not kept across restarts");
    }
    let saved = state_file
        .as_ref()
        .and_then(|f| f.load().inspect_err(|e| log::warn!("ignoring saved state: {e:#}")).ok().flatten());

    let mut dimmer = Dimmer::new(outputs.screens(), floor, saved)?;
    if let Some(schedule) = &schedule {
        dimmer.follow(schedule, TimeOfDay::now());
    }
    log::info!("initial brightness: {}", dimmer.level());

    let unit = AutostartUnit::for_this_process()
        .inspect_err(|e| log::warn!("autostart unavailable: {e:#}"))
        .ok();
    let autostart = unit.as_ref().map_or(Autostart::Disabled, AutostartUnit::state);

    let (tx, rx) = mpsc::channel::<Dimmer>();
    // Brings the screens to the restored levels.
    tx.send(dimmer.clone())?;
    let tray = DimTray {
        dimmer,
        step: args.step,
        invert: args.invert,
        lang: args.lang.unwrap_or_else(Lang::load),
        schedule,
        tx,
        unit,
        autostart,
    };
    let handle = tray.spawn()?;
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(SCHEDULE_CHECK);
            if handle.update(DimTray::follow_schedule).is_none() {
                break;
            }
        }
    });

    // Worker: DDC writes take tens of milliseconds, so only ever apply the
    // most recent state and drop the intermediate ones.
    while let Ok(mut dimmer) = rx.recv() {
        while let Ok(newer) = rx.try_recv() {
            dimmer = newer;
        }
        outputs.apply(dimmer.levels());
        if let Some(file) = &state_file
            && let Err(e) = file.save(&dimmer.saved())
        {
            log::warn!("{e:#}");
        }
    }
    Ok(())
}
