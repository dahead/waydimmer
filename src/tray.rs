use std::sync::mpsc::Sender;

use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, Orientation, ToolTip};

use crate::autostart::{Autostart, AutostartUnit};
use crate::brightness::{Brightness, Direction, Floor, Step};
use crate::i18n::Lang;
use crate::icon;

/// Levels offered in the menu, besides the floor.
const PRESETS: [Brightness; 5] = [
    Brightness::FULL,
    Brightness::constant(75),
    Brightness::constant(50),
    Brightness::constant(25),
    Brightness::OFF,
];

/// Level the left click returns to from full brightness when none was dimmed yet.
pub const DEFAULT_RESTORE: Brightness = Brightness::constant(50);

/// Sizes the icon is rendered in, so hosts can pick a sharp one.
const ICON_SIZES: [i32; 6] = [16, 22, 24, 32, 48, 64];

pub struct DimTray {
    pub level: Brightness,
    pub step: Step,
    pub floor: Floor,
    pub invert: bool,
    pub lang: Lang,
    /// Backend descriptions per language, indexed like [`Lang::ALL`].
    pub backends: Vec<Vec<String>>,
    pub tx: Sender<Brightness>,
    /// Level to return to when left-click toggles back from 100 %.
    pub restore: Brightness,
    /// Systemd user unit for starting at login; `None` if it cannot be managed here.
    pub unit: Option<AutostartUnit>,
    pub autostart: Autostart,
}

impl DimTray {
    fn set_level(&mut self, level: Brightness) {
        let level = self.floor.lift(level);
        if level != self.level {
            self.level = level;
            // The worker coalesces bursts, so sending every step is fine.
            let _ = self.tx.send(level);
        }
    }

    fn backend_labels(&self) -> &[String] {
        let idx = Lang::ALL.iter().position(|l| *l == self.lang).unwrap_or(0);
        &self.backends[idx]
    }

    fn preset(&self, level: Brightness) -> MenuItem<Self> {
        let level = self.floor.lift(level);
        StandardItem {
            label: level.to_string(),
            icon_name: if level == self.level { "object-select-symbolic".into() } else { String::new() },
            activate: Box::new(move |t: &mut Self| t.set_level(level)),
            ..Default::default()
        }
        .into()
    }

    fn toggle_autostart(&mut self) {
        let Some(unit) = &self.unit else { return };
        if let Err(e) = unit.set(self.autostart.toggled()) {
            log::warn!("autostart: {e:#}");
        }
        // Ask systemd instead of assuming the change went through.
        self.autostart = unit.state();
    }

    fn autostart_item(&self) -> MenuItem<Self> {
        CheckmarkItem {
            label: self.lang.autostart().into(),
            checked: self.autostart.is_enabled(),
            activate: Box::new(Self::toggle_autostart),
            ..Default::default()
        }
        .into()
    }

    fn language_menu(&self) -> MenuItem<Self> {
        SubMenu {
            label: self.lang.language().into(),
            icon_name: "preferences-desktop-locale".into(),
            submenu: vec![
                RadioGroup {
                    selected: Lang::ALL.iter().position(|l| *l == self.lang).unwrap_or(0),
                    select: Box::new(|t: &mut Self, idx| {
                        t.lang = Lang::ALL[idx];
                        t.lang.save();
                    }),
                    options: Lang::ALL
                        .iter()
                        .map(|l| RadioItem { label: l.native_name().into(), ..Default::default() })
                        .collect(),
                }
                .into(),
            ],
            ..Default::default()
        }
        .into()
    }
}

impl ksni::Tray for DimTray {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").into()
    }

    fn title(&self) -> String {
        format!("WayDimmer – {}", self.level)
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        icon::render(self.level, &ICON_SIZES)
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.lang.brightness(self.level),
            description: format!("{}\n{}", self.lang.hint(self.restore), self.backend_labels().join("\n")),
            ..Default::default()
        }
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        if orientation != Orientation::Vertical || delta == 0 {
            return;
        }
        log::debug!("scroll delta={delta}");
        // waybar & most GTK hosts send negative deltas for "wheel up".
        let up = (delta < 0) != self.invert;
        let direction = if up { Direction::Brighter } else { Direction::Darker };
        self.set_level(self.level.stepped(self.step, direction));
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        if self.level < Brightness::FULL {
            self.restore = self.level;
            self.set_level(Brightness::FULL);
        } else {
            self.set_level(self.restore);
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            StandardItem { label: self.lang.brightness(self.level), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
        ];
        items.extend(PRESETS.into_iter().map(|p| self.preset(p)));
        items.push(MenuItem::Separator);
        items.extend(self.backend_labels().iter().map(|b| {
            StandardItem { label: b.replace('_', "__"), enabled: false, ..Default::default() }.into()
        }));
        items.push(MenuItem::Separator);
        if self.unit.is_some() {
            items.push(self.autostart_item());
        }
        items.push(self.language_menu());
        items.push(
            StandardItem {
                label: self.lang.quit().into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}
