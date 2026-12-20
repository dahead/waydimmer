use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ksni::menu::{MenuItem, StandardItem, SubMenu};
use ksni::{Icon, Orientation, ToolTip};

use crate::autostart::{Autostart, AutostartUnit};
use crate::brightness::{Brightness, Direction, Floor, Step};
use crate::dimmer::{AutoModeEnded, Dimmer, Mode};
use crate::i18n::Lang;
use crate::icon;
use crate::notice::Notifier;
use crate::schedule::{Schedule, TimeOfDay};
use crate::screen::{Control, Levels, Screen};
use crate::worker::Job;

/// Levels offered in the menu, besides the floor.
const PRESETS: [Brightness; 5] = [
    Brightness::FULL,
    Brightness::constant(75),
    Brightness::constant(50),
    Brightness::constant(25),
    Brightness::OFF,
];

/// Name of the icon for all screens, and the sender of notices.
pub const APP_NAME: &str = "WayDimmer";

/// Sizes the icon is rendered in, so hosts can pick a sharp one.
const ICON_SIZES: [i32; 6] = [16, 22, 24, 32, 48, 64];

/// Everything the tray icons show and change, shared by all of them.
pub struct TrayState {
    pub dimmer: Dimmer,
    pub step: Step,
    pub invert: bool,
    pub lang: Lang,
    /// Time schedule for auto mode; `None` if the settings file has none.
    pub schedule: Option<Schedule>,
    /// Receives the dimmer after every change, to set the screens and save it.
    pub worker: Sender<Job>,
    /// Systemd user unit for starting at login; `None` if it cannot be managed here.
    pub unit: Option<AutostartUnit>,
    pub autostart: Autostart,
    /// Tells the user on screen when a change by hand ends auto mode.
    pub notifier: Notifier,
}

impl TrayState {
    fn change<R>(&mut self, change: impl FnOnce(&mut Dimmer) -> R) -> R {
        let before = self.dimmer.clone();
        let result = change(&mut self.dimmer);
        if self.dimmer != before {
            // The worker coalesces bursts, so sending every step is fine.
            let _ = self.worker.send(Job::Apply(self.dimmer.clone()));
        }
        result
    }

    /// A change made by hand; if it ends auto mode, says so on screen, since
    /// the menu that shows auto mode is closed while the wheel turns.
    fn by_hand(&mut self, change: impl FnOnce(&mut Dimmer) -> Option<AutoModeEnded>) {
        if let Some(ended) = self.change(change) {
            self.notifier.tell(ended.into(), self.lang);
        }
    }

    /// Takes the screens connected now in place of the ones before.
    pub fn replace_screens(&mut self, found: Vec<Screen>, floor: Floor) {
        self.change(|d| {
            if let Err(e) = d.replace_screens(found, floor) {
                log::warn!("{e}, keeping the screens found before");
            }
        });
    }

    /// Lets auto mode apply a time window that has begun since the last check.
    pub fn follow_schedule(&mut self) {
        let Some(schedule) = self.schedule.clone() else { return };
        self.change(|d| d.follow(&schedule, TimeOfDay::now()));
    }

    fn scroll(&mut self, control: &Control, delta: i32, orientation: Orientation) {
        if orientation != Orientation::Vertical || delta == 0 {
            return;
        }
        log::debug!("scroll delta={delta}");
        // waybar & most GTK hosts send negative deltas for "wheel up".
        let up = (delta < 0) != self.invert;
        let direction = if up { Direction::Brighter } else { Direction::Darker };
        let step = self.step;
        self.by_hand(|d| d.step(control, step, direction));
    }

    fn toggle_autostart(&mut self) {
        let Some(unit) = &self.unit else { return };
        if let Err(e) = unit.set(self.autostart.toggled()) {
            log::warn!("autostart: {e:#}");
        }
        // Ask systemd instead of assuming the change went through.
        self.autostart = unit.state();
    }

