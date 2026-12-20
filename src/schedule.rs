//! Auto mode: a daily schedule of time windows, each with the brightness
//! that applies while it lasts.

use std::fmt;
use std::str::FromStr;

use crate::brightness::Brightness;

/// A wall-clock time with minute precision, in local time.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimeOfDay {
    minute_of_day: u16,
}

impl TimeOfDay {
    const MINUTES_PER_HOUR: u16 = 60;
    const HOURS_PER_DAY: u16 = 24;
    const MINUTES_PER_DAY: u16 = Self::MINUTES_PER_HOUR * Self::HOURS_PER_DAY;

    pub fn new(hour: u16, minute: u16) -> Result<Self, ScheduleError> {
        if hour < Self::HOURS_PER_DAY && minute < Self::MINUTES_PER_HOUR {
            Ok(Self { minute_of_day: hour * Self::MINUTES_PER_HOUR + minute })
        } else {
            Err(ScheduleError::BadTime(format!("{hour:02}:{minute:02}")))
        }
    }

    /// The current local time.
    pub fn now() -> Self {
        let time = jiff::ZonedDateTime::now().time();
        Self::new(time.hour() as u16, time.minute() as u16).expect("the clock reports a valid time of day")
    }

    /// Every minute of a day, from 00:00 to 23:59.
    fn whole_day() -> impl Iterator<Item = Self> {
        (0..Self::MINUTES_PER_DAY).map(|minute_of_day| Self { minute_of_day })
    }
}

impl FromStr for TimeOfDay {
    type Err = ScheduleError;

    /// `HH:MM` (24 hours), e.g. `7:30` or `18:00`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ScheduleError::BadTime(s.into());
        let (hour, minute) = s.trim().split_once(':').ok_or_else(bad)?;
        let hour = hour.parse().map_err(|_| bad())?;
        let minute = minute.parse().map_err(|_| bad())?;
        Self::new(hour, minute).map_err(|_| bad())
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (hour, minute) = (self.minute_of_day / Self::MINUTES_PER_HOUR, self.minute_of_day % Self::MINUTES_PER_HOUR);
        write!(f, "{hour:02}:{minute:02}")
    }
}

/// From `from` (inclusive) to `to` (exclusive) the screens get `brightness`.
/// A window whose end lies before its start runs across midnight.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TimeWindow {
    from: TimeOfDay,
    to: TimeOfDay,
    brightness: Brightness,
}

impl TimeWindow {
    pub fn new(from: TimeOfDay, to: TimeOfDay, brightness: Brightness) -> Result<Self, ScheduleError> {
        if from == to {
            return Err(ScheduleError::EmptyWindow(from));
        }
        Ok(Self { from, to, brightness })
    }

    pub fn brightness(self) -> Brightness {
        self.brightness
    }

    fn contains(self, time: TimeOfDay) -> bool {
        if self.from < self.to {
            self.from <= time && time < self.to
        } else {
            time >= self.from || time < self.to
        }
    }
}

impl fmt::Display for TimeWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}–{} → {}", self.from, self.to, self.brightness)
    }
}

/// The time windows of one day: at least one, none overlapping. Times
/// outside every window leave the brightness as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    windows: Vec<TimeWindow>,
}

impl Schedule {
    pub fn new(windows: Vec<TimeWindow>) -> Result<Self, ScheduleError> {
        if windows.is_empty() {
            return Err(ScheduleError::NoWindows);
        }
        for time in TimeOfDay::whole_day() {
            let mut hits = windows.iter().filter(|w| w.contains(time));
            if let (Some(first), Some(second)) = (hits.next(), hits.next()) {
                return Err(ScheduleError::Overlap(*first, *second));
            }
        }
        Ok(Self { windows })
    }

    /// The window in effect at `time`, if any.
    pub fn window_at(&self, time: TimeOfDay) -> Option<TimeWindow> {
        self.windows.iter().copied().find(|w| w.contains(time))
    }

    pub fn windows(&self) -> &[TimeWindow] {
        &self.windows
    }
}

/// Why a schedule from the settings file was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    BadTime(String),
    EmptyWindow(TimeOfDay),
    Overlap(TimeWindow, TimeWindow),
    NoWindows,
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScheduleError::BadTime(text) => write!(f, "`{text}` is not a time of day (expected HH:MM, 00:00–23:59)"),
            ScheduleError::EmptyWindow(at) => write!(f, "time window {at}–{at} has the same start and end"),
            ScheduleError::Overlap(a, b) => write!(f, "time windows {a} and {b} overlap"),
            ScheduleError::NoWindows => write!(f, "the schedule has no time windows"),
        }
    }
}

impl std::error::Error for ScheduleError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> TimeOfDay {
        text.parse().unwrap()
    }

    fn window(from: &str, to: &str, percent: u8) -> TimeWindow {
        TimeWindow::new(at(from), at(to), Brightness::constant(percent)).unwrap()
    }

    #[test]
    fn parses_and_prints_times() {
        assert_eq!(at("7:05").to_string(), "07:05");
        assert_eq!(at("23:59").to_string(), "23:59");
        for bad in ["24:00", "12:60", "12", "ab:cd", "-1:00"] {
            assert!(bad.parse::<TimeOfDay>().is_err(), "{bad}");
        }
    }

    #[test]
    fn windows_include_start_and_exclude_end() {
        let day = window("07:00", "18:00", 100);
        assert!(day.contains(at("07:00")));
        assert!(day.contains(at("17:59")));
        assert!(!day.contains(at("18:00")));
        assert!(!day.contains(at("06:59")));
    }

    #[test]
    fn windows_may_cross_midnight() {
        let night = window("22:00", "06:00", 30);
        assert!(night.contains(at("23:30")));
        assert!(night.contains(at("00:00")));
        assert!(night.contains(at("05:59")));
        assert!(!night.contains(at("06:00")));
        assert!(!night.contains(at("12:00")));
    }

    #[test]
    fn finds_the_window_in_effect() {
        let schedule = Schedule::new(vec![window("07:00", "18:00", 100), window("22:00", "06:00", 30)]).unwrap();
        assert_eq!(schedule.window_at(at("12:00")).map(TimeWindow::brightness), Some(Brightness::FULL));
        assert_eq!(schedule.window_at(at("02:00")).map(TimeWindow::brightness), Some(Brightness::constant(30)));
        assert_eq!(schedule.window_at(at("20:00")), None);
    }

    #[test]
    fn rejects_invalid_schedules() {
        assert_eq!(Schedule::new(vec![]), Err(ScheduleError::NoWindows));
        let (a, b) = (window("07:00", "18:00", 100), window("17:00", "08:00", 30));
        assert_eq!(Schedule::new(vec![a, b]), Err(ScheduleError::Overlap(a, b)));
        assert_eq!(TimeWindow::new(at("07:00"), at("07:00"), Brightness::FULL), Err(ScheduleError::EmptyWindow(at("07:00"))));
    }
}
