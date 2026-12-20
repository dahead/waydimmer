//! The state file, `$XDG_STATE_HOME/waydimmer/state.toml`: what the tray
//! restores after a restart (levels of every screen seen, sync or manual
//! mode, auto mode).

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::brightness::Brightness;
use crate::dimmer::{AutoMode, Mode, SavedState};
use crate::screen::{Levels, ScreenId};
use crate::xdg;

/// The file's layout. Files of older versions lack `mode` and `restores`
/// (and carry `target` and `restore`, which are ignored); they load in sync
/// mode, with each screen returning to its own level.
#[derive(Serialize, Deserialize)]
struct FileContents {
    #[serde(default)]
    mode: SavedMode,
    auto: bool,
    levels: BTreeMap<String, u8>,
    #[serde(default)]
    restores: BTreeMap<String, u8>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
enum SavedMode {
    #[default]
    Sync,
    Manual,
}

impl SavedMode {
    fn from_mode(mode: Mode) -> Self {
        match mode {
            Mode::Sync => SavedMode::Sync,
            Mode::Manual => SavedMode::Manual,
        }
    }

    fn into_mode(self) -> Mode {
        match self {
            SavedMode::Sync => Mode::Sync,
            SavedMode::Manual => Mode::Manual,
        }
    }
}

impl FileContents {
    fn from_state(state: &SavedState) -> Self {
        let text = |id: &ScreenId| id.as_saved().to_owned();
        Self {
            mode: SavedMode::from_mode(state.mode),
            auto: state.auto.is_on(),
            levels: state.screens.iter().map(|(id, l)| (text(id), l.level().percent())).collect(),
            restores: state.screens.iter().map(|(id, l)| (text(id), l.restore().percent())).collect(),
        }
    }

    fn into_state(self) -> Result<SavedState> {
        let restores = self.restores;
        Ok(SavedState {
            mode: self.mode.into_mode(),
            auto: if self.auto { AutoMode::switched_on() } else { AutoMode::Off },
            screens: self
                .levels
                .into_iter()
                .map(|(id, level)| {
                    let level = Brightness::new(level)?;
                    let levels = match restores.get(&id) {
                        Some(&restore) => Levels::new(level, Brightness::new(restore)?),
                        None => Levels::found_at(level),
                    };
                    Ok((ScreenId::from_saved(id), levels))
                })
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
        parse(&text).map(Some).with_context(|| self.path.display().to_string())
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

fn parse(text: &str) -> Result<SavedState> {
    toml::from_str::<FileContents>(text)?.into_state()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_roundtrips_through_the_file_format() {
        for mode in Mode::ALL {
            let state = SavedState {
                mode,
                auto: AutoMode::switched_on(),
                screens: [
                    (ScreenId::new("ddc", "DEL-U2720Q-1"), Levels::new(Brightness::constant(60), Brightness::constant(35))),
                    (ScreenId::new("gamma", "hyprsunset"), Levels::found_at(Brightness::FULL)),
                ]
                .into(),
            };
            let text = toml::to_string(&FileContents::from_state(&state)).unwrap();
            assert_eq!(parse(&text).unwrap(), state, "{text}");
        }
    }

    #[test]
    fn a_file_of_an_older_version_loads_in_sync_mode() {
        let text = "auto = false\nrestore = 40\n\n[target]\nscreen = \"ddc:a\"\n\n[levels]\n\"ddc:a\" = 30\n";
        let state = parse(text).unwrap();
        assert_eq!(state.mode, Mode::Sync);
        assert_eq!(state.screens[&ScreenId::new("ddc", "a")], Levels::found_at(Brightness::constant(30)));
    }
}