    /// What the icon for `control` stands for: the screen's number and
    /// caption, or the app for all screens.
    fn name(&self, control: &Control) -> String {
        match (self.dimmer.number(control), self.dimmer.screen(control)) {
            (Some(number), Some(screen)) => format!("{} · {}", self.lang.screen(number), screen.caption(self.lang)),
            _ => APP_NAME.into(),
        }
    }

    fn preset(&self, control: &Control, level: Brightness) -> MenuItem<DimIcon> {
        let level = self.dimmer.floored(level);
        let current = self.dimmer.levels_of(control).map(Levels::level);
        let control = control.clone();
        choice(&level.to_string(), current == Some(level), move |t| t.by_hand(|d| d.set(&control, level)))
    }

    fn mode_item(&self, control: &Control, mode: Mode) -> MenuItem<DimIcon> {
        let control = control.clone();
        choice(mode.label(self.lang), mode == self.dimmer.mode(), move |t| {
            t.change(|d| d.set_mode(mode, &control));
        })
    }

    /// Switches auto mode, or explains where its schedule goes if there is none.
    fn auto_item(&self) -> MenuItem<DimIcon> {
        match &self.schedule {
            Some(_) => switch(self.lang.auto_mode(), self.dimmer.is_auto(), |t| {
                let Some(schedule) = t.schedule.clone() else { return };
                t.change(|d| d.toggle_auto(&schedule, TimeOfDay::now()));
            }),
            None => StandardItem {
                label: Mark::Switch { on: false }.label(self.lang.no_schedule()),
                enabled: false,
                ..Default::default()
            }
            .into(),
        }
    }

    fn autostart_item(&self) -> MenuItem<DimIcon> {
        switch(self.lang.autostart(), self.autostart.is_enabled(), Self::toggle_autostart)
    }

    fn language_menu(&self) -> MenuItem<DimIcon> {
        SubMenu {
            label: self.lang.language().into(),
            submenu: Lang::ALL
                .into_iter()
                .map(|lang| {
                    choice(lang.native_name(), lang == self.lang, move |t| {
                        t.lang = lang;
                        t.lang.save();
                    })
                })
                .collect(),
            ..Default::default()
        }
        .into()
    }

    /// Groups split by separators: the levels, sync or manual (with more than
    /// one screen), the switches and the language, and quit.
    fn menu(&self, control: &Control) -> Vec<MenuItem<DimIcon>> {
        let mut items: Vec<MenuItem<DimIcon>> = PRESETS.into_iter().map(|p| self.preset(control, p)).collect();
        if self.dimmer.screens().len() > 1 {
            items.push(MenuItem::Separator);
            items.extend(Mode::ALL.into_iter().map(|mode| self.mode_item(control, mode)));
        }
        items.push(MenuItem::Separator);
        items.push(self.auto_item());
        if self.unit.is_some() {
            items.push(self.autostart_item());
        }
        items.push(self.language_menu());
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: self.lang.quit().into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        );
        items
    }

    fn tool_tip(&self, control: &Control) -> ToolTip {
        let Some(levels) = self.dimmer.levels_of(control) else { return ToolTip::default() };
        let hint = self.lang.hint(levels.restore());
        let description = match self.dimmer.number(control) {
            // A single screen: its level is the title.
            Some(_) => hint,
            // All screens: list them, the levels are equal but the captions are not.
            None => std::iter::once(hint)
                .chain(self.dimmer.screens().iter().map(|s| s.caption(self.lang).to_owned()))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        ToolTip {
            title: format!("{} – {}", self.name(control), self.lang.brightness(levels.level())),
            description,
            ..Default::default()
        }
    }
}

/// Tells the icons that what they show may have changed.
pub struct IconsOutdated;

/// The tray state as the icons, the worker and the schedule share it. Every
/// change through [`SharedTray::act`] tells the icons to show it.
#[derive(Clone)]
pub struct SharedTray {
    state: Arc<Mutex<TrayState>>,
    icons: Sender<IconsOutdated>,
}

