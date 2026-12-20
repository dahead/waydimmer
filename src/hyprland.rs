//! The Hyprland session this process runs in, and where its sockets are.

use std::path::PathBuf;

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

    /// The socket hyprsunset listens on while it runs in this session.
    pub fn hyprsunset_socket(&self) -> PathBuf {
        self.dir.join(".hyprsunset.sock")
    }
}
