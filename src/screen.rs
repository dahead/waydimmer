//! Screens the tray dims and which of them a change applies to.

use std::fmt;

use crate::brightness::Brightness;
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

/// One dimmable screen and its current level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    id: ScreenId,
    caption: Caption,
    level: Brightness,
}

impl Screen {
    pub fn new(id: ScreenId, caption: Caption, level: Brightness) -> Self {
        Self { id, caption, level }
    }

    pub fn id(&self) -> &ScreenId {
        &self.id
    }

    pub fn level(&self) -> Brightness {
        self.level
    }

    pub fn set(&mut self, level: Brightness) {
        self.level = level;
    }

    /// Menu and tooltip line, e.g. `DDC/CI: U2720Q – 60 %`.
    pub fn describe(&self, lang: Lang) -> String {
        format!("{} – {}", self.caption.text(lang), self.level)
    }
}

/// Which screens a change made in the tray applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Every screen, all kept at the same level.
    AllScreens,
    /// A single screen; the others keep their level.
    Screen(ScreenId),
}

impl Target {
    pub fn includes(&self, screen: &Screen) -> bool {
        match self {
            Target::AllScreens => true,
            Target::Screen(id) => screen.id() == id,
        }
    }
}
