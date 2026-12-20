//! The settings file, `$XDG_CONFIG_HOME/waydimmer/config.toml`. It holds the
//! time schedule for auto mode:
//!
//! ```toml
//! [[schedule]]
//! from = "07:00"
//! to = "18:00"
//! brightness = 100
//!
//! [[schedule]]
//! from = "22:00"      # windows may cross midnight
//! to = "06:00"
//! brightness = 30
//! ```

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::brightness::Brightness;
use crate::schedule::{Schedule, TimeWindow};
use crate::xdg;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileContents {
    #[serde(default)]
    schedule: Vec<WindowEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowEntry {
    from: String,
    to: String,
    brightness: u8,
}

impl WindowEntry {
    fn parse(self) -> Result<TimeWindow> {
        Ok(TimeWindow::new(self.from.parse()?, self.to.parse()?, Brightness::new(self.brightness)?)?)
    }
}

fn parse_schedule(text: &str) -> Result<Option<Schedule>> {
    let contents: FileContents = toml::from_str(text)?;
    if contents.schedule.is_empty() {
        return Ok(None);
    }
    let windows = contents.schedule.into_iter().map(WindowEntry::parse).collect::<Result<Vec<_>>>()?;
    Ok(Some(Schedule::new(windows)?))
}

pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn locate() -> Option<Self> {
        Some(Self { path: xdg::config_home()?.join(env!("CARGO_PKG_NAME")).join("config.toml") })
    }

    /// The schedule for auto mode; `None` if the file has none.
    pub fn schedule(&self) -> Result<Option<Schedule>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", self.path.display())),
        };
        parse_schedule(&text).with_context(|| self.path.display().to_string())
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::TimeOfDay;

    #[test]
    fn reads_the_documented_example() {
        let text = r#"
            [[schedule]]
            from = "07:00"
            to = "18:00"
            brightness = 100

            [[schedule]]
            from = "22:00"      # windows may cross midnight
            to = "06:00"
            brightness = 30
        "#;
        let schedule = parse_schedule(text).unwrap().unwrap();
        let at = |t: &str| schedule.window_at(t.parse::<TimeOfDay>().unwrap()).map(TimeWindow::brightness);
        assert_eq!(at("12:00"), Some(Brightness::FULL));
        assert_eq!(at("23:00"), Some(Brightness::constant(30)));
        assert_eq!(at("20:00"), None);
    }

    #[test]
    fn a_file_without_schedule_disables_auto_mode() {
        assert_eq!(parse_schedule("").unwrap(), None);
    }

    #[test]
    fn rejects_typos_and_invalid_values() {
        for text in [
            "[[schedule]]\nfrom = \"07:00\"\nuntil = \"18:00\"\nbrightness = 100",
            "[[schedule]]\nfrom = \"07:00\"\nto = \"25:00\"\nbrightness = 100",
            "[[schedule]]\nfrom = \"07:00\"\nto = \"18:00\"\nbrightness = 120",
        ] {
            assert!(parse_schedule(text).is_err(), "{text}");
        }
    }
}
