//! Screens the tray dims and which of them a change applies to.

use std::fmt;

use crate::brightness::{Brightness, Floor};
use crate::i18n::Lang;

/// Stable identity of a screen across restarts, e.g. `ddc:DEL-U2720Q-ABC123`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScreenId(String);

impl ScreenId {
    /// Identity from the dimming method (`ddc`, `backlight`, …) and a name
    /// that is unique and stable within it.
    pub fn new(method: &str, name: &str) -> Self {
        Self(format!("{method}:{name}"))
    }

    /// Identity as written by [`ScreenId::as_saved`].
    pub fn from_saved(text: String) -> Self {
        Self(text)
    }

    /// Text form for the state file.
    pub fn as_saved(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ScreenId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The name of the connector a monitor is plugged into, e.g. `DP-1`, as both
/// the kernel (without its `card1-` prefix) and Hyprland call it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Connector(String);

impl Connector {
    pub fn new(name: &str) -> Self {
        Self(name.to_owned())
    }
}

impl fmt::Display for Connector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Human readable description of a screen in every UI language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caption(Vec<(Lang, String)>);

impl Caption {
    pub fn new(text: impl Fn(Lang) -> String) -> Self {
        Self(Lang::ALL.iter().map(|&l| (l, text(l))).collect())
    }

    pub fn text(&self, lang: Lang) -> &str {
        let (_, text) = self.0.iter().find(|(l, _)| *l == lang).expect("a caption holds every language");
        text
    }
}

/// A screen's level and the level a click on its icon returns to from full
/// brightness.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Levels {
    level: Brightness,
    restore: Brightness,
}

impl Levels {
    /// Level the click returns to from full brightness when nothing was dimmed yet.
    const DEFAULT_RESTORE: Brightness = Brightness::constant(50);

    pub fn new(level: Brightness, restore: Brightness) -> Self {
        Self { level, restore }
    }

    /// Levels of a screen found at `level`: a dimmed screen returns there.
    pub fn found_at(level: Brightness) -> Self {
        let restore = if level < Brightness::FULL { level } else { Self::DEFAULT_RESTORE };
        Self { level, restore }
    }

    pub fn level(self) -> Brightness {
        self.level
    }

    pub fn restore(self) -> Brightness {
        self.restore
    }

    /// At another level, returning to the same one.
    pub fn at(self, level: Brightness) -> Self {
        Self { level, ..self }
    }

    /// Full brightness, or back to the level dimmed to before.
    pub fn toggled_full(self) -> Self {
        if self.level < Brightness::FULL {
            Self { level: Brightness::FULL, restore: self.level }
        } else {
            Self { level: self.restore, restore: self.restore }
        }
    }

    /// Both levels raised to the floor where they lie below.
    pub fn lifted(self, floor: Floor) -> Self {
        Self { level: floor.lift(self.level), restore: floor.lift(self.restore) }
    }
}

/// One dimmable screen and its levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    id: ScreenId,
    caption: Caption,
    levels: Levels,
}

impl Screen {
    /// A screen found at `level`.
    pub fn new(id: ScreenId, caption: Caption, level: Brightness) -> Self {
        Self { id, caption, levels: Levels::found_at(level) }
    }

    pub fn id(&self) -> &ScreenId {
        &self.id
    }

    pub fn levels(&self) -> Levels {
        self.levels
    }

    pub fn level(&self) -> Brightness {
        self.levels.level()
    }

    pub fn set(&mut self, levels: Levels) {
        self.levels = levels;
    }

    pub fn caption(&self, lang: Lang) -> &str {
        self.caption.text(lang)
    }
}

/// Position of a screen among all screens, counted from 1; its icon shows it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ScreenNumber(usize);

impl ScreenNumber {
    /// The number of the screen at `index` (counted from 0).
    pub fn at_index(index: usize) -> Self {
        Self(index + 1)
    }

    /// Where the screen stands in the list, counted from 0.
    pub fn index(self) -> usize {
        self.0 - 1
    }

    /// The number as a single decimal digit; `None` from 10 on.
    pub fn digit(self) -> Option<u8> {
        u8::try_from(self.0).ok().filter(|&n| n <= 9)
    }
}

impl fmt::Display for ScreenNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The screens one tray icon controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// Every screen, all kept at the same level.
    AllScreens,
    /// A single screen; the others keep their level.
    Screen(ScreenId),
}

impl Control {
    pub fn includes(&self, screen: &Screen) -> bool {
        match self {
            Control::AllScreens => true,
            Control::Screen(id) => screen.id() == id,
        }
    }

    /// The number of the single screen controlled; `None` for all screens.
    pub fn number(&self, screens: &[Screen]) -> Option<ScreenNumber> {
        match self {
            Control::AllScreens => None,
            Control::Screen(id) => screens.iter().position(|s| s.id() == id).map(ScreenNumber::at_index),
        }
    }

    /// The icon's `Id`, unique among the icons and stable across restarts.
    pub fn icon_id(&self) -> String {
        let app = env!("CARGO_PKG_NAME");
        match self {
            Control::AllScreens => app.into(),
            Control::Screen(id) => format!("{app}-{id}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_toggles_between_full_and_the_dimmed_level() {
        let dimmed = Levels::found_at(Brightness::constant(35));
        let full = dimmed.toggled_full();
        assert_eq!(full.level(), Brightness::FULL);
        assert_eq!(full.toggled_full(), dimmed);
        assert_eq!(Levels::found_at(Brightness::FULL).restore(), Levels::DEFAULT_RESTORE);
    }

    #[test]
    fn screen_numbers_have_one_digit_up_to_nine() {
        assert_eq!(ScreenNumber::at_index(0).digit(), Some(1));
        assert_eq!(ScreenNumber::at_index(8).digit(), Some(9));
        assert_eq!(ScreenNumber::at_index(9).digit(), None);
    }
}
