//! Brightness backends.
//!
//! * [`Ddc`]        – hardware brightness of external monitors via DDC/CI (I²C, VCP 0x10)
//! * [`Backlight`]  – internal panels (`/sys/class/backlight`), written through
//!   systemd-logind's D-Bus API so no root is required
//! * [`Hyprsunset`] – software dimming through hyprsunset's gamma IPC (all outputs)

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use ddc_hi::Ddc as _;

use crate::brightness::{Brightness, Floor};
use crate::hyprland::{Hyprland, MonitorLayout};
use crate::i18n::Lang;
use crate::screen::{Caption, Connector, Screen, ScreenId};

/// VCP feature code for luminance/brightness.
const VCP_BRIGHTNESS: u8 = 0x10;

pub trait Backend: Send {
    /// Identity of the screen this backend dims, stable across restarts.
    fn id(&self) -> ScreenId;
    /// Human readable description (shown in tooltip/menu).
    fn label(&self, lang: Lang) -> String;
    /// The connector of the monitor this backend dims, if it is known.
    fn connector(&self) -> Option<&Connector> {
        None
    }
    /// True for software dimming (gamma), which needs a safety minimum.
    fn is_software(&self) -> bool {
        false
    }
    /// Current brightness, if it can be read.
    fn get(&mut self) -> Option<Brightness>;
    fn set(&mut self, level: Brightness) -> Result<()>;
}

/// The screens' backends, and the level each was last set to or read at.
pub struct Outputs {
    backends: Vec<Box<dyn Backend>>,
    applied: HashMap<ScreenId, Brightness>,
}

impl Outputs {
    /// The backends in the order their screens are numbered: left to right
    /// as the monitors sit in `layout`, the ones it does not place last.
    pub fn new(mut backends: Vec<Box<dyn Backend>>, layout: &MonitorLayout) -> Self {
        backends.sort_by_key(|b| layout.placement(b.connector()));
        Self { backends, applied: HashMap::new() }
    }

    /// The floor chosen on the command line, if any; otherwise one that suits
    /// these screens: gamma dimming alone needs one that keeps the picture visible.
    pub fn floor(&self, chosen: Option<Floor>) -> Floor {
        chosen.unwrap_or_else(|| {
            if self.backends.iter().all(|b| b.is_software()) { Floor::SOFTWARE } else { Floor::HARDWARE }
        })
    }

    pub fn is_empty(&self) -> bool {
        self.backends.is_empty()
    }

    /// True if both dim the same screens, in any order.
    pub fn has_same_screens(&self, other: &Outputs) -> bool {
        let ids = |o: &Outputs| {
            let mut ids: Vec<ScreenId> = o.backends.iter().map(|b| b.id()).collect();
            ids.sort();
            ids
        };
        ids(self) == ids(other)
    }

    /// Every screen at its current level; one that cannot be read counts as
    /// fully bright.
    pub fn screens(&mut self) -> Vec<Screen> {
        self.backends
            .iter_mut()
            .map(|b| {
                let id = b.id();
                let read = b.get();
                if let Some(level) = read {
                    self.applied.insert(id.clone(), level);
                }
                Screen::new(id, Caption::new(|lang| b.label(lang)), read.unwrap_or(Brightness::FULL))
            })
            .collect()
    }

    /// Sets each screen whose level differs from the one it has.
    pub fn apply<'a>(&mut self, levels: impl Iterator<Item = (&'a ScreenId, Brightness)>) {
        let wanted: HashMap<&ScreenId, Brightness> = levels.collect();
        for backend in &mut self.backends {
            let id = backend.id();
            let Some(&level) = wanted.get(&id) else { continue };
            if self.applied.get(&id) == Some(&level) {
                continue;
            }
            match backend.set(level) {
                Ok(()) => {
                    log::debug!("{id}: {level}");
                    self.applied.insert(id, level);
                }
                Err(e) => {
                    log::warn!("{e:#}");
                    self.applied.remove(&id);
                }
            }
        }
    }
}

/// A kind of brightness backend, as named on the command line.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Kind {
    /// Hardware (DDC/CI + backlight), otherwise hyprsunset gamma
    Auto,
    /// External monitors via DDC/CI (needs access to /dev/i2c-*)
    Ddc,
    /// Internal panels via /sys/class/backlight + logind
    Backlight,
    /// Software dimming via hyprsunset (all outputs)
    Gamma,
}

/// The kinds of backend chosen on the command line.
pub struct BackendChoice(Vec<Kind>);

impl BackendChoice {
    pub fn new(kinds: Vec<Kind>) -> Self {
        Self(kinds)
    }

    fn wants(&self, kind: Kind) -> bool {
        self.0.contains(&Kind::Auto) || self.0.contains(&kind)
    }

