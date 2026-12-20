<div align="center">

# ☀️ waydimmer

**Screen brightness on your mouse wheel – right from the system tray.**

A lightweight tray icon for Wayland/Hyprland: scroll over the icon and
**all displays** get brighter or darker.

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust)
![Wayland](https://img.shields.io/badge/Wayland-Hyprland-58e1ff?logo=wayland)
![D-Bus](https://img.shields.io/badge/D--Bus-StatusNotifierItem-blue)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux)
![License](https://img.shields.io/badge/license-MIT-green)

<img src="assets/screenshot.png" alt="waydimmer in waybar at 100 %, 50 % and 20 %" width="420">

<sub>The icon in waybar at 100 %, 50 % and 20 % – the sun fills up with the brightness level.</sub>

</div>

---

## Features

- **Mouse wheel** over the icon: brighter/darker in configurable steps
- **All displays at once** – external monitors and laptop panels, kept in sync;
  or switch to manual mode for one numbered icon per screen, each with its own wheel and level
- **Auto mode** – a daily time schedule (from/to → brightness) in a settings file
- **Notices monitors coming and going** (Hyprland) – a monitor switched on later is dimmed too and gets its last level back
- **Remembers its state** – levels, sync or manual mode and auto mode are restored after a restart
- **Three backends**, detected automatically:
  - **DDC/CI** – real hardware brightness of external monitors (I²C, VCP `0x10`)
  - **Backlight** – internal panels via `systemd-logind` (no root required)
  - **Gamma** – software dimming via [`hyprsunset`](https://github.com/hyprwm/hyprsunset) when no hardware control is available
- **Dynamic icon** showing the current level, plus a tooltip
- **Context menu** with presets (100 / 75 / 50 / 25 % / minimum)
- **No lag when scrolling fast** – only the latest wheel position is written to the screen, values in between are skipped
- **English / German**, switchable in the tray menu
- **Autostart** at login, switched on and off in the tray menu (systemd user unit)
- **Single instance** – starting it again (e.g. from wofi/rofi) while it runs exits immediately
- A single binary, no GTK/Qt dependency – pure D-Bus ([`ksni`](https://crates.io/crates/ksni))

## Usage

| Action          | Effect                                         |
|-----------------|------------------------------------------------|
| Wheel ↑         | brighter (+5 %)                                |
| Wheel ↓         | darker (−5 %)                                  |
| Left click      | 100 % ↔ last dimmed level                      |
| Right click     | menu: presets, sync/manual, auto mode, autostart, language, quit |

In the menu, ● and ○ mark the entries of a group of which one is chosen
(level, sync/manual, language); ☑ and ☐ mark switches (auto mode, start at
login). The marks are part of the text, so bar CSS cannot hide them.

### Screens

With more than one screen the menu offers two modes:

- **Sync** (default): one icon. Wheel, click and presets set every screen to
  the same level.
- **Manual**: one icon per screen, with the screen's number in its lower
  right corner (the tooltip names the screen). Under Hyprland, screens are
  numbered left to right as the monitors sit on the desktop (then top to
  bottom); screens whose monitor cannot be told, such as laptop panels and
  gamma, come last. Each icon shows its own
  screen's level, and its wheel, click and presets change only that screen.
  The click on each icon returns to that screen's own dimmed level.

Switching from manual to sync brings all screens to the level of the screen
whose icon's menu was used. A tray icon looks the same on every bar, so with
one bar per monitor, each bar shows all the icons.

Under Hyprland, waydimmer notices when a monitor is plugged in, switched on,
unplugged or switched off, and looks for screens again 2, 8 and 20 seconds
later (a monitor that was just switched on can take a few seconds to answer
DDC/CI). A screen that returns gets the level it had when it went away; in
sync mode it joins the level of the others instead, and in auto mode it gets
the scheduled level. In manual mode, icons appear and disappear with their
screens. Some monitors
stay connected while switched off and send no event; restart waydimmer after
switching one of those on.

### Auto mode

Auto mode sets the brightness by time of day. Define the time windows in
`~/.config/waydimmer/config.toml` (or `$XDG_CONFIG_HOME/waydimmer/config.toml`):

```toml
[[schedule]]
from = "07:00"
to = "18:00"
brightness = 100

[[schedule]]
from = "18:00"
to = "22:00"
brightness = 60

[[schedule]]
from = "22:00"      # windows may cross midnight
to = "07:00"
brightness = 30
```

- Times are local, `HH:MM` in 24-hour format; `from` is included, `to` is not.
- Windows must not overlap. Times outside every window leave the brightness as it is.
- `brightness` is 0–100; it is raised to the minimum (`--min`) if it lies below.

With a valid schedule the menu entry *Auto mode* can be switched on (without
one it is greyed out as *Auto mode (no schedule)*). While it is
ticked, every screen is set to a window's brightness when that window begins
(checked every 30 s), in manual mode too. Any manual
change (wheel, click, preset) unticks auto mode and says so in a desktop
notification (via the notification daemon, e.g. mako or dunst). The file is read at startup:
restart waydimmer after editing it. Errors in it are logged and auto mode stays
greyed out.

### State across restarts

The levels and click levels of all screens seen so far, sync or manual mode
and auto mode are saved in `~/.local/state/waydimmer/state.toml` (or
`$XDG_STATE_HOME/waydimmer/state.toml`) and restored at the next start.
Screens are recognised by manufacturer, model and serial number (DDC/CI) or
by name (backlight). With auto mode on, the window in effect at startup
overrides the saved levels.

The interface is available in **English** and **German** – switch it via
*Language* in the tray menu (the choice is saved in `~/.config/waydimmer/lang`)
or with `--lang`. Without a saved choice the locale (`LANG`) decides.

## Requirements

- Linux with a Wayland compositor (tested with **Hyprland 0.57**)
- A bar with a StatusNotifierItem tray, e.g. **waybar** (`"tray"` module)
- **Rust** ≥ 1.88 (edition 2024) to build
- depending on the backend:
  - DDC/CI: kernel module `i2c-dev` and membership in the `i2c` group
  - Gamma: a running `hyprsunset`

## Installation

```sh
git clone https://codeberg.org/dahead/waydimmer.git
cd waydimmer
make install        # builds and installs to ~/.local/bin/waydimmer
                    # plus a launcher entry for wofi/rofi/fuzzel
```

| Target           | Description                                                      |
|------------------|------------------------------------------------------------------|
| `make`           | release build                                                    |
| `make install`   | install binary to `$(PREFIX)/bin` (default `~/.local`), `.desktop` entry to `$(PREFIX)/share/applications`, icon to `$(PREFIX)/share/icons/hicolor` |
| `make deploy`    | install and restart the running instance                         |
| `make uninstall` | stop the instance and remove binary, `.desktop` entry, icon and autostart unit |
| `make test` / `make lint` | tests / clippy                                          |

System-wide: `make && sudo make install PREFIX=/usr/local`

### Autostart

**Tray menu (systemd):** tick *Start at login* in the right-click menu. This writes
`~/.config/systemd/user/waydimmer.service` and enables it for
`graphical-session.target`; unticking disables and removes it again. The unit
starts the binary that is running, with the options it was started with.

This needs a session that activates `graphical-session.target` and passes
`WAYLAND_DISPLAY` and `HYPRLAND_INSTANCE_SIGNATURE` to systemd (e.g. Hyprland
started via `uwsm`). Check with
`systemctl --user is-active graphical-session.target`. Otherwise start it from
the Hyprland config instead:

**Hyprland ≥ 0.57** (`~/.config/hypr/hyprland.lua`):

```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("hyprsunset")               -- optional, for the gamma backend
    hl.exec_cmd("~/.local/bin/waydimmer")
end)
```

**Older Hyprland versions** (`hyprland.conf`):

```ini
exec-once = hyprsunset
exec-once = ~/.local/bin/waydimmer
```

If waydimmer starts before `hyprsunset`, it keeps looking for a backend for up to 15 s.

## Configuration

```text
Usage: waydimmer [OPTIONS]

Options:
  -b, --backend <BACKEND>  Backends to use (comma-separated)
                           [default: auto] [possible values: auto, ddc, backlight, gamma]
  -s, --step <STEP>        Step per wheel notch in percent [default: 5]
  -m, --min <MIN>          Minimum brightness in percent (default: 0 for hardware, 20 for gamma)
  -i, --invert             Invert scroll direction (if the tray host reports it the other way round)
  -l, --lang <LANG>        UI language (default: choice from the tray menu, else the locale)
                           [possible values: en, de]
  -h, --help               Print help
  -V, --version            Print version
```

Examples:

```sh
waydimmer --step 10                # bigger steps
waydimmer --backend ddc,gamma      # combine hardware and gamma (even darker)
make deploy ARGS="--invert"        # pass options when deploying
RUST_LOG=debug waydimmer           # verbose log
```

`auto` uses every hardware backend it finds (DDC/CI + backlight) and only falls
back to gamma when none is available.

## Setting up DDC/CI

For real brightness control of external monitors (instead of gamma):

```sh
sudo modprobe i2c-dev
echo i2c-dev | sudo tee /etc/modules-load.d/i2c-dev.conf
sudo usermod -aG i2c $USER        # log out and back in afterwards
```

**DDC/CI must also be enabled in the monitor's OSD menu.**
On startup waydimmer logs every detected monitor (`DDC: <model> …`).

## Troubleshooting

| Problem | Solution |
|---------|----------|
| No icon visible | Does your bar have a tray module? In waybar add `"tray"` to `modules-right`. |
| Scroll direction reversed | Start with `--invert` – tray hosts report the direction differently. |
| `no brightness backend available` | Start `hyprsunset`, or enable DDC/CI: load `i2c-dev`, join group `i2c`, enable DDC/CI in the monitor OSD. |
| `DDC/CI: no monitors found` | Check the `i2c` group, the `i2c-dev` module and the DDC/CI option on the monitor. |
| Screen doesn't get fully dark | Intended: gamma stops at 20 %. Adjust with `--min`. |
| No *Sync*/*Manual* in the menu | They need two screens waydimmer can dim one by one: DDC/CI monitors or backlight panels. Gamma counts as one screen for all outputs. |
| A monitor switched on later is not listed | Look for `monitor event` in the log. Without one, the monitor sent no hotplug event: restart waydimmer. |
| *Auto mode (no schedule)* greyed out | No valid schedule in `~/.config/waydimmer/config.toml`; the log names the error. Restart after editing. |
| Auto mode unticks itself | Intended: any manual change ends auto mode, and a notification says so. Tick it again in the menu. |
| No notification when auto mode ends | No notification daemon (mako, dunst, swaync …) is running; the log shows `cannot show notice`. |

Log of an instance started via `make deploy`: `$XDG_RUNTIME_DIR/waydimmer.log`

## How it works

```text
 waybar (tray host)
   │  D-Bus: org.kde.StatusNotifierItem.Scroll(delta, "vertical")
   ▼
 waydimmer ── tray (ksni) ── levels per screen ──► worker thread
                                                    │  drops intermediate values,
                                                    │  writes only changed screens,
                                                    │  saves the state file
                                                    ├─► DDC/CI     /dev/i2c-*  (VCP 0x10)
                                                    ├─► Backlight  logind SetBrightness
                                                    └─► Gamma      hyprsunset socket
```

| File | Contents |
|------|----------|
| `src/main.rs`    | CLI, startup |
| `src/worker.rs`  | applies the levels to the screens, saves the state, looks for screens again |
| `src/hotplug.rs` | Hyprland's event socket: monitors added and removed |
| `src/hyprland.rs` | the Hyprland session and its sockets |
| `src/tray.rs`    | StatusNotifierItem: scroll, click, menu, tooltip |
| `src/icons.rs`   | puts the icons on the bar (one, or one per screen) and keeps them up to date |
| `src/dimmer.rs`  | levels per screen, sync and manual mode, auto mode |
| `src/brightness.rs` | brightness, step and minimum as value types |
| `src/screen.rs`  | screen identity, levels and number, and the screens an icon controls |
| `src/schedule.rs` | time windows of auto mode |
| `src/settings.rs` | settings file `config.toml` |
| `src/state.rs`   | state file `state.toml` |
| `src/backend.rs` | backend detection; DDC/CI, backlight (logind), hyprsunset |
| `src/xdg.rs`     | XDG config and state directories |
| `src/notice.rs`  | desktop notifications (`org.freedesktop.Notifications`) |
| `src/i18n.rs`    | translations (en/de), saved language |
| `src/autostart.rs` | systemd user unit for starting at login |
| `src/icon.rs`    | rendering of the sun icon with the screen number (ARGB, anti-aliased) |

## License

Released under the MIT License, © 2026 dahead.
