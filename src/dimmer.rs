//! The tray's dimming state: every screen's levels, whether the screens are
//! dimmed together or one by one, and whether the time schedule is in charge.

use std::collections::HashMap;
use std::fmt;

use crate::brightness::{Brightness, Direction, Floor, Step};
use crate::i18n::Lang;
use crate::schedule::{Schedule, TimeOfDay, TimeWindow};
use crate::screen::{Control, Levels, Screen, ScreenId, ScreenNumber};

/// Whether the time schedule sets the brightness.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AutoMode {
    Off,
    /// Follows the schedule; `entered` is the window applied last, so a
    /// window is applied once when it begins, not on every check.
    On { entered: Option<TimeWindow> },
}

impl AutoMode {
    /// Auto mode as saved: on, waiting to apply the window in effect.
    pub fn switched_on() -> Self {
        AutoMode::On { entered: None }
    }

    pub fn is_on(self) -> bool {
        matches!(self, AutoMode::On { .. })
    }

    /// The level the schedule has set every screen to, if it has set one.
    fn scheduled(self) -> Option<Brightness> {
        match self {
            AutoMode::Off => None,
            AutoMode::On { entered } => entered.map(TimeWindow::brightness),
        }
    }
}

/// A change by hand has ended auto mode: from now on the brightness stays
/// where it was put until auto mode is switched on again.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AutoModeEnded;

/// Whether the screens are dimmed together or one by one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One icon dims every screen, all at the same level.
    Sync,
    /// Every screen has an icon of its own and its own level.
    Manual,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Sync, Mode::Manual];

    /// Whether a change through the icon for `control` reaches `screen`. In
    /// sync mode every change reaches every screen, which keeps them equal.
    fn reaches(self, control: &Control, screen: &Screen) -> bool {
        match self {
            Mode::Sync => true,
            Mode::Manual => control.includes(screen),
        }
    }

    /// The icons the tray shows.
    fn controls(self, screens: &[Screen]) -> Vec<Control> {
        match self {
            Mode::Sync => vec![Control::AllScreens],
            Mode::Manual => screens.iter().map(|s| Control::Screen(s.id().clone())).collect(),
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Mode::Sync, _) => "Sync",
            (Mode::Manual, Lang::En) => "Manual",
            (Mode::Manual, Lang::De) => "Manuell",
        }
    }
}

/// What survives a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedState {
    pub mode: Mode,
    pub auto: AutoMode,
    /// Every screen seen so far, connected now or not.
    pub screens: HashMap<ScreenId, Levels>,
}

/// No screen could be dimmed.
#[derive(Debug)]
pub struct NoScreens;

impl fmt::Display for NoScreens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no screen to dim")
    }
}

impl std::error::Error for NoScreens {}

/// Invariants: there is at least one screen, every level is at or above the
/// floor, and in sync mode all screens have the same levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dimmer {
    screens: Vec<Screen>,
    /// Levels of each screen that is not connected now, for when it returns.
    departed: HashMap<ScreenId, Levels>,
    mode: Mode,
    floor: Floor,
    auto: AutoMode,
}

