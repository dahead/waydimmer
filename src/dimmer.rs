//! The tray's dimming state: every screen's level, which screens a change
//! applies to, and whether the time schedule is in charge.

use std::collections::HashMap;
use std::fmt;

use crate::brightness::{Brightness, Direction, Floor, Step};
use crate::schedule::{Schedule, TimeOfDay, TimeWindow};
use crate::screen::{Screen, ScreenId, Target};

/// Level the left click returns to from full brightness when nothing was dimmed yet.
const DEFAULT_RESTORE: Brightness = Brightness::constant(50);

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

/// What survives a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedState {
    pub target: Target,
    pub auto: AutoMode,
    pub restore: Brightness,
    pub levels: HashMap<ScreenId, Brightness>,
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
/// floor, a single-screen target names one of the screens, and while all
/// screens are the target they share one level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dimmer {
    screens: Vec<Screen>,
    /// Last level of each screen that is not connected now, for when it returns.
    departed: HashMap<ScreenId, Brightness>,
    target: Target,
    floor: Floor,
    /// Level the left click returns to from full brightness.
    restore: Brightness,
    auto: AutoMode,
}

impl Dimmer {
    /// Dimmer for `screens` at their current levels, with the levels, target,
    /// auto mode and click level of the last run where they still apply.
    pub fn new(mut screens: Vec<Screen>, floor: Floor, saved: Option<SavedState>) -> Result<Self, NoScreens> {
        let first = screens.first().ok_or(NoScreens)?.level();
        let restore = if first < Brightness::FULL { first } else { DEFAULT_RESTORE };
        let mut dimmer = match saved {
            Some(mut saved) => {
                for screen in &mut screens {
                    if let Some(level) = saved.levels.remove(screen.id()) {
                        screen.set(level);
                    }
                }
                let target = match saved.target {
                    Target::Screen(id) if !screens.iter().any(|s| *s.id() == id) => Target::AllScreens,
                    target => target,
                };
                Self { screens, departed: saved.levels, target, floor, restore: saved.restore, auto: saved.auto }
            }
            None => Self {
                screens,
                departed: HashMap::new(),
                target: Target::AllScreens,
                floor,
                restore,
                auto: AutoMode::Off,
            },
        };
        for screen in &mut dimmer.screens {
            screen.set(floor.lift(screen.level()));
        }
        dimmer.sync(dimmer.level());
        Ok(dimmer)
    }

    /// The level of the targeted screens.
    pub fn level(&self) -> Brightness {
        self.screens.iter().find(|s| self.target.includes(s)).expect("the target names a screen").level()
    }

    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn restore_level(&self) -> Brightness {
        self.restore
    }

    pub fn is_auto(&self) -> bool {
        self.auto.is_on()
    }

    /// Lowest level the menu offers instead of `level`.
    pub fn floored(&self, level: Brightness) -> Brightness {
        self.floor.lift(level)
    }

    /// A level chosen by hand for the targeted screens; ends auto mode.
    pub fn set(&mut self, level: Brightness) {
        self.auto = AutoMode::Off;
        let level = self.floor.lift(level);
        for screen in self.screens.iter_mut().filter(|s| self.target.includes(s)) {
            screen.set(level);
        }
    }

    pub fn step(&mut self, step: Step, direction: Direction) {
        self.set(self.level().stepped(step, direction));
    }

    /// Full brightness, or back to the level dimmed to before.
    pub fn toggle_full(&mut self) {
        let level = self.level();
        if level < Brightness::FULL {
            self.restore = level;
            self.set(Brightness::FULL);
        } else {
            self.set(self.restore);
        }
    }

