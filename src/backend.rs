//! Brightness backends.
//!
//! * [`Ddc`]        – hardware brightness of external monitors via DDC/CI (I²C, VCP 0x10)
//! * [`Backlight`]  – internal panels (`/sys/class/backlight`), written through
//!   systemd-logind's D-Bus API so no root is required
//! * [`Hyprsunset`] – software dimming through hyprsunset's gamma IPC (all outputs)

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use ddc_hi::Ddc as _;

use crate::i18n::Lang;

/// VCP feature code for luminance/brightness.
const VCP_BRIGHTNESS: u8 = 0x10;

pub trait Backend: Send {
    /// Human readable description (shown in tooltip/menu).
    fn label(&self, lang: Lang) -> String;
    /// True for software dimming (gamma), which needs a safety minimum.
    fn is_software(&self) -> bool {
        false
    }
    /// Current brightness in percent, if it can be read.
    fn get(&mut self) -> Option<u8>;
    /// Set brightness in percent (0..=100).
    fn set(&mut self, percent: u8) -> Result<()>;
}

fn scale(percent: u8, max: u32) -> u32 {
    (u32::from(percent.min(100)) * max + 50) / 100
}

fn unscale(value: u32, max: u32) -> u8 {
    if max == 0 {
        return 100;
    }
    ((value.min(max) * 100 + max / 2) / max) as u8
}

// ---------------------------------------------------------------------------
// DDC/CI
// ---------------------------------------------------------------------------

pub struct Ddc {
    display: ddc_hi::Display,
    name: String,
    max: u16,
}

impl Ddc {
    /// Probe all I²C buses for monitors that answer the brightness VCP code.
    pub fn detect() -> Vec<Self> {
        ddc_hi::Display::enumerate()
            .into_iter()
            .filter_map(|mut display| {
                let name = display
                    .info
                    .model_name
                    .clone()
                    .unwrap_or_else(|| format!("i2c {}", display.info.id));
                match display.handle.get_vcp_feature(VCP_BRIGHTNESS) {
                    Ok(v) if v.maximum() > 0 => {
                        log::info!("DDC: {name} (brightness {}/{})", v.value(), v.maximum());
                        Some(Ddc { display, name, max: v.maximum() })
                    }
                    Ok(_) => {
                        log::warn!("DDC: {name} reports maximum 0, ignored");
                        None
                    }
                    Err(e) => {
                        log::warn!("DDC: {name} does not respond: {e}");
                        None
                    }
                }
            })
            .collect()
    }
}

impl Backend for Ddc {
    fn label(&self, _lang: Lang) -> String {
        format!("DDC/CI: {}", self.name)
    }

    fn get(&mut self) -> Option<u8> {
        let v = self.display.handle.get_vcp_feature(VCP_BRIGHTNESS).ok()?;
        Some(unscale(v.value().into(), v.maximum().into()))
    }

    fn set(&mut self, percent: u8) -> Result<()> {
        let value = scale(percent, self.max.into()) as u16;
        // Monitors occasionally NAK a write when hammered; retry once.
        let mut res = self.display.handle.set_vcp_feature(VCP_BRIGHTNESS, value);
        if res.is_err() {
            std::thread::sleep(Duration::from_millis(50));
            res = self.display.handle.set_vcp_feature(VCP_BRIGHTNESS, value);
        }
        res.map_err(|e| anyhow!("DDC {}: {e}", self.name))
    }
}

// ---------------------------------------------------------------------------
// Backlight (logind)
// ---------------------------------------------------------------------------

#[zbus::proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1/session/auto"
)]
trait LogindSession {
    fn set_brightness(&self, subsystem: &str, name: &str, brightness: u32) -> zbus::Result<()>;
}

pub struct Backlight {
    name: String,
    path: PathBuf,
    max: u32,
    proxy: LogindSessionProxyBlocking<'static>,
}

impl Backlight {
    pub fn detect() -> Vec<Self> {
        let Ok(entries) = std::fs::read_dir("/sys/class/backlight") else {
            return Vec::new();
        };
        let conn = match zbus::blocking::Connection::system() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("Backlight: cannot connect to the system bus: {e}");
                return Vec::new();
            }
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let max = read_u32(&path.join("max_brightness")).ok().filter(|m| *m > 0)?;
                let proxy = LogindSessionProxyBlocking::new(&conn).ok()?;
                log::info!("Backlight: {name} (max {max})");
                Some(Backlight { name, path, max, proxy })
            })
            .collect()
    }
}

fn read_u32(path: &Path) -> Result<u32> {
    let s = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    Ok(s.trim().parse()?)
}

impl Backend for Backlight {
    fn label(&self, _lang: Lang) -> String {
        format!("Backlight: {}", self.name)
    }

    fn get(&mut self) -> Option<u8> {
        read_u32(&self.path.join("brightness")).ok().map(|v| unscale(v, self.max))
    }

    fn set(&mut self, percent: u8) -> Result<()> {
        // Never switch the panel completely off.
        let value = scale(percent, self.max).max(1);
        self.proxy
            .set_brightness("backlight", &self.name, value)
            .with_context(|| format!("logind SetBrightness({})", self.name))
    }
}

// ---------------------------------------------------------------------------
// hyprsunset gamma
// ---------------------------------------------------------------------------

pub struct Hyprsunset {
    socket: PathBuf,
}

impl Hyprsunset {
    pub fn detect() -> Option<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
        let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        let socket = PathBuf::from(runtime).join("hypr").join(sig).join(".hyprsunset.sock");
        let mut backend = Hyprsunset { socket };
        match backend.request("gamma") {
            Ok(_) => {
                log::info!("hyprsunset: {}", backend.socket.display());
                Some(backend)
            }
            Err(e) => {
                log::warn!("hyprsunset not reachable ({e}) – is `hyprsunset` running?");
                None
            }
        }
    }

    fn request(&mut self, cmd: &str) -> Result<String> {
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        stream.set_write_timeout(Some(Duration::from_secs(1)))?;
        stream.write_all(cmd.as_bytes())?;
        // hyprsunset answers with one short message but keeps the socket
        // open, so read a single chunk instead of waiting for EOF.
        let mut buf = [0u8; 512];
        let n = stream.read(&mut buf)?;
        Ok(String::from_utf8_lossy(&buf[..n]).trim().to_owned())
    }
}

impl Backend for Hyprsunset {
    fn label(&self, lang: Lang) -> String {
        match lang {
            Lang::En => "Gamma: hyprsunset (all outputs)",
            Lang::De => "Gamma: hyprsunset (alle Ausgänge)",
        }
        .into()
    }

    fn is_software(&self) -> bool {
        true
    }

    fn get(&mut self) -> Option<u8> {
        let reply = self.request("gamma").ok()?;
        reply.parse::<f32>().ok().map(|g| g.clamp(0.0, 100.0).round() as u8)
    }

    fn set(&mut self, percent: u8) -> Result<()> {
        let reply = self.request(&format!("gamma {}", percent.min(100)))?;
        if reply.eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            bail!("hyprsunset: {reply}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_roundtrips() {
        for max in [1u32, 100, 255, 937, 96000] {
            for p in 0..=100u8 {
                let v = scale(p, max);
                assert!(v <= max);
                if max >= 100 {
                    assert_eq!(unscale(v, max), p, "max={max} p={p}");
                }
            }
        }
    }
}
