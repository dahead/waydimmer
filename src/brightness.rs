//! Brightness levels, the steps between them and the lowest level allowed.

use std::fmt;
use std::str::FromStr;

/// A brightness level in percent of a screen's range (0..=100).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Brightness(u8);

/// A percentage outside the range a value accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutOfRange {
    what: &'static str,
    value: String,
    min: u8,
    max: u8,
}

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} must be a whole number from {} to {}, got `{}`", self.what, self.min, self.max, self.value)
    }
}

impl std::error::Error for OutOfRange {}

impl Brightness {
    const MAX_PERCENT: u8 = 100;
    pub const FULL: Self = Self(Self::MAX_PERCENT);
    pub const OFF: Self = Self(0);

    pub fn new(percent: u8) -> Result<Self, OutOfRange> {
        if percent <= Self::MAX_PERCENT {
            Ok(Self(percent))
        } else {
            Err(OutOfRange { what: "brightness", value: percent.to_string(), min: 0, max: Self::MAX_PERCENT })
        }
    }

    /// For constants in the source: a value outside 0..=100 fails the build.
    pub const fn constant(percent: u8) -> Self {
        assert!(percent <= Self::MAX_PERCENT, "brightness above 100 %");
        Self(percent)
    }

    /// Any whole number, clamped into 0..=100.
    pub fn saturating(percent: i32) -> Self {
        Self(percent.clamp(0, Self::MAX_PERCENT.into()) as u8)
    }

    pub fn percent(self) -> u8 {
        self.0
    }

    /// The device value for this level on a device whose range is `0..=max`.
    pub fn to_raw(self, max: u32) -> u32 {
        (u32::from(self.0) * max + 50) / 100
    }

    /// The level a device value stands for on a device whose range is `0..=max`.
    /// A device without a range counts as fully bright.
    pub fn from_raw(value: u32, max: u32) -> Self {
        if max == 0 {
            return Self::FULL;
        }
        Self(((value.min(max) * 100 + max / 2) / max) as u8)
    }

    /// One step brighter or darker, clamped into 0..=100.
    pub fn stepped(self, step: Step, direction: Direction) -> Self {
        let delta = i32::from(step.0);
        Self::saturating(i32::from(self.0) + direction.sign() * delta)
    }
}

impl fmt::Display for Brightness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} %", self.0)
    }
}

impl FromStr for Brightness {
    type Err = OutOfRange;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || OutOfRange { what: "brightness", value: s.into(), min: 0, max: Self::MAX_PERCENT };
        s.trim().parse::<u8>().map_err(|_| err()).and_then(|p| Self::new(p).map_err(|_| err()))
    }
}

/// How far one wheel notch changes the brightness.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Step(u8);

impl Step {
    const MIN: u8 = 1;
    const MAX: u8 = 50;
}

impl FromStr for Step {
    type Err = OutOfRange;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.trim()
            .parse::<u8>()
            .ok()
            .filter(|p| (Self::MIN..=Self::MAX).contains(p))
            .map(Self)
            .ok_or_else(|| OutOfRange { what: "step", value: s.into(), min: Self::MIN, max: Self::MAX })
    }
}

/// Which way a change goes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Direction {
    Brighter,
    Darker,
}

impl Direction {
    fn sign(self) -> i32 {
        match self {
            Direction::Brighter => 1,
            Direction::Darker => -1,
        }
    }
}

/// The lowest brightness the tray lets a screen go down to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Floor(Brightness);

impl Floor {
    /// Hardware dimming keeps the backlight on even at 0 %.
    pub const HARDWARE: Self = Self(Brightness::OFF);
    /// Gamma dimming at 0 % turns the picture black, leaving no way to see the tray.
    pub const SOFTWARE: Self = Self(Brightness::constant(20));

    /// `level`, raised to the floor if it lies below.
    pub fn lift(self, level: Brightness) -> Brightness {
        level.max(self.0)
    }
}

impl FromStr for Floor {
    type Err = OutOfRange;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse().map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_values_roundtrip() {
        for max in [1u32, 100, 255, 937, 96000] {
            for p in 0..=100u8 {
                let b = Brightness::new(p).unwrap();
                let raw = b.to_raw(max);
                assert!(raw <= max);
                if max >= 100 {
                    assert_eq!(Brightness::from_raw(raw, max), b, "max={max} p={p}");
                }
            }
        }
    }

    #[test]
    fn steps_stay_in_range() {
        let step: Step = "10".parse().unwrap();
        assert_eq!(Brightness::constant(95).stepped(step, Direction::Brighter), Brightness::FULL);
        assert_eq!(Brightness::constant(5).stepped(step, Direction::Darker), Brightness::OFF);
        assert_eq!(Brightness::constant(50).stepped(step, Direction::Darker), Brightness::constant(40));
    }

    #[test]
    fn parsing_rejects_out_of_range_values() {
        assert!("101".parse::<Brightness>().is_err());
        assert!("0".parse::<Step>().is_err());
        assert!("51".parse::<Step>().is_err());
        assert_eq!("25".parse::<Brightness>(), Ok(Brightness::constant(25)));
    }

    #[test]
    fn floor_lifts_only_lower_levels() {
        assert_eq!(Floor::SOFTWARE.lift(Brightness::OFF), Brightness::constant(20));
        assert_eq!(Floor::SOFTWARE.lift(Brightness::FULL), Brightness::FULL);
    }
}
