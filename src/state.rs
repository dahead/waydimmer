//! The state file, `$XDG_STATE_HOME/waydimmer/state.toml`: what the tray
//! restores after a restart (levels, controlled screens, auto mode).

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::brightness::Brightness;
use crate::dimmer::{AutoMode, SavedState};
use crate::screen::{ScreenId, Target};
use crate::xdg;

#[derive(Serialize, Deserialize)]
struct FileContents {
    target: SavedTarget,
    auto: bool,
    restore: u8,
    levels: BTreeMap<String, u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SavedTarget {
    AllScreens,
    Screen(String),
}

impl FileContents {
    fn from_state(state: &SavedState) -> Self {
        Self {
            target: match &state.target {
                Target::AllScreens => SavedTarget::AllScreens,
                Target::Screen(id) => SavedTarget::Screen(id.as_saved().into()),
            },
            auto: state.auto.is_on(),
            restore: state.restore.percent(),
            levels: state.levels.iter().map(|(id, level)| (id.as_saved().into(), level.percent())).collect(),
        }
    }

    fn into_state(self) -> Result<SavedState> {
        Ok(SavedState {
            target: match self.target {
                SavedTarget::AllScreens => Target::AllScreens,
                SavedTarget::Screen(id) => Target::Screen(ScreenId::from_saved(id)),
            },
            auto: if self.auto { AutoMode::switched_on() } else { AutoMode::Off },
            restore: Brightness::new(self.restore)?,
            levels: self
                .levels
                .into_iter()
                .map(|(id, level)| Ok((ScreenId::from_saved(id), Brightness::new(level)?)))
                .collect::<Result<_>>()?,
        })
    }
}

pub struct StateFile {
    path: PathBuf,
}

impl StateFile {
    pub fn locate() -> Option<Self> {
        Some(Self { path: xdg::state_home()?.join(env!("CARGO_PKG_NAME")).join("state.toml") })
    }

    /// The state of the last run; `None` on the first run.
    pub fn load(&self) -> Result<Option<SavedState>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", self.path.display())),
        };
        let contents: FileContents = toml::from_str(&text).with_context(|| self.path.display().to_string())?;
        contents.into_state().map(Some).with_context(|| self.path.display().to_string())
    }

    /// Writes to a temporary file first, so a crash never leaves half a file.
    pub fn save(&self, state: &SavedState) -> Result<()> {
        let text = toml::to_string(&FileContents::from_state(state))?;
        let tmp = self.path.with_extension("toml.tmp");
        self.path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&tmp, text))
            .and_then(|()| std::fs::rename(&tmp, &self.path))
            .with_context(|| format!("cannot write {}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_roundtrips_through_the_file_format() {
        for target in [Target::AllScreens, Target::Screen(ScreenId::new("ddc", "DEL-U2720Q-1"))] {
            let state = SavedState {
                target,
                auto: AutoMode::switched_on(),
                restore: Brightness::constant(35),
                levels: [
                    (ScreenId::new("ddc", "DEL-U2720Q-1"), Brightness::constant(60)),
                    (ScreenId::new("gamma", "hyprsunset"), Brightness::FULL),
                ]
                .into(),
            };
            let text = toml::to_string(&FileContents::from_state(&state)).unwrap();
            let back = toml::from_str::<FileContents>(&text).unwrap().into_state().unwrap();
            assert_eq!(back, state, "{text}");
        }
    }
}
