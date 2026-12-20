//! The worker thread: brings the screens to the tray's levels and saves the
//! state file, away from the tray so slow DDC writes never block it.

use std::sync::mpsc::Receiver;

use crate::backend::Outputs;
use crate::dimmer::Dimmer;
use crate::state::StateFile;

pub struct Worker {
    outputs: Outputs,
    /// `None` if there is no place to keep the state.
    state_file: Option<StateFile>,
}

impl Worker {
    pub fn new(outputs: Outputs, state_file: Option<StateFile>) -> Self {
        Self { outputs, state_file }
    }

    /// Applies every dimmer the tray sends until the tray is gone. DDC writes
    /// take tens of milliseconds, so only the most recent dimmer is applied
    /// and the ones before it are dropped.
    pub fn run(mut self, rx: Receiver<Dimmer>) {
        while let Ok(mut dimmer) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                dimmer = newer;
            }
            self.outputs.apply(dimmer.levels());
            if let Some(file) = &self.state_file
                && let Err(e) = file.save(&dimmer.saved())
            {
                log::warn!("{e:#}");
            }
        }
    }
}