    /// Changes which screens the wheel, click and presets act on. Choosing
    /// all screens brings them to the level of the screen chosen before.
    pub fn select(&mut self, target: Target) {
        if let Target::Screen(id) = &target
            && !self.screens.iter().any(|s| s.id() == id)
        {
            log::warn!("cannot select unknown screen {id}");
            return;
        }
        let level = self.level();
        self.target = target;
        self.sync(level);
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
                screen.set(level);
            }
        }
    }

    /// Takes the screens connected now in place of the ones before. A screen
    /// that was there keeps its level; one that returns gets the level it
    /// had when it went away, or the one auto mode has set. While all
    /// screens are the target, newcomers join their level. If the chosen
    /// screen went away, all screens become the target, at the level of the
    /// first one left.
    pub fn replace_screens(&mut self, mut found: Vec<Screen>, floor: Floor) -> Result<(), NoScreens> {
        if found.is_empty() {
            return Err(NoScreens);
        }
        let shared = self.level();
        let mut before: HashMap<ScreenId, Brightness> =
            self.screens.drain(..).map(|s| (s.id().clone(), s.level())).collect();
        for screen in &mut found {
            let id = screen.id();
            let known = before.remove(id).or_else(|| self.auto.scheduled()).or_else(|| self.departed.remove(id));
            if let Some(level) = known {
                screen.set(level);
            }
            self.departed.remove(screen.id());
        }
        self.departed.extend(before);
        self.screens = found;
        self.floor = floor;
        for screen in &mut self.screens {
            screen.set(floor.lift(screen.level()));
        }
        match &self.target {
            Target::Screen(id) if !self.screens.iter().any(|s| s.id() == id) => {
                log::info!("the chosen screen {id} is gone, controlling all screens");
                self.target = Target::AllScreens;
                self.sync(self.screens[0].level());
            }
            _ => self.sync(floor.lift(shared)),
        }
        Ok(())
    }

    /// Every screen with the level it should have.
    pub fn levels(&self) -> impl Iterator<Item = (&ScreenId, Brightness)> {
        self.screens.iter().map(|s| (s.id(), s.level()))
    }

    pub fn saved(&self) -> SavedState {
        SavedState {
            target: self.target.clone(),
            auto: match self.auto {
                AutoMode::Off => AutoMode::Off,
                AutoMode::On { .. } => AutoMode::switched_on(),
            },
            restore: self.restore,
            levels: self
                .departed
                .iter()
                .map(|(id, &level)| (id.clone(), level))
                .chain(self.levels().map(|(id, level)| (id.clone(), level)))
                .collect(),
        }
    }

    /// Keeps all screens at one level while all of them are the target.
    fn sync(&mut self, level: Brightness) {
        if self.target == Target::AllScreens {
            for screen in &mut self.screens {
                screen.set(level);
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

    fn levels(dimmer: &Dimmer) -> Vec<u8> {
        dimmer.screens().iter().map(|s| s.level().percent()).collect()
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
    fn all_screens_start_in_sync_at_the_first_level() {
        let dimmer = Dimmer::new(vec![screen("a", 60), screen("b", 90)], Floor::HARDWARE, None).unwrap();
        assert_eq!(levels(&dimmer), [60, 60]);
        assert_eq!(dimmer.restore_level(), Brightness::constant(60));
    }

    #[test]
    fn a_selected_screen_changes_alone() {
        let mut dimmer = Dimmer::new(vec![screen("a", 60), screen("b", 60)], Floor::HARDWARE, None).unwrap();
        dimmer.select(Target::Screen(ScreenId::new("test", "b")));
        dimmer.set(Brightness::constant(30));
        assert_eq!(levels(&dimmer), [60, 30]);
        dimmer.select(Target::AllScreens);
        assert_eq!(levels(&dimmer), [30, 30]);
    }

    #[test]
    fn levels_never_go_below_the_floor() {
        let mut dimmer = Dimmer::new(vec![screen("a", 10)], Floor::SOFTWARE, None).unwrap();
        assert_eq!(levels(&dimmer), [20]);
        dimmer.set(Brightness::OFF);
        assert_eq!(levels(&dimmer), [20]);
    }

    #[test]
    fn click_toggles_between_full_and_the_dimmed_level() {
        let mut dimmer = Dimmer::new(vec![screen("a", 35)], Floor::HARDWARE, None).unwrap();
        dimmer.toggle_full();
        assert_eq!(dimmer.level(), Brightness::FULL);
        dimmer.toggle_full();
        assert_eq!(dimmer.level(), Brightness::constant(35));
    }

    #[test]
    fn saved_state_is_restored_for_known_screens() {
        let mut first = Dimmer::new(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE, None).unwrap();
        first.select(Target::Screen(ScreenId::new("test", "a")));
        first.set(Brightness::constant(40));
        let saved = first.saved();

        let again = Dimmer::new(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE, Some(saved.clone())).unwrap();
        assert_eq!(again, first);

        let other = Dimmer::new(vec![screen("c", 70)], Floor::HARDWARE, Some(saved)).unwrap();
        assert_eq!(other.target(), &Target::AllScreens);
        assert_eq!(levels(&other), [70]);
    }

    fn ids(dimmer: &Dimmer) -> Vec<String> {
        dimmer.screens().iter().map(|s| s.id().to_string()).collect()
    }

    #[test]
    fn a_returning_screen_gets_its_last_level_back() {
        let mut dimmer = Dimmer::new(vec![screen("a", 60), screen("b", 60)], Floor::HARDWARE, None).unwrap();
        dimmer.select(Target::Screen(ScreenId::new("test", "b")));
        dimmer.set(Brightness::constant(30));
        dimmer.select(Target::Screen(ScreenId::new("test", "a")));

        dimmer.replace_screens(vec![screen("a", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(ids(&dimmer), ["test:a"]);
        assert_eq!(levels(&dimmer), [60], "a known screen keeps its level, not the one read");

        dimmer.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&dimmer), [60, 30]);
        assert_eq!(dimmer.target(), &Target::Screen(ScreenId::new("test", "a")));
    }

    #[test]
    fn a_new_screen_joins_the_level_of_all_screens() {
        let mut dimmer = Dimmer::new(vec![screen("a", 40)], Floor::HARDWARE, None).unwrap();
        dimmer.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&dimmer), [40, 40]);
    }

    #[test]
    fn losing_the_chosen_screen_controls_all_screens_again() {
        let mut dimmer = Dimmer::new(vec![screen("a", 70), screen("b", 70)], Floor::HARDWARE, None).unwrap();
        dimmer.select(Target::Screen(ScreenId::new("test", "b")));
        dimmer.set(Brightness::constant(20));
        dimmer.replace_screens(vec![screen("a", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(dimmer.target(), &Target::AllScreens);
        assert_eq!(levels(&dimmer), [70]);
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
        let mut dimmer = Dimmer::new(vec![screen("a", 70), screen("b", 70)], Floor::HARDWARE, None).unwrap();
        dimmer.select(Target::Screen(ScreenId::new("test", "b")));
        dimmer.set(Brightness::constant(20));
        dimmer.select(Target::Screen(ScreenId::new("test", "a")));
        dimmer.replace_screens(vec![screen("a", 100)], Floor::HARDWARE).unwrap();

        let restarted = Dimmer::new(vec![screen("a", 100)], Floor::HARDWARE, Some(dimmer.saved())).unwrap();
        let mut back = restarted.clone();
        back.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        back.select(Target::Screen(ScreenId::new("test", "b")));
        assert_eq!(back.level(), Brightness::constant(20));
    }

    #[test]
    fn a_new_screen_in_auto_mode_gets_the_scheduled_level() {
        let schedule = schedule();
        let mut dimmer = Dimmer::new(vec![screen("a", 70)], Floor::HARDWARE, None).unwrap();
        dimmer.toggle_auto(&schedule, at("19:00"));
        dimmer.replace_screens(vec![screen("a", 100), screen("b", 100)], Floor::HARDWARE).unwrap();
        assert_eq!(levels(&dimmer), [40, 40]);
        assert!(dimmer.is_auto());
    }

    #[test]
    fn auto_mode_applies_a_window_once_when_it_begins() {
        let schedule = schedule();
        let mut dimmer = Dimmer::new(vec![screen("a", 70), screen("b", 70)], Floor::HARDWARE, None).unwrap();
        dimmer.select(Target::Screen(ScreenId::new("test", "a")));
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
        dimmer.step("5".parse().unwrap(), Direction::Darker);
        assert!(!dimmer.is_auto());
        dimmer.follow(&schedule, at("19:00"));
        assert_eq!(levels(&dimmer), [95]);
    }
}
