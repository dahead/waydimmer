use std::sync::mpsc::Sender;

use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, Orientation, ToolTip};

use crate::autostart::{Autostart, AutostartUnit};
use crate::brightness::{Brightness, Direction, Step};
use crate::dimmer::Dimmer;
use crate::i18n::Lang;
use crate::icon;
use crate::schedule::{Schedule, TimeOfDay};
use crate::screen::Target;

/// Levels offered in the menu, besides the floor.
const PRESETS: [Brightness; 5] = [
    Brightness::FULL,
    Brightness::constant(75),
    Brightness::constant(50),
    Brightness::constant(25),
    Brightness::OFF,
];

/// Sizes the icon is rendered in, so hosts can pick a sharp one.
const ICON_SIZES: [i32; 6] = [16, 22, 24, 32, 48, 64];

pub struct DimTray {
    pub dimmer: Dimmer,
    pub step: Step,
    pub invert: bool,
    pub lang: Lang,
    /// Time schedule for auto mode; `None` if the settings file has none.
    pub schedule: Option<Schedule>,
    /// Receives the dimmer after every change, to set the screens and save it.
    pub tx: Sender<Dimmer>,
    /// Systemd user unit for starting at login; `None` if it cannot be managed here.
    pub unit: Option<AutostartUnit>,
    pub autostart: Autostart,
}

impl DimTray {
    fn change(&mut self, change: impl FnOnce(&mut Dimmer)) {
        let before = self.dimmer.clone();
        change(&mut self.dimmer);
        if self.dimmer != before {
            // The worker coalesces bursts, so sending every step is fine.
            let _ = self.tx.send(self.dimmer.clone());
        }
    }

    /// Lets auto mode apply a time window that has begun since the last check.
    pub fn follow_schedule(&mut self) {
        let Some(schedule) = self.schedule.clone() else { return };
        self.change(|d| d.follow(&schedule, TimeOfDay::now()));
    }

    fn preset(&self, level: Brightness) -> MenuItem<Self> {
        let level = self.dimmer.floored(level);
        StandardItem {
            label: level.to_string(),
            icon_name: if level == self.dimmer.level() { "object-select-symbolic".into() } else { String::new() },
            activate: Box::new(move |t: &mut Self| t.change(|d| d.set(level))),
            ..Default::default()
        }
        .into()
    }

    /// Every target the tray can control, with its menu label.
    fn targets(&self) -> Vec<(Target, String)> {
        std::iter::once((Target::AllScreens, self.lang.all_screens().to_owned()))
            .chain(self.dimmer.screens().iter().map(|s| (Target::Screen(s.id().clone()), s.describe(self.lang))))
            .collect()
    }

    fn screens_menu(&self) -> MenuItem<Self> {
        let targets = self.targets();
        SubMenu {
            label: self.lang.screens().into(),
            icon_name: "video-display".into(),
            submenu: vec![
                RadioGroup {
                    selected: targets.iter().position(|(t, _)| t == self.dimmer.target()).unwrap_or(0),
                    select: Box::new(|t: &mut Self, idx| {
                        if let Some((target, _)) = t.targets().into_iter().nth(idx) {
                            t.change(|d| d.select(target));
                        }
                    }),
                    options: targets
                        .into_iter()
                        .map(|(_, label)| RadioItem { label: escape(&label), ..Default::default() })
                        .collect(),
                }
                .into(),
            ],
            ..Default::default()
        }
        .into()
    }

    fn auto_item(&self) -> MenuItem<Self> {
        CheckmarkItem {
            label: self.lang.auto_mode().into(),
            checked: self.dimmer.is_auto(),
            activate: Box::new(|t: &mut Self| {
                let Some(schedule) = t.schedule.clone() else { return };
                t.change(|d| d.toggle_auto(&schedule, TimeOfDay::now()));
            }),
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
        format!("WayDimmer – {}", self.dimmer.level())
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        icon::render(self.dimmer.level(), &ICON_SIZES)
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.lang.brightness(self.dimmer.level()),
            description: std::iter::once(self.lang.hint(self.dimmer.restore_level()))
                .chain(self.dimmer.screens().iter().map(|s| s.describe(self.lang)))
                .collect::<Vec<_>>()
                .join("\n"),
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
        let step = self.step;
        self.change(|d| d.step(step, direction));
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.change(Dimmer::toggle_full);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            StandardItem { label: self.lang.brightness(self.dimmer.level()), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
        ];
        items.extend(PRESETS.into_iter().map(|p| self.preset(p)));
        items.push(MenuItem::Separator);
        if self.schedule.is_some() {
            items.push(self.auto_item());
        }
        if self.dimmer.screens().len() > 1 {
            items.push(self.screens_menu());
        }
        items.push(MenuItem::Separator);
        items.extend(self.dimmer.screens().iter().map(|s| {
            StandardItem { label: escape(&s.describe(self.lang)), enabled: false, ..Default::default() }.into()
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

/// Menu labels treat `_` as a mnemonic marker; doubling it shows it literally.
fn escape(label: &str) -> String {
    label.replace('_', "__")
}
