//! Autostart at login through a systemd user unit.
//!
//! Enabling writes `waydimmer.service` into the user's systemd directory and
//! hooks it into `graphical-session.target`; disabling removes both again.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

const UNIT_NAME: &str = "waydimmer.service";

/// Whether waydimmer is started together with the graphical session.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Autostart {
    Enabled,
    Disabled,
}

impl Autostart {
    pub fn is_enabled(self) -> bool {
        self == Autostart::Enabled
    }

    pub fn toggled(self) -> Self {
        match self {
            Autostart::Enabled => Autostart::Disabled,
            Autostart::Disabled => Autostart::Enabled,
        }
    }
}

/// The program and options the unit starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchCommand {
    program: PathBuf,
    args: Vec<String>,
}

impl LaunchCommand {
    /// This process: the running binary with the options it was started with,
    /// so an autostarted instance behaves like the one the menu was used in.
    fn of_this_process() -> Result<Self> {
        let program = std::env::current_exe().context("cannot determine the path of the running binary")?;
        Ok(Self { program, args: std::env::args().skip(1).collect() })
    }

    /// Value of the unit's `ExecStart=` line.
    fn exec_start(&self) -> String {
        std::iter::once(self.program.to_string_lossy().into_owned())
            .chain(self.args.iter().cloned())
            .map(|word| quote(&word))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Quotes one word for `ExecStart=`: systemd splits on whitespace and expands
/// `%` specifiers and `$` variables, all of which must be taken literally.
fn quote(word: &str) -> String {
    let mut out = String::with_capacity(word.len() + 2);
    out.push('"');
    for c in word.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The systemd user unit that starts waydimmer at login.
pub struct AutostartUnit {
    file: PathBuf,
    launch: LaunchCommand,
}

impl AutostartUnit {
    /// Unit for the running binary, in `$XDG_CONFIG_HOME/systemd/user`
    /// (default `~/.config/systemd/user`).
    pub fn for_this_process() -> Result<Self> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .context("neither XDG_CONFIG_HOME nor HOME is set")?;
        Ok(Self {
            file: config.join("systemd").join("user").join(UNIT_NAME),
            launch: LaunchCommand::of_this_process()?,
        })
    }

    pub fn state(&self) -> Autostart {
        let enabled = Command::new("systemctl")
            .args(["--user", "--quiet", "is-enabled", UNIT_NAME])
            .status()
            .is_ok_and(|s| s.success());
        if enabled { Autostart::Enabled } else { Autostart::Disabled }
    }

    pub fn set(&self, target: Autostart) -> Result<()> {
        match target {
            Autostart::Enabled => self.enable(),
            Autostart::Disabled => self.disable(),
        }
    }

    fn enable(&self) -> Result<()> {
        write_file(&self.file, &self.contents())?;
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", UNIT_NAME])
    }

    fn disable(&self) -> Result<()> {
        systemctl(&["disable", UNIT_NAME])?;
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("cannot remove {}", self.file.display()));
            }
            _ => {}
        }
        systemctl(&["daemon-reload"])
    }

    /// The tray host may come up after us at login and a missing one makes
    /// waydimmer exit with an error, hence the restart on failure. "Quit" in
    /// the menu exits cleanly and is not restarted.
    fn contents(&self) -> String {
        format!(
            "[Unit]\n\
             Description=waydimmer – mouse wheel dims all displays\n\
             PartOf=graphical-session.target\n\
             After=graphical-session.target\n\
             \n\
             [Service]\n\
             ExecStart={}\n\
             Restart=on-failure\n\
             RestartSec=2\n\
             \n\
             [Install]\n\
             WantedBy=graphical-session.target\n",
            self.launch.exec_start()
        )
    }
}

fn write_file(path: &Path, contents: &str) -> Result<()> {
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, contents))
        .with_context(|| format!("cannot write {}", path.display()))
}

fn systemctl(args: &[&str]) -> Result<()> {
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .context("cannot run systemctl")?;
    if !out.status.success() {
        bail!("systemctl --user {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_start_takes_every_word_literally() {
        let launch = LaunchCommand {
            program: PathBuf::from("/home/a b/bin/waydimmer"),
            args: vec!["--step".into(), "10".into(), "100%".into(), "$HOME".into(), r#"a"\b"#.into()],
        };
        assert_eq!(
            launch.exec_start(),
            r#""/home/a b/bin/waydimmer" "--step" "10" "100%%" "$$HOME" "a\"\\b""#
        );
    }

    #[test]
    fn toggling_flips_the_state() {
        assert_eq!(Autostart::Enabled.toggled(), Autostart::Disabled);
        assert_eq!(Autostart::Disabled.toggled(), Autostart::Enabled);
    }
}
