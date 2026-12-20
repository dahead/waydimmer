//! Hyprland's event socket, which tells when a monitor is plugged in,
//! switched on, unplugged or switched off.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::worker::Job;

/// When to look for screens after the last monitor event. A monitor that has
/// just been switched on may need a few seconds before it answers DDC/CI, so
/// the search is repeated; one that finds nothing new changes nothing.
const RESCAN_DELAYS: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(8), Duration::from_secs(20)];

/// One line of Hyprland's event stream, `NAME>>DATA`.
#[derive(Debug, PartialEq, Eq)]
enum Event {
    /// A monitor was added or removed.
    MonitorsChanged,
    /// Anything else (workspaces, windows, …).
    Unrelated,
}

impl Event {
    fn parse(line: &str) -> Self {
        let name = line.split_once(">>").map_or(line, |(name, _)| name);
        match name {
            "monitoradded" | "monitoraddedv2" | "monitorremoved" | "monitorremovedv2" => Event::MonitorsChanged,
            _ => Event::Unrelated,
        }
    }
}

/// The times at which the screens are to be searched for next.
#[derive(Default)]
struct RescanTimes(VecDeque<Instant>);

impl RescanTimes {
    /// Starts the series of searches over, counted from `now`.
    fn restart(&mut self, now: Instant) {
        self.0 = RESCAN_DELAYS.iter().map(|&d| now + d).collect();
    }

    /// How long to wait for events before the next search is due; `None`
    /// if none is planned.
    fn wait(&self, now: Instant) -> Option<Duration> {
        self.0.front().map(|&due| due.saturating_duration_since(now).max(Duration::from_millis(1)))
    }

    /// Takes out every search that is due, true if there was one.
    fn take_due(&mut self, now: Instant) -> bool {
        let before = self.0.len();
        self.0.retain(|&due| due > now);
        self.0.len() < before
    }
}

/// Hyprland's event socket of the running session.
pub struct MonitorWatch {
    socket: PathBuf,
}

impl MonitorWatch {
    /// The socket of the Hyprland session this process runs in; `None`
    /// outside Hyprland.
    pub fn locate() -> Option<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
        let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        Some(Self { socket: PathBuf::from(runtime).join("hypr").join(sig).join(".socket2.sock") })
    }

    /// Asks the worker to look for screens after monitors came or went,
    /// until Hyprland or the worker is gone.
    pub fn run(self, jobs: &Sender<Job>) {
        let stream = match UnixStream::connect(&self.socket) {
            Ok(stream) => stream,
            Err(e) => {
                log::warn!("cannot watch monitors via {}: {e}", self.socket.display());
                return;
            }
        };
        log::info!("watching monitors via {}", self.socket.display());
        let mut reader = BufReader::new(&stream);
        let mut times = RescanTimes::default();
        // A line that a timeout cut short is completed by the next read.
        let mut line = String::new();
        loop {
            if let Err(e) = stream.set_read_timeout(times.wait(Instant::now())) {
                log::warn!("monitor watch: {e}");
                return;
            }
            match reader.read_line(&mut line) {
                Ok(0) => {
                    log::info!("Hyprland closed its event socket, no longer watching monitors");
                    return;
                }
                Ok(_) => {
                    if Event::parse(line.trim_end()) == Event::MonitorsChanged {
                        log::info!("monitor event: {}", line.trim_end());
                        times.restart(Instant::now());
                    }
                    line.clear();
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(e) => {
                    log::warn!("monitor watch: {e}");
                    return;
                }
            }
            if times.take_due(Instant::now()) && jobs.send(Job::Rescan).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_events_are_told_apart_from_others() {
        assert_eq!(Event::parse("monitoradded>>DP-1"), Event::MonitorsChanged);
        assert_eq!(Event::parse("monitorremovedv2>>1,DP-1,LG 27GL850"), Event::MonitorsChanged);
        assert_eq!(Event::parse("workspace>>2"), Event::Unrelated);
        assert_eq!(Event::parse("focusedmon>>DP-1,2"), Event::Unrelated);
    }

    #[test]
    fn searches_follow_the_last_event_and_come_due_in_turn() {
        let start = Instant::now();
        let mut times = RescanTimes::default();
        assert_eq!(times.wait(start), None);

        times.restart(start);
        assert_eq!(times.wait(start), Some(RESCAN_DELAYS[0]));
        assert!(!times.take_due(start));
        assert!(times.take_due(start + RESCAN_DELAYS[0]));
        assert!(!times.take_due(start + RESCAN_DELAYS[0]));

        let later = start + Duration::from_secs(1);
        times.restart(later);
        assert_eq!(times.wait(later), Some(RESCAN_DELAYS[0]));
        assert!(times.take_due(later + RESCAN_DELAYS[2]));
        assert_eq!(times.wait(later + RESCAN_DELAYS[2]), None);
    }
}
