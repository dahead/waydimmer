//! UI translations (English / German) and persistence of the chosen language.

use std::path::PathBuf;

use clap::ValueEnum;

use crate::brightness::Brightness;
use crate::xdg;

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum Lang {
    /// English
    En,
    /// Deutsch
    De,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::De];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::De => "Deutsch",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        let code = code.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| code.starts_with(l.code()))
    }

    /// Language from the environment (`LC_ALL` > `LC_MESSAGES` > `LANG`), English otherwise.
    fn from_env() -> Self {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .and_then(|v| Self::from_code(&v))
            .unwrap_or(Lang::En)
    }

    fn config_file() -> Option<PathBuf> {
        Some(xdg::config_home()?.join(env!("CARGO_PKG_NAME")).join("lang"))
    }

    /// Saved choice from the tray menu, else the locale.
    pub fn load() -> Self {
        Self::config_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| Self::from_code(&s))
            .unwrap_or_else(Self::from_env)
    }

    pub fn save(self) {
        let Some(path) = Self::config_file() else { return };
        let res = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, format!("{}\n", self.code())));
        if let Err(e) = res {
            log::warn!("could not save language to {}: {e}", path.display());
        }
    }

    // --- UI strings -------------------------------------------------------

    pub fn brightness(self, level: Brightness) -> String {
        match self {
            Lang::En => format!("Brightness: {level}"),
            Lang::De => format!("Helligkeit: {level}"),
        }
    }

    pub fn hint(self, restore: Brightness) -> String {
        let full = Brightness::FULL;
        match self {
            Lang::En => format!("Wheel: brighter/darker · Click: {full} ↔ {restore}"),
            Lang::De => format!("Mausrad: heller/dunkler · Klick: {full} ↔ {restore}"),
        }
    }

    pub fn language(self) -> &'static str {
        match self {
            Lang::En => "Language",
            Lang::De => "Sprache",
        }
    }

    pub fn screens(self) -> &'static str {
        match self {
            Lang::En => "Screens",
            Lang::De => "Bildschirme",
        }
    }

    pub fn all_screens(self) -> &'static str {
        match self {
            Lang::En => "All screens (in sync)",
            Lang::De => "Alle Bildschirme (synchron)",
        }
    }

    pub fn auto_mode(self) -> &'static str {
        match self {
            Lang::En => "Auto mode (time schedule)",
            Lang::De => "Automatik (Zeitplan)",
        }
    }

    pub fn no_schedule(self) -> &'static str {
        match self {
            Lang::En => "Auto mode: no schedule in ~/.config/waydimmer/config.toml",
            Lang::De => "Automatik: kein Zeitplan in ~/.config/waydimmer/config.toml",
        }
    }

    pub fn autostart(self) -> &'static str {
        match self {
            Lang::En => "Start at login",
            Lang::De => "Beim Anmelden starten",
        }
    }

    pub fn quit(self) -> &'static str {
        match self {
            Lang::En => "Quit",
            Lang::De => "Beenden",
        }
    }
}
