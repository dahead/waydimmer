//! On-screen notices through the desktop's notification daemon (mako, dunst,
//! swaync, …) over the session bus: `org.freedesktop.Notifications`.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::zvariant::Value;

use crate::dimmer::AutoModeEnded;
use crate::i18n::Lang;
use crate::tray::APP_NAME;

const DESTINATION: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Icon name the `.desktop` entry installs.
const APP_ICON: &str = env!("CARGO_PKG_NAME");

/// Replaces id that asks the daemon for a new notice instead.
const NO_NOTICE: u32 = 0;

/// How long a notice stays on screen.
const SHOWN_FOR: Duration = Duration::from_secs(4);

/// What the user is told on screen.
#[derive(Copy, Clone, Debug)]
pub enum Notice {
    /// A change by hand switched auto mode off.
    AutoModeEnded,
}

impl From<AutoModeEnded> for Notice {
    fn from(AutoModeEnded: AutoModeEnded) -> Self {
        Notice::AutoModeEnded
    }
}

impl Notice {
    fn summary(self, lang: Lang) -> &'static str {
        match self {
            Notice::AutoModeEnded => lang.auto_mode_off(),
        }
    }

    fn body(self, lang: Lang) -> &'static str {
        match self {
            Notice::AutoModeEnded => lang.auto_mode_off_hint(),
        }
    }
}

/// A notice in the user's language, ready to go on the bus.
struct Message {
    summary: &'static str,
    body: &'static str,
}

/// Shows notices on screen. The calls go out on a thread of their own: the
/// bus may take seconds to start a notification daemon, or time out without
/// one, and the tray must not wait for that.
pub struct Notifier {
    messages: Sender<Message>,
}

impl Notifier {
    pub fn start() -> Self {
        let (messages, rx) = mpsc::channel();
        std::thread::spawn(move || deliver(&rx));
        Self { messages }
    }

    pub fn tell(&self, notice: Notice, lang: Lang) {
        let message = Message { summary: notice.summary(lang), body: notice.body(lang) };
        let _ = self.messages.send(message);
    }
}

/// Sends every message to the notification daemon. Each one replaces the
/// one before, so repeated notices never pile up.
fn deliver(rx: &Receiver<Message>) {
    let connection = match Connection::session() {
        Ok(connection) => connection,
        Err(e) => {
            log::warn!("no session bus, notices are not shown: {e}");
            return;
        }
    };
    let mut shown: Option<u32> = None;
    let timeout = i32::try_from(SHOWN_FOR.as_millis()).unwrap_or(i32::MAX);
    for message in rx {
        let hints = HashMap::from([("transient", Value::from(true))]);
        let reply = connection.call_method(
            Some(DESTINATION),
            PATH,
            Some(DESTINATION),
            "Notify",
            &(APP_NAME, shown.unwrap_or(NO_NOTICE), APP_ICON, message.summary, message.body, Vec::<&str>::new(), hints, timeout),
        );
        match reply.and_then(|reply| reply.body().deserialize::<u32>()) {
            Ok(id) => shown = Some(id),
            Err(e) => log::warn!("cannot show notice: {e}"),
        }
    }
}