    /// The backends of the chosen kinds that answer now. `Auto` falls back to
    /// gamma only when no hardware backend answers.
    pub fn detect(&self) -> Vec<Box<dyn Backend>> {
        let mut out: Vec<Box<dyn Backend>> = Vec::new();
        if self.wants(Kind::Backlight) {
            out.extend(Backlight::detect().into_iter().map(|b| Box::new(b) as _));
        }
        if self.wants(Kind::Ddc) {
            let ddc = Ddc::detect();
            if ddc.is_empty() {
                log::info!("DDC/CI: no monitors found (member of group `i2c`? module `i2c-dev` loaded?)");
            }
            out.extend(ddc.into_iter().map(|b| Box::new(b) as _));
        }
        let gamma = self.0.contains(&Kind::Gamma) || (self.0.contains(&Kind::Auto) && out.is_empty());
        if gamma && let Some(h) = Hyprsunset::detect() {
            out.push(Box::new(h));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// DDC/CI
// ---------------------------------------------------------------------------

pub struct Ddc {
    id: ScreenId,
    connector: Option<Connector>,
    display: ddc_hi::Display,
    name: String,
    max: u16,
}

impl Ddc {
    const METHOD: &str = "ddc";
    /// Where the kernel lists the connectors of all graphics cards.
    const DRM_CLASS: &str = "/sys/class/drm";

    /// The connector whose I²C bus has the device number `rdev` (the id
    /// ddc-hi gives a display found on `/dev/i2c-*`). A connector names its
    /// DDC bus in its `ddc` link, and DisplayPort connectors also hold their
    /// AUX channel's bus as an `i2c-*` directory.
    fn connector_of(rdev: &str) -> Option<Connector> {
        use std::os::unix::fs::MetadataExt;
        let rdev: u64 = rdev.parse().ok()?;
        let is_the_bus = |bus: &std::ffi::OsStr| {
            std::fs::metadata(Path::new("/dev").join(bus)).is_ok_and(|m| m.rdev() == rdev)
        };
        std::fs::read_dir(Self::DRM_CLASS).ok()?.flatten().find_map(|entry| {
            let dir = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            // `card1-DP-1`; the card itself (`card1`) has no connector part.
            let (_, connector) = name.split_once('-')?;
            let ddc = std::fs::read_link(dir.join("ddc")).ok();
            let aux = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.file_name());
            let mut buses = ddc.iter().filter_map(|link| link.file_name().map(ToOwned::to_owned)).chain(aux);
            buses.any(|bus| bus.to_string_lossy().starts_with("i2c-") && is_the_bus(&bus)).then(|| Connector::new(connector))
        })
    }

    /// Manufacturer, model and serial number identify a monitor wherever it
    /// is plugged in. Without a serial number, two equal monitors can only be
    /// told apart by their bus, which may change when cables are moved.
    fn identify(info: &ddc_hi::DisplayInfo) -> ScreenId {
        let serial = info.serial_number.clone().or(info.serial.filter(|s| *s != 0).map(|s| s.to_string()));
        let model = info.model_name.clone().or(info.model_id.map(|m| m.to_string()));
        let name = match serial {
            Some(serial) => {
                let parts = [info.manufacturer_id.clone(), model, Some(serial)];
                parts.into_iter().flatten().collect::<Vec<_>>().join("-")
            }
            None => info.id.clone(),
        };
        ScreenId::new(Self::METHOD, &name)
    }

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
                        let connector = Self::connector_of(&display.info.id);
                        let on = connector.as_ref().map_or_else(|| "unknown connector".into(), |c| c.to_string());
                        log::info!("DDC: {name} on {on} (brightness {}/{})", v.value(), v.maximum());
                        let id = Self::identify(&display.info);
                        Some(Ddc { id, connector, display, name, max: v.maximum() })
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
    fn id(&self) -> ScreenId {
        self.id.clone()
    }

    fn connector(&self) -> Option<&Connector> {
        self.connector.as_ref()
    }

    fn label(&self, _lang: Lang) -> String {
        format!("DDC/CI: {}", self.name)
    }

    fn get(&mut self) -> Option<Brightness> {
        let v = self.display.handle.get_vcp_feature(VCP_BRIGHTNESS).ok()?;
        Some(Brightness::from_raw(v.value().into(), v.maximum().into()))
    }

    fn set(&mut self, level: Brightness) -> Result<()> {
        let value = level.to_raw(self.max.into()) as u16;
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
    const METHOD: &str = "backlight";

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
    fn id(&self) -> ScreenId {
        ScreenId::new(Self::METHOD, &self.name)
    }

    fn label(&self, _lang: Lang) -> String {
        format!("Backlight: {}", self.name)
    }

    fn get(&mut self) -> Option<Brightness> {
        read_u32(&self.path.join("brightness")).ok().map(|v| Brightness::from_raw(v, self.max))
    }

    fn set(&mut self, level: Brightness) -> Result<()> {
        // Never switch the panel completely off.
        let value = level.to_raw(self.max).max(1);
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
    const METHOD: &str = "gamma";

    pub fn detect() -> Option<Self> {
        let mut backend = Hyprsunset { socket: Hyprland::locate()?.hyprsunset_socket() };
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
    fn id(&self) -> ScreenId {
        ScreenId::new(Self::METHOD, "hyprsunset")
    }

    fn label(&self, lang: Lang) -> String {
        match lang {
            Lang::En => "Gamma (all outputs)",
            Lang::De => "Gamma (alle Ausgänge)",
        }
        .into()
    }

    fn is_software(&self) -> bool {
        true
    }

    fn get(&mut self) -> Option<Brightness> {
        let reply = self.request("gamma").ok()?;
        // hyprsunset's gamma is a percentage too, possibly with decimals.
        reply.parse::<f32>().ok().map(|g| Brightness::saturating(g.round() as i32))
    }

    fn set(&mut self, level: Brightness) -> Result<()> {
        let reply = self.request(&format!("gamma {}", level.percent()))?;
        if reply.eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            bail!("hyprsunset: {reply}")
        }
    }
}