impl Dimmer {
    /// Dimmer for `screens` at their current levels, with the levels, mode
    /// and auto mode of the last run where they still apply. In sync mode
    /// all screens take the levels of the first one.
    pub fn new(mut screens: Vec<Screen>, floor: Floor, saved: Option<SavedState>) -> Result<Self, NoScreens> {
        if screens.is_empty() {
            return Err(NoScreens);
        }
        let mut dimmer = match saved {
            Some(mut saved) => {
                for screen in &mut screens {
                    if let Some(levels) = saved.screens.remove(screen.id()) {
                        screen.set(levels);
                    }
                }
                Self { screens, departed: saved.screens, mode: saved.mode, floor, auto: saved.auto }
            }
            None => Self { screens, departed: HashMap::new(), mode: Mode::Sync, floor, auto: AutoMode::Off },
        };
        dimmer.lift_all();
        dimmer.sync_to(dimmer.screens[0].levels());
        Ok(dimmer)
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The icons the tray shows: one for all screens, or one per screen.
    pub fn controls(&self) -> Vec<Control> {
        self.mode.controls(&self.screens)
    }

    /// The number shown on the icon for `control`.
    pub fn number(&self, control: &Control) -> Option<ScreenNumber> {
        control.number(&self.screens)
    }

    /// The single screen `control` stands for; `None` for all screens or a
    /// screen that is gone.
    pub fn screen(&self, control: &Control) -> Option<&Screen> {
        self.screens.get(self.number(control)?.index())
    }

    /// The levels of the screens `control` reaches; `None` if it reaches
    /// none, as the icon of a screen that is gone.
    pub fn levels_of(&self, control: &Control) -> Option<Levels> {
        self.reached(control).next().map(Screen::levels)
    }

    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    pub fn is_auto(&self) -> bool {
        self.auto.is_on()
    }

    /// Lowest level the menu offers instead of `level`.
    pub fn floored(&self, level: Brightness) -> Brightness {
        self.floor.lift(level)
    }

    /// A level chosen by hand for the screens `control` reaches; ends auto mode.
    pub fn set(&mut self, control: &Control, level: Brightness) -> Option<AutoModeEnded> {
        self.change(control, |levels| levels.at(level))
    }

    /// One step brighter or darker by hand; ends auto mode.
    pub fn step(&mut self, control: &Control, step: Step, direction: Direction) -> Option<AutoModeEnded> {
        self.change(control, |levels| levels.at(levels.level().stepped(step, direction)))
    }

    /// Full brightness, or back to the level dimmed to before; ends auto mode.
    pub fn toggle_full(&mut self, control: &Control) -> Option<AutoModeEnded> {
        self.change(control, Levels::toggled_full)
    }

    /// Switches between sync and manual mode. Going to sync mode brings all
    /// screens to the levels of the screen whose icon was used.
    pub fn set_mode(&mut self, mode: Mode, from: &Control) {
        let levels = self.levels_of(from).unwrap_or_else(|| self.screens[0].levels());
        self.mode = mode;
        self.sync_to(levels);
    }

    pub fn toggle_auto(&mut self, schedule: &Schedule, now: TimeOfDay) {
        match self.auto {
            AutoMode::On { .. } => self.auto = AutoMode::Off,
            AutoMode::Off => {
                self.auto = AutoMode::switched_on();
                self.follow(schedule, now);
            }
        }
    }

    /// In auto mode, sets every screen to the brightness of a time window
    /// once that window has begun.
    pub fn follow(&mut self, schedule: &Schedule, now: TimeOfDay) {
        let AutoMode::On { entered } = self.auto else { return };
        let current = schedule.window_at(now);
        if current == entered {
            return;
        }
        self.auto = AutoMode::On { entered: current };
        if let Some(window) = current {
            log::info!("auto mode: {window}");
            let level = self.floor.lift(window.brightness());
            for screen in &mut self.screens {
                screen.set(screen.levels().at(level));
            }
        }
    }

    /// Takes the screens connected now in place of the ones before. A screen
    /// that was there keeps its levels; one that returns gets the levels it
    /// had when it went away, and in auto mode the level the schedule set.
    /// In sync mode, newcomers join the levels of the others.
    pub fn replace_screens(&mut self, mut found: Vec<Screen>, floor: Floor) -> Result<(), NoScreens> {
        if found.is_empty() {
            return Err(NoScreens);
        }
        let shared = self.screens[0].levels();
        let mut before: HashMap<ScreenId, Levels> =
            self.screens.drain(..).map(|s| (s.id().clone(), s.levels())).collect();
        for screen in &mut found {
            let id = screen.id().clone();
            let levels = match before.remove(&id) {
                Some(levels) => levels,
                None => {
                    let levels = self.departed.remove(&id).unwrap_or(screen.levels());
                    self.auto.scheduled().map_or(levels, |level| levels.at(level))
                }
            };
            screen.set(levels);
        }
        self.departed.extend(before);
        self.screens = found;
        self.floor = floor;
        self.lift_all();
        self.sync_to(shared.lifted(floor));
        Ok(())
    }

    /// Every screen with the level it should have.
    pub fn screen_levels(&self) -> impl Iterator<Item = (&ScreenId, Brightness)> {
        self.screens.iter().map(|s| (s.id(), s.level()))
    }

    pub fn saved(&self) -> SavedState {
        SavedState {
            mode: self.mode,
            auto: match self.auto {
                AutoMode::Off => AutoMode::Off,
                AutoMode::On { .. } => AutoMode::switched_on(),
            },
            screens: self
                .departed
                .iter()
                .map(|(id, &levels)| (id.clone(), levels))
                .chain(self.screens.iter().map(|s| (s.id().clone(), s.levels())))
                .collect(),
        }
    }

    fn reached<'a>(&'a self, control: &'a Control) -> impl Iterator<Item = &'a Screen> {
        self.screens.iter().filter(move |s| self.mode.reaches(control, s))
    }

    /// A change by hand to the screens `control` reaches; ends auto mode,
    /// and says so if it was on.
    fn change(&mut self, control: &Control, change: impl Fn(Levels) -> Levels) -> Option<AutoModeEnded> {
        let ended = self.auto.is_on().then_some(AutoModeEnded);
        self.auto = AutoMode::Off;
        let (mode, floor) = (self.mode, self.floor);
        for screen in self.screens.iter_mut().filter(|s| mode.reaches(control, s)) {
            screen.set(change(screen.levels()).lifted(floor));
        }
        ended
    }

    fn lift_all(&mut self) {
        for screen in &mut self.screens {
            screen.set(screen.levels().lifted(self.floor));
        }
    }

    /// Keeps all screens at the same levels in sync mode.
    fn sync_to(&mut self, levels: Levels) {
        if self.mode == Mode::Sync {
            for screen in &mut self.screens {
                screen.set(levels);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Caption;

    fn screen(name: &str, percent: u8) -> Screen {
        Screen::new(ScreenId::new("test", name), Caption::new(|_| name.into()), Brightness::constant(percent))
    }

    fn only(name: &str) -> Control {
        Control::Screen(ScreenId::new("test", name))
    }

    fn levels(dimmer: &Dimmer) -> Vec<u8> {
        dimmer.screens().iter().map(|s| s.level().percent()).collect()
    }

    fn manual(screens: Vec<Screen>) -> Dimmer {
        let mut dimmer = Dimmer::new(screens, Floor::HARDWARE, None).unwrap();
        dimmer.set_mode(Mode::Manual, &Control::AllScreens);
        dimmer
    }

    fn at(text: &str) -> TimeOfDay {
        text.parse().unwrap()
    }

    fn schedule() -> Schedule {
        let day = TimeWindow::new(at("07:00"), at("18:00"), Brightness::FULL).unwrap();
        let night = TimeWindow::new(at("18:00"), at("07:00"), Brightness::constant(40)).unwrap();
        Schedule::new(vec![day, night]).unwrap()
    }

    #[test]
    fn sync_mode_starts_all_screens_at_the_first_level() {
        let dimmer = Dimmer::new(vec![screen("a", 60), screen("b", 90)], Floor::HARDWARE, None).unwrap();
        assert_eq!(levels(&dimmer), [60, 60]);
        assert_eq!(dimmer.controls(), [Control::AllScreens]);
    }

    #[test]
    fn manual_mode_has_an_icon_per_screen_that_changes_it_alone() {
        let mut dimmer = manual(vec![screen("a", 60), screen("b", 60)]);
        assert_eq!(dimmer.controls(), [only("a"), only("b")]);
        assert_eq!(dimmer.number(&only("b")).map(|n| n.to_string()), Some("2".into()));
        dimmer.set(&only("b"), Brightness::constant(30));
        dimmer.toggle_full(&only("a"));
        assert_eq!(levels(&dimmer), [100, 30]);
        dimmer.toggle_full(&only("a"));
        assert_eq!(levels(&dimmer), [60, 30]);
    }

    #[test]
    fn going_to_sync_mode_takes_the_levels_of_the_icon_used() {
        let mut dimmer = manual(vec![screen("a", 60), screen("b", 60)]);
        dimmer.set(&only("b"), Brightness::constant(30));
        dimmer.set_mode(Mode::Sync, &only("b"));
        assert_eq!(levels(&dimmer), [30, 30]);
        dimmer.step(&Control::AllScreens, "10".parse().unwrap(), Direction::Brighter);
        assert_eq!(levels(&dimmer), [40, 40]);
    }

    #[test]
    fn in_sync_mode_any_icon_reaches_every_screen() {
        let mut dimmer = Dimmer::new(vec![screen("a", 60), screen("b", 60)], Floor::HARDWARE, None).unwrap();
        dimmer.set(&only("a"), Brightness::constant(20));
        assert_eq!(levels(&dimmer), [20, 20]);
    }

    #[test]
    fn levels_never_go_below_the_floor() {
        let mut dimmer = Dimmer::new(vec![screen("a", 10)], Floor::SOFTWARE, None).unwrap();
        assert_eq!(levels(&dimmer), [20]);
        dimmer.set(&Control::AllScreens, Brightness::OFF);
        assert_eq!(levels(&dimmer), [20]);
    }

    #[test]
    fn saved_state_is_restored_for_known_screens() {
        let mut first = manual(vec![screen("a", 100), screen("b", 100)]);
        first.set(&only("a"), Brightness::constant(40));
        let saved = first.saved();

        let again = Dimmer::new(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE, Some(saved.clone())).unwrap();
        assert_eq!(again, first);

        let other = Dimmer::new(vec![screen("c", 70)], Floor::HARDWARE, Some(saved)).unwrap();
        assert_eq!(levels(&other), [70]);
        assert_eq!(other.mode(), Mode::Manual);
    }

    #[test]
    fn a_returning_screen_gets_its_last_levels_back() {
        let mut dimmer = manual(vec![screen("a", 60), screen("b", 60)]);
        dimmer.set(&only("b"), Brightness::constant(30));

        dimmer.replace_screens(vec![screen("a", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(dimmer.controls(), [only("a")]);
        assert_eq!(levels(&dimmer), [60], "a known screen keeps its level, not the one read");

        dimmer.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&dimmer), [60, 30]);
    }

    #[test]
    fn in_sync_mode_a_new_screen_joins_the_others() {
        let mut dimmer = Dimmer::new(vec![screen("a", 40)], Floor::HARDWARE, None).unwrap();
        dimmer.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&dimmer), [40, 40]);
    }

    #[test]
    fn no_screens_leave_the_dimmer_as_it_is() {
        let mut dimmer = Dimmer::new(vec![screen("a", 70)], Floor::HARDWARE, None).unwrap();
        let before = dimmer.clone();
        assert!(dimmer.replace_screens(Vec::new(), Floor::HARDWARE).is_err());
        assert_eq!(dimmer, before);
    }

    #[test]
    fn levels_of_departed_screens_survive_a_restart() {
        let mut dimmer = manual(vec![screen("a", 70), screen("b", 70)]);
        dimmer.set(&only("b"), Brightness::constant(20));
        dimmer.replace_screens(vec![screen("a", 100)], Floor::HARDWARE).unwrap();

        let mut back = Dimmer::new(vec![screen("a", 100)], Floor::HARDWARE, Some(dimmer.saved())).unwrap();
        back.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&back), [70, 20]);
    }

    #[test]
    fn a_new_screen_in_auto_mode_gets_the_scheduled_level() {
        let schedule = schedule();
        let mut dimmer = manual(vec![screen("a", 70)]);
        dimmer.toggle_auto(&schedule, at("19:00"));
        dimmer.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&dimmer), [40, 40]);
        assert!(dimmer.is_auto());
    }

    #[test]
    fn auto_mode_applies_a_window_once_when_it_begins() {
        let schedule = schedule();
        let mut dimmer = manual(vec![screen("a", 70), screen("b", 70)]);
        dimmer.toggle_auto(&schedule, at("19:00"));
        assert_eq!(levels(&dimmer), [40, 40], "the schedule sets every screen");

        dimmer.follow(&schedule, at("06:59"));
        assert_eq!(levels(&dimmer), [40, 40]);
        dimmer.follow(&schedule, at("07:00"));
        assert_eq!(levels(&dimmer), [100, 100]);
    }

    #[test]
    fn a_manual_change_ends_auto_mode() {
        let schedule = schedule();
        let mut dimmer = Dimmer::new(vec![screen("a", 70)], Floor::HARDWARE, None).unwrap();
        dimmer.toggle_auto(&schedule, at("12:00"));
        assert!(dimmer.is_auto());
        let darker = |d: &mut Dimmer| d.step(&Control::AllScreens, "5".parse().unwrap(), Direction::Darker);
        assert_eq!(darker(&mut dimmer), Some(AutoModeEnded));
        assert!(!dimmer.is_auto());
        assert_eq!(darker(&mut dimmer), None, "only the change that ends auto mode says so");
        dimmer.follow(&schedule, at("19:00"));
        assert_eq!(levels(&dimmer), [90]);
    }
}