impl SharedTray {
    pub fn new(state: TrayState, icons: Sender<IconsOutdated>) -> Self {
        Self { state: Arc::new(Mutex::new(state)), icons }
    }

    fn lock(&self) -> MutexGuard<'_, TrayState> {
        // A panic elsewhere leaves the state as consistent as any change does.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the state without changing it.
    pub fn read<R>(&self, read: impl FnOnce(&TrayState) -> R) -> R {
        read(&self.lock())
    }

    /// Changes the state, then has every icon show the result.
    pub fn act<R>(&self, act: impl FnOnce(&mut TrayState) -> R) -> R {
        let result = act(&mut self.lock());
        let _ = self.icons.send(IconsOutdated);
        result
    }
}

/// One tray icon: for all screens in sync mode, for one screen in manual mode.
pub struct DimIcon {
    control: Control,
    tray: SharedTray,
}

impl DimIcon {
    pub fn new(control: Control, tray: SharedTray) -> Self {
        Self { control, tray }
    }
}

impl ksni::Tray for DimIcon {
    fn id(&self) -> String {
        self.control.icon_id()
    }

    fn title(&self) -> String {
        self.tray.read(|t| match t.dimmer.levels_of(&self.control) {
            Some(levels) => format!("{} – {}", t.name(&self.control), levels.level()),
            None => t.name(&self.control),
        })
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.tray.read(|t| {
            let Some(levels) = t.dimmer.levels_of(&self.control) else { return Vec::new() };
            icon::render(levels.level(), t.dimmer.number(&self.control), &ICON_SIZES)
        })
    }

    fn tool_tip(&self) -> ToolTip {
        self.tray.read(|t| t.tool_tip(&self.control))
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        self.tray.act(|t| t.scroll(&self.control, delta, orientation));
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.tray.act(|t| t.by_hand(|d| d.toggle_full(&self.control)));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.tray.read(|t| t.menu(&self.control))
    }
}

/// How a menu entry shows its state, written in front of its label. Tray
/// hosts draw their own check boxes and radio dots, and a bar's CSS can hide
/// them (e.g. waybar with `* { border: none; min-height: 0; }`).
#[derive(Copy, Clone)]
enum Mark {
    /// One entry of a group, of which exactly one is chosen: ● or ○.
    Choice { chosen: bool },
    /// An entry switched on or off by itself: ☑ or ☐.
    Switch { on: bool },
}

impl Mark {
    fn symbol(self) -> char {
        match self {
            Mark::Choice { chosen: true } => '●',
            Mark::Choice { chosen: false } => '○',
            Mark::Switch { on: true } => '☑',
            Mark::Switch { on: false } => '☐',
        }
    }

    fn label(self, text: &str) -> String {
        escape(&format!("{} {text}", self.symbol()))
    }

    fn item(self, text: &str, act: impl Fn(&mut TrayState) + Send + 'static) -> MenuItem<DimIcon> {
        StandardItem {
            label: self.label(text),
            activate: Box::new(move |icon: &mut DimIcon| icon.tray.act(&act)),
            ..Default::default()
        }
        .into()
    }
}

/// An entry of a group, of which exactly one is chosen.
fn choice(text: &str, chosen: bool, act: impl Fn(&mut TrayState) + Send + 'static) -> MenuItem<DimIcon> {
    Mark::Choice { chosen }.item(text, act)
}

/// An entry switched on or off by itself.
fn switch(text: &str, on: bool, act: impl Fn(&mut TrayState) + Send + 'static) -> MenuItem<DimIcon> {
    Mark::Switch { on }.item(text, act)
}

/// Menu labels treat `_` as a mnemonic marker; doubling it shows it literally.
fn escape(label: &str) -> String {
    label.replace('_', "__")
}
