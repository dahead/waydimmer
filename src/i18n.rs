//! UI translations (English / German) and persistence of the chosen language.

use std::path::PathBuf;

use clap::ValueEnum;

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
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("waydimmer").join("lang"))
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

    pub fn brightness(self, percent: u8) -> String {
        match self {
            Lang::En => format!("Brightness: {percent} %"),
            Lang::De => format!("Helligkeit: {percent} %"),
        }
    }

    pub fn hint(self, restore: u8) -> String {
        match self {
            Lang::En => format!("Wheel: brighter/darker · Click: 100 % ↔ {restore} %"),
            Lang::De => format!("Mausrad: heller/dunkler · Klick: 100 % ↔ {restore} %"),
        }
    }

    pub fn language(self) -> &'static str {
        match self {
            Lang::En => "Language",
            Lang::De => "Sprache",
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
