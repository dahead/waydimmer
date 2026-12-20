mod autostart;
mod backend;
mod brightness;
mod dimmer;
mod hotplug;
mod hyprland;
mod i18n;
mod icon;
mod icons;
mod notice;
mod schedule;
mod screen;
mod settings;
mod state;
mod tray;
mod worker;
mod xdg;

use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Result, bail};
use clap::Parser;

use autostart::{Autostart, AutostartUnit};
use backend::{BackendChoice, Kind, Outputs};
use brightness::{Floor, Step};
use dimmer::Dimmer;
use i18n::Lang;
use schedule::TimeOfDay;
use settings::SettingsFile;
use state::StateFile;
use hotplug::MonitorWatch;
use hyprland::MonitorLayout;
use icons::Icons;
use notice::Notifier;
use tray::{SharedTray, TrayState};
use worker::{Job, Worker};

/// How often auto mode checks whether a new time window has begun.
const SCHEDULE_CHECK: Duration = Duration::from_secs(30);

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
    let choice = BackendChoice::new(args.backend);
    let mut backends = choice.detect();
    for _ in 0..15 {
        if !backends.is_empty() {
            break;
        }
        log::info!("no backend available yet, retrying in 1 s …");
        std::thread::sleep(Duration::from_secs(1));
        backends = choice.detect();
    }
    if backends.is_empty() {
        bail!("no brightness backend available (see log above)");
    }

    let mut outputs = Outputs::new(backends, &MonitorLayout::current());
    let floor = outputs.floor(args.min);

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

    let unit = AutostartUnit::for_this_process()
        .inspect_err(|e| log::warn!("autostart unavailable: {e:#}"))
        .ok();
    let autostart = unit.as_ref().map_or(Autostart::Disabled, AutostartUnit::state);

    let (tx, rx) = mpsc::channel::<Job>();
    // Brings the screens to the restored levels.
    tx.send(Job::Apply(dimmer.clone()))?;
    let (outdated_tx, outdated_rx) = mpsc::channel();
    let state = TrayState {
        dimmer,
        step: args.step,
        invert: args.invert,
        lang: args.lang.unwrap_or_else(Lang::load),
        schedule,
        worker: tx.clone(),
        unit,
        autostart,
        notifier: Notifier::start(),
    };
    let tray = SharedTray::new(state, outdated_tx);
    let icons = Icons::show(tray.clone())?;
    std::thread::spawn(move || icons.run(outdated_rx));
    let schedule_tray = tray.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(SCHEDULE_CHECK);
            schedule_tray.act(TrayState::follow_schedule);
        }
    });

    match MonitorWatch::locate() {
        Some(watch) => {
            std::thread::spawn(move || watch.run(&tx));
        }
        None => log::info!("not running under Hyprland, screens plugged in later are not noticed"),
    }

    Worker::new(outputs, state_file, choice, args.min, tray).run(rx);
    Ok(())
}
