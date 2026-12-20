use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ksni::menu::{MenuItem, StandardItem, SubMenu};
use ksni::{Icon, Orientation, ToolTip};

use crate::autostart::{Autostart, AutostartUnit};
use crate::brightness::{Brightness, Direction, Floor, Step};
use crate::dimmer::Dimmer;
use crate::i18n::Lang;
use crate::icon;
use crate::schedule::{Schedule, TimeOfDay};
use crate::screen::{Screen, Target};
use crate::worker::Job;

/// Levels offered in the menu, besides the floor.
const PRESETS: [Brightness; 5] = [
    Brightness::FULL,
    Brightness::constant(75),
    Brightness::constant(50),
    Brightness::constant(25),
    Brightness::OFF,
];

/// Icon that marks the chosen or switched-on menu entry. Tray hosts style
/// their own check boxes and radio dots, and a bar's CSS can hide them (e.g.
/// waybar with `* { border: none; min-height: 0; }`), so every choice in the
/// menu carries this icon instead.
const SELECTED_ICON: &str = "object-select-symbolic";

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
}

impl TrayState {
    fn change(&mut self, change: impl FnOnce(&mut Dimmer)) {
        let before = self.dimmer.clone();
        change(&mut self.dimmer);
        if self.dimmer != before {
            // The worker coalesces bursts, so sending every step is fine.
            let _ = self.worker.send(Job::Apply(self.dimmer.clone()));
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

    fn toggle_autostart(&mut self) {
        let Some(unit) = &self.unit else { return };
        if let Err(e) = unit.set(self.autostart.toggled()) {
            log::warn!("autostart: {e:#}");
        }
        // Ask systemd instead of assuming the change went through.
        self.autostart = unit.state();
    }

    fn preset(&self, level: Brightness) -> MenuItem<DimIcon> {
        let level = self.dimmer.floored(level);
        choice(level.to_string(), level == self.dimmer.level(), move |t| t.change(|d| d.set(level)))
    }

    /// Every target the tray can control, with its menu label.
    fn targets(&self) -> Vec<(Target, String)> {
        std::iter::once((Target::AllScreens, self.lang.all_screens().to_owned()))
            .chain(self.dimmer.screens().iter().map(|s| (Target::Screen(s.id().clone()), s.describe(self.lang))))
            .collect()
    }

    fn screens_menu(&self) -> MenuItem<DimIcon> {
        SubMenu {
            label: self.lang.screens().into(),
            icon_name: "video-display".into(),
            submenu: self
                .targets()
                .into_iter()
                .map(|(target, label)| {
                    let selected = target == *self.dimmer.target();
                    choice(label, selected, move |t| t.change(|d| d.select(target.clone())))
                })
                .collect(),
            ..Default::default()
        }
        .into()
    }

    /// Switches auto mode, or explains where its schedule goes if there is none.
    fn auto_item(&self) -> MenuItem<DimIcon> {
        match &self.schedule {
            Some(_) => choice(self.lang.auto_mode().into(), self.dimmer.is_auto(), |t| {
                let Some(schedule) = t.schedule.clone() else { return };
                t.change(|d| d.toggle_auto(&schedule, TimeOfDay::now()));
            }),
            None => StandardItem { label: escape(self.lang.no_schedule()), enabled: false, ..Default::default() }.into(),
        }
    }

    fn autostart_item(&self) -> MenuItem<DimIcon> {
        choice(self.lang.autostart().into(), self.autostart.is_enabled(), Self::toggle_autostart)
    }

    fn language_menu(&self) -> MenuItem<DimIcon> {
        SubMenu {
            label: self.lang.language().into(),
            icon_name: "preferences-desktop-locale".into(),
            submenu: Lang::ALL
                .into_iter()
                .map(|lang| {
                    choice(lang.native_name().into(), lang == self.lang, move |t| {
                        t.lang = lang;
                        t.lang.save();
                    })
                })
                .collect(),
            ..Default::default()
        }
        .into()
    }

    fn menu(&self) -> Vec<MenuItem<DimIcon>> {
        let mut items = vec![
            StandardItem { label: self.lang.brightness(self.dimmer.level()), enabled: false, ..Default::default() }.into(),
            MenuItem::Separator,
        ];
        items.extend(PRESETS.into_iter().map(|p| self.preset(p)));
        items.push(MenuItem::Separator);
        items.push(self.auto_item());
        if self.dimmer.screens().len() > 1 {
            items.push(self.screens_menu());
        }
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

/// One tray icon.
pub struct DimIcon {
    tray: SharedTray,
}

impl DimIcon {
    pub fn new(tray: SharedTray) -> Self {
        Self { tray }
    }
}

impl ksni::Tray for DimIcon {
    fn id(&self) -> String {
        env!("CARGO_PKG_NAME").into()
    }

    fn title(&self) -> String {
        self.tray.read(|t| format!("WayDimmer – {}", t.dimmer.level()))
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.tray.read(|t| icon::render(t.dimmer.level(), &ICON_SIZES))
    }

    fn tool_tip(&self) -> ToolTip {
        self.tray.read(|t| ToolTip {
            title: t.lang.brightness(t.dimmer.level()),
            description: std::iter::once(t.lang.hint(t.dimmer.restore_level()))
                .chain(t.dimmer.screens().iter().map(|s| s.describe(t.lang)))
                .collect::<Vec<_>>()
                .join("\n"),
            ..Default::default()
        })
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        self.tray.act(|t| t.scroll(delta, orientation));
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.tray.act(|t| t.change(Dimmer::toggle_full));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.tray.read(TrayState::menu)
    }
}

/// A menu entry that is either chosen/on or not, marked with [`SELECTED_ICON`].
fn choice(label: String, selected: bool, act: impl Fn(&mut TrayState) + Send + 'static) -> MenuItem<DimIcon> {
    StandardItem {
        label: escape(&label),
        icon_name: if selected { SELECTED_ICON.into() } else { String::new() },
        activate: Box::new(move |icon: &mut DimIcon| icon.tray.act(&act)),
        ..Default::default()
    }
    .into()
}

/// Menu labels treat `_` as a mnemonic marker; doubling it shows it literally.
fn escape(label: &str) -> String {
    label.replace('_', "__")
}
