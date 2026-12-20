//! The tray icons on the bar: one for all screens in sync mode, one per
//! screen in manual mode. Spawns and removes them as the mode and the
//! screens change, and has them show every change. An icon whose state was
//! changed elsewhere (another icon, the worker, the schedule) does not notice
//! by itself, and an icon's own callbacks run inside ksni's runtime, where
//! they must not wait for other icons; so this runs on a thread of its own.

use std::sync::mpsc::Receiver;

use anyhow::{Result, bail};
use ksni::blocking::{Handle, TrayMethods as _};

use crate::screen::Control;
use crate::tray::{DimIcon, IconsOutdated, SharedTray};

pub struct Icons {
    tray: SharedTray,
    shown: Vec<(Control, Handle<DimIcon>)>,
}

impl Icons {
    /// Puts the icons for the current mode on the bar; fails if none can be
    /// shown, as without a session bus.
    pub fn show(tray: SharedTray) -> Result<Self> {
        let mut icons = Self { tray, shown: Vec::new() };
        icons.refresh();
        if icons.shown.is_empty() {
            bail!("cannot show any tray icon");
        }
        Ok(icons)
    }

    /// Keeps the icons up to date whenever the state may have changed.
    pub fn run(mut self, outdated: Receiver<IconsOutdated>) {
        while outdated.recv().is_ok() {
            // One refresh covers every change made in the meantime.
            outdated.try_iter().for_each(drop);
            self.refresh();
        }
    }

    /// Removes the icons no longer wanted, adds the missing ones and has the
    /// others show the state.
    fn refresh(&mut self) {
        let wanted = self.tray.read(|t| t.dimmer.controls());
        self.shown.retain(|(control, icon)| {
            let keep = wanted.contains(control);
            if !keep {
                icon.shutdown();
            }
            keep
        });
        for icon in self.shown.iter().map(|(_, icon)| icon) {
            icon.update(|_| ());
        }
        for control in wanted {
            if self.shown.iter().any(|(shown, _)| *shown == control) {
                continue;
            }
            match DimIcon::new(control.clone(), self.tray.clone()).spawn() {
                Ok(icon) => self.shown.push((control, icon)),
                Err(e) => log::warn!("cannot show the icon {}: {e}", control.icon_id()),
            }
        }
    }
}
