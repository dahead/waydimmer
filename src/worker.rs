//! The worker thread: brings the screens to the tray's levels, saves the
//! state file and looks for screens again when monitors come and go. All of
//! it runs away from the tray, so slow DDC writes never block it, and on one
//! thread, so detection never talks to a monitor in the middle of a write.

use std::sync::mpsc::Receiver;


use crate::backend::{BackendChoice, Outputs};
use crate::brightness::Floor;
use crate::dimmer::Dimmer;
use crate::hyprland::MonitorLayout;
use crate::state::StateFile;
use crate::tray::SharedTray;

/// What the worker is asked to do.
pub enum Job {
    /// Bring the screens to this dimmer's levels and save it.
    Apply(Dimmer),
    /// Look for the screens connected now; monitors may have come or gone.
    Rescan,
}

impl Job {
    fn add_to(self, pending: &mut Pending) {
        match self {
            Job::Apply(dimmer) => pending.latest = Some(dimmer),
            Job::Rescan => pending.rescan = true,
        }
    }
}

/// The jobs queued up while the worker was busy, merged: only the most
/// recent dimmer counts, and one rescan covers any number of requests.
#[derive(Default)]
struct Pending {
    latest: Option<Dimmer>,
    rescan: bool,
}

pub struct Worker {
    outputs: Outputs,
    /// `None` if there is no place to keep the state.
    state_file: Option<StateFile>,
    choice: BackendChoice,
    /// Minimum chosen on the command line, if any.
    min: Option<Floor>,
    tray: SharedTray,
}

impl Worker {
    pub fn new(
        outputs: Outputs,
        state_file: Option<StateFile>,
        choice: BackendChoice,
        min: Option<Floor>,
        tray: SharedTray,
    ) -> Self {
        Self { outputs, state_file, choice, min, tray }
    }

    /// Does the jobs that arrive until the tray is gone. DDC writes take tens
    /// of milliseconds, so only the most recent dimmer is applied and the
    /// ones before it are dropped.
    pub fn run(mut self, rx: Receiver<Job>) {
        while let Ok(job) = rx.recv() {
            let mut pending = Pending::default();
            job.add_to(&mut pending);
            rx.try_iter().for_each(|job| job.add_to(&mut pending));
            if let Some(dimmer) = pending.latest {
                self.apply(&dimmer);
            }
            if pending.rescan {
                self.rescan();
            }
        }
    }

    fn apply(&mut self, dimmer: &Dimmer) {
        self.outputs.apply(dimmer.screen_levels());
        if let Some(file) = &self.state_file
            && let Err(e) = file.save(&dimmer.saved())
        {
            log::warn!("{e:#}");
        }
    }

    /// Detects the screens again and, if they differ from the ones in use,
    /// dims those from now on and hands them to the tray, which sends back
    /// the dimmer with their levels.
    fn rescan(&mut self) {
        let found = Outputs::new(self.choice.detect(), &MonitorLayout::current());
        if found.has_same_screens(&self.outputs) {
            log::debug!("monitors changed, the screens to dim did not");
            return;
        }
        if found.is_empty() {
            log::warn!("no screen to dim found, keeping the screens found before");
            return;
        }
        self.outputs = found;
        let floor = self.outputs.floor(self.min);
        let screens = self.outputs.screens();
        log::info!("screens now: {}", screens.iter().map(|s| s.id().to_string()).collect::<Vec<_>>().join(", "));
        self.tray.act(|tray| tray.replace_screens(screens, floor));
    }
}
