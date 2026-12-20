//! The tray icons on the bar: spawns them and has them show every change.
//! An icon whose state was changed elsewhere (another icon, the worker, the
//! schedule) does not notice by itself, and an icon's own callbacks run
//! inside ksni's runtime, where they must not wait for other icons; so this
//! runs on a thread of its own.

use std::sync::mpsc::Receiver;

use anyhow::Result;
use ksni::blocking::{Handle, TrayMethods as _};

use crate::tray::{DimIcon, IconsOutdated, SharedTray};

pub struct Icons {
    shown: Vec<Handle<DimIcon>>,
}

impl Icons {
    /// Puts the icon on the bar.
    pub fn show(tray: &SharedTray) -> Result<Self> {
        Ok(Self { shown: vec![DimIcon::new(tray.clone()).spawn()?] })
    }

    /// Has every icon show the state whenever it may have changed.
    pub fn run(self, outdated: Receiver<IconsOutdated>) {
        while outdated.recv().is_ok() {
            // One refresh covers every change made in the meantime.
            outdated.try_iter().for_each(drop);
            for icon in &self.shown {
                icon.update(|_| ());
            }
        }
    }
}
