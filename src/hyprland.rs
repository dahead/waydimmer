//! The Hyprland session this process runs in, where its sockets are, and
//! where its monitors sit on the desktop.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::screen::Connector;

/// How long a request to Hyprland may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(1);

/// Where a monitor sits on the desktop. Orders left to right, then top to
/// bottom.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    x: i32,
    y: i32,
}

/// Where a screen comes in the list of screens.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Placement {
    /// On a monitor at this position.
    At(Position),
    /// Somewhere Hyprland does not say, after all placed screens.
    Unknown,
}

/// The monitors as Hyprland's `j/monitors` request reports them.
#[derive(Deserialize)]
struct Monitor {
    name: String,
    x: i32,
    y: i32,
}

/// The positions of the monitors by connector.
#[derive(Default)]
pub struct MonitorLayout(HashMap<Connector, Position>);

impl MonitorLayout {
    /// The layout of the running Hyprland session; empty outside Hyprland or
    /// if it does not answer.
    pub fn current() -> Self {
        let Some(hyprland) = Hyprland::locate() else { return Self::default() };
        hyprland.layout().unwrap_or_else(|e| {
            log::warn!("monitor positions unknown, screens keep the order they were found in: {e:#}");
            Self::default()
        })
    }

    fn parse(json: &str) -> Result<Self> {
        let monitors: Vec<Monitor> = serde_json::from_str(json)?;
        Ok(Self(monitors.into_iter().map(|m| (Connector::new(&m.name), Position { x: m.x, y: m.y })).collect()))
    }

    /// Where a screen on `connector` comes in the list.
    pub fn placement(&self, connector: Option<&Connector>) -> Placement {
        connector.and_then(|c| self.0.get(c)).map_or(Placement::Unknown, |&p| Placement::At(p))
    }
}

pub struct Hyprland {
    /// `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE`
    dir: PathBuf,
}

impl Hyprland {
    /// The session named by the environment; `None` outside Hyprland.
    pub fn locate() -> Option<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
        let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        Some(Self { dir: PathBuf::from(runtime).join("hypr").join(sig) })
    }

    /// The socket that streams events, one `NAME>>DATA` line each.
    pub fn event_socket(&self) -> PathBuf {
        self.dir.join(".socket2.sock")
    }

    /// The socket that answers requests such as `j/monitors`.
    fn request_socket(&self) -> PathBuf {
        self.dir.join(".socket.sock")
    }

    fn layout(&self) -> Result<MonitorLayout> {
        let socket = self.request_socket();
        let mut stream = UnixStream::connect(&socket).with_context(|| socket.display().to_string())?;
        stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
        stream.set_write_timeout(Some(REQUEST_TIMEOUT))?;
        stream.write_all(b"j/monitors")?;
        let mut reply = String::new();
        stream.read_to_string(&mut reply)?;
        MonitorLayout::parse(&reply).context("unexpected answer to j/monitors")
    }

    /// The socket hyprsunset listens on while it runs in this session.
    pub fn hyprsunset_socket(&self) -> PathBuf {
        self.dir.join(".hyprsunset.sock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_are_placed_left_to_right_and_unknown_ones_last() {
        let layout = MonitorLayout::parse(
            r#"[{"id": 1, "name": "DP-1", "x": 2560, "y": 0, "width": 2560},
                {"id": 0, "name": "HDMI-A-1", "x": 0, "y": 0, "width": 2560}]"#,
        )
        .unwrap();
        let right = layout.placement(Some(&Connector::new("DP-1")));
        let left = layout.placement(Some(&Connector::new("HDMI-A-1")));
        let elsewhere = layout.placement(Some(&Connector::new("eDP-1")));
        assert!(left < right);
        assert!(right < elsewhere);
        assert_eq!(layout.placement(None), Placement::Unknown);
    }
}
