<div align="center">

[English](README.md) | **Deutsch**

# ☀️ waydimmer

**Bildschirmhelligkeit per Mausrad – direkt aus dem System-Tray.**

Ein schlankes Tray-Icon für Wayland/Hyprland: über dem Icon scrollen und
**alle Displays** werden heller oder dunkler.

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust)
![Wayland](https://img.shields.io/badge/Wayland-Hyprland-58e1ff?logo=wayland)
![D-Bus](https://img.shields.io/badge/D--Bus-StatusNotifierItem-blue)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux)
![License](https://img.shields.io/badge/license-MIT-green)

<img src="assets/screenshot.png" alt="waydimmer in der waybar bei 100 %, 50 % und 20 %" width="420">

<sub>Das Icon in der waybar bei 100 %, 50 % und 20 % – die Sonne füllt sich mit der Helligkeit.</sub>

</div>

---

## Features

- **Mausrad** über dem Icon: heller/dunkler in einstellbaren Schritten
- **Alle Displays gleichzeitig** – externe Monitore und Laptop-Panel, synchron;
  oder im Menü einen einzelnen Bildschirm wählen und nur diesen regeln
- **Automatik** – ein Tageszeitplan (von/bis → Helligkeit) in einer Einstellungsdatei
- **Merkt sich den Zustand** – Helligkeiten, gewählter Bildschirm und Automatik werden nach einem Neustart wiederhergestellt
- **Drei Backends**, automatisch erkannt:
  - **DDC/CI** – echte Hardware-Helligkeit externer Monitore (I²C, VCP `0x10`)
  - **Backlight** – interne Panels über `systemd-logind` (kein root nötig)
  - **Gamma** – Software-Dimmung über [`hyprsunset`](https://github.com/hyprwm/hyprsunset), wenn keine Hardware-Steuerung verfügbar ist
- **Dynamisches Icon**, das den aktuellen Pegel anzeigt, plus Tooltip
- **Kontextmenü** mit Presets (100 / 75 / 50 / 25 % / Minimum)
- **Flüssig auch bei schnellem Scrollen** – Zwischenwerte werden verworfen, nur der letzte Wert wird geschrieben
- **Englisch / Deutsch**, umschaltbar im Tray-Menü
- **Autostart** beim Anmelden, im Tray-Menü ein- und ausschaltbar (systemd-User-Unit)
- **Nur eine Instanz** – ein erneuter Start (z. B. aus wofi/rofi) beendet sich sofort, wenn waydimmer schon läuft
- Ein einzelnes Binary, keine GTK/Qt-Abhängigkeit – reines D-Bus ([`ksni`](https://crates.io/crates/ksni))

## Bedienung

| Aktion          | Wirkung                                        |
|-----------------|------------------------------------------------|
| Mausrad ↑       | heller (+5 %)                                  |
| Mausrad ↓       | dunkler (−5 %)                                 |
| Linksklick      | 100 % ↔ zuletzt gedimmter Wert                 |
| Rechtsklick     | Menü: Presets, Automatik, Bildschirme, Autostart, Sprache, Beenden |

### Bildschirme

Bei mehr als einem Bildschirm hat das Menü ein Untermenü *Bildschirme*:

- **Alle Bildschirme (synchron)** (Standard): Mausrad, Klick und Presets setzen
  alle Bildschirme auf denselben Wert. Beim Zurückschalten bekommen alle den
  Wert des zuvor gewählten Bildschirms.
- **Ein einzelner Bildschirm**: Mausrad, Klick und Presets ändern nur diesen;
  die anderen behalten ihren Wert. Das Icon zeigt den Wert des gewählten Bildschirms.

### Automatik

Die Automatik setzt die Helligkeit nach Tageszeit. Die Zeitfenster stehen in
`~/.config/waydimmer/config.toml` (bzw. `$XDG_CONFIG_HOME/waydimmer/config.toml`):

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
from = "22:00"      # Fenster dürfen über Mitternacht gehen
to = "07:00"
brightness = 30
```

- Zeiten sind Ortszeit, `HH:MM` im 24-Stunden-Format; `from` gehört dazu, `to` nicht.
- Fenster dürfen sich nicht überlappen. Außerhalb aller Fenster bleibt die Helligkeit, wie sie ist.
- `brightness` ist 0–100; liegt der Wert unter dem Minimum (`--min`), wird er angehoben.

Mit gültigem Zeitplan zeigt das Menü *Automatik (Zeitplan)*. Solange sie
angehakt ist, bekommen alle Bildschirme die Helligkeit eines Fensters, sobald
es beginnt (Prüfung alle 30 s) – unabhängig davon, welcher Bildschirm im Menü
gewählt ist. Jede Änderung von Hand (Mausrad, Klick, Preset) schaltet die
Automatik aus. Die Datei wird beim Start gelesen: nach dem Bearbeiten
waydimmer neu starten. Fehler darin landen im Log, die Automatik wird dann
nicht angeboten.

### Zustand über Neustarts

Die Helligkeit aller Bildschirme, die Bildschirmwahl, die Automatik und der
Klick-Wert werden in `~/.local/state/waydimmer/state.toml` (bzw.
`$XDG_STATE_HOME/waydimmer/state.toml`) gespeichert und beim nächsten Start
wiederhergestellt. Bildschirme werden an Hersteller, Modell und Seriennummer
(DDC/CI) bzw. am Namen (Backlight) wiedererkannt. Ist die Automatik an, gilt
beim Start das gerade aktive Zeitfenster statt der gespeicherten Werte.

Die Oberfläche gibt es auf **Englisch** und **Deutsch** – umschaltbar über
*Sprache* im Tray-Menü (gespeichert in `~/.config/waydimmer/lang`) oder mit
`--lang de`. Ohne gespeicherte Wahl entscheidet die Locale (`LANG`).

## Voraussetzungen

- Linux mit einem Wayland-Compositor (getestet mit **Hyprland 0.57**)
- Eine Leiste mit StatusNotifierItem-Tray, z. B. **waybar** (`"tray"`-Modul)
- **Rust** ≥ 1.88 (Edition 2024) zum Bauen
- je nach Backend:
  - DDC/CI: Kernelmodul `i2c-dev` und Mitgliedschaft in der Gruppe `i2c`
  - Gamma: laufendes `hyprsunset`

## Installation

```sh
git clone https://codeberg.org/dahead/waydimmer.git
cd waydimmer
make install        # baut und installiert nach ~/.local/bin/waydimmer
                    # plus Starter-Eintrag für wofi/rofi/fuzzel
```

| Target           | Beschreibung                                                     |
|------------------|------------------------------------------------------------------|
| `make`           | Release-Build                                                    |
| `make install`   | Binary nach `$(PREFIX)/bin` (Default `~/.local`), `.desktop`-Eintrag nach `$(PREFIX)/share/applications`, Icon nach `$(PREFIX)/share/icons/hicolor` |
| `make deploy`    | installieren und laufende Instanz neu starten                    |
| `make uninstall` | Instanz beenden, Binary, `.desktop`-Eintrag, Icon und Autostart-Unit entfernen |
| `make test` / `make lint` | Tests / Clippy                                          |

Systemweit: `make && sudo make install PREFIX=/usr/local`

### Autostart

**Tray-Menü (systemd):** im Rechtsklick-Menü *Beim Anmelden starten* anhaken. Das
schreibt `~/.config/systemd/user/waydimmer.service` und aktiviert die Unit für
`graphical-session.target`; Abhaken deaktiviert und entfernt sie wieder. Die Unit
startet das gerade laufende Binary mit den Optionen, mit denen es gestartet wurde.

Voraussetzung ist eine Sitzung, die `graphical-session.target` aktiviert und
`WAYLAND_DISPLAY` sowie `HYPRLAND_INSTANCE_SIGNATURE` an systemd weitergibt
(z. B. Hyprland über `uwsm` gestartet). Prüfen mit
`systemctl --user is-active graphical-session.target`. Andernfalls stattdessen
über die Hyprland-Konfiguration starten:

**Hyprland ≥ 0.57** (`~/.config/hypr/hyprland.lua`):

```lua
hl.on("hyprland.start", function()
    hl.exec_cmd("hyprsunset")               -- optional, für das Gamma-Backend
    hl.exec_cmd("~/.local/bin/waydimmer")
end)
```

**Ältere Hyprland-Versionen** (`hyprland.conf`):

```ini
exec-once = hyprsunset
exec-once = ~/.local/bin/waydimmer
```

Startet waydimmer vor `hyprsunset`, wird bis zu 15 s auf ein Backend gewartet.

## Konfiguration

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
  -h, --help               Print help (see more with '--help')
  -V, --version            Print version
```

Beispiele:

```sh
waydimmer --step 10                # größere Schritte
waydimmer --backend ddc,gamma      # Hardware und Gamma kombinieren (noch dunkler)
make deploy ARGS="--invert"        # Optionen beim Deploy mitgeben
RUST_LOG=debug waydimmer           # ausführliches Log
```

`auto` verwendet alle gefundenen Hardware-Backends (DDC/CI + Backlight) und fällt
nur dann auf Gamma zurück, wenn keines verfügbar ist.

## DDC/CI einrichten

Für echte Helligkeitsregelung externer Monitore (statt Gamma):

```sh
sudo modprobe i2c-dev
echo i2c-dev | sudo tee /etc/modules-load.d/i2c-dev.conf
sudo usermod -aG i2c $USER        # danach neu einloggen
```

Zusätzlich muss **DDC/CI im OSD-Menü des Monitors** aktiviert sein.
Beim Start meldet waydimmer jeden erkannten Monitor im Log (`DDC: <model> …`).

## Fehlerbehebung

| Problem | Lösung |
|---------|--------|
| Kein Icon sichtbar | Hat die Leiste ein Tray-Modul? In waybar `"tray"` zu `modules-right` hinzufügen. |
| Scrollrichtung vertauscht | Mit `--invert` starten – Tray-Hosts melden die Richtung unterschiedlich. |
| `no brightness backend available` | `hyprsunset` starten oder DDC/CI aktivieren: `i2c-dev` laden, Gruppe `i2c` beitreten, DDC/CI im Monitor-OSD einschalten. |
| `DDC/CI: no monitors found` | Gruppe `i2c`, Modul `i2c-dev` und DDC/CI-Option im Monitor prüfen. |
| Bildschirm wird nicht ganz dunkel | Gewollt: Gamma stoppt bei 20 %. Mit `--min` anpassen. |
| Automatik fehlt im Menü | Kein gültiger Zeitplan in `~/.config/waydimmer/config.toml`; der Fehler steht im Log. Nach dem Bearbeiten neu starten. |
| Automatik schaltet sich aus | Gewollt: jede Änderung von Hand beendet die Automatik. Im Menü wieder anhaken. |

Log der per `make deploy` gestarteten Instanz: `$XDG_RUNTIME_DIR/waydimmer.log`

## Funktionsweise

```text
 waybar (Tray-Host)
   │  D-Bus: org.kde.StatusNotifierItem.Scroll(delta, "vertical")
   ▼
 waydimmer ── Tray (ksni) ── Werte je Bildschirm ──► Worker-Thread
                                                     │  verwirft Zwischenwerte,
                                                     │  schreibt nur geänderte Bildschirme,
                                                     │  speichert die Zustandsdatei
                                                     ├─► DDC/CI     /dev/i2c-*  (VCP 0x10)
                                                     ├─► Backlight  logind SetBrightness
                                                     └─► Gamma      hyprsunset-Socket
```

| Datei | Inhalt |
|-------|--------|
| `src/main.rs`    | CLI, Backend-Erkennung, Worker |
| `src/tray.rs`    | StatusNotifierItem: Scroll, Klick, Menü, Tooltip |
| `src/dimmer.rs`  | Werte je Bildschirm, Bildschirmwahl, Automatik |
| `src/brightness.rs` | Helligkeit, Schritt und Minimum als Werttypen |
| `src/screen.rs`  | Bildschirm-Identität und die Bildschirme, für die eine Änderung gilt |
| `src/schedule.rs` | Zeitfenster der Automatik |
| `src/settings.rs` | Einstellungsdatei `config.toml` |
| `src/state.rs`   | Zustandsdatei `state.toml` |
| `src/backend.rs` | DDC/CI, Backlight (logind), hyprsunset |
| `src/xdg.rs`     | XDG-Verzeichnisse für Einstellungen und Zustand |
| `src/i18n.rs`    | Übersetzungen (en/de), gespeicherte Sprache |
| `src/autostart.rs` | systemd-User-Unit für den Start beim Anmelden |
| `src/icon.rs`    | Rendering des Sonnen-Icons (ARGB, mit Kantenglättung) |

## Lizenz

Veröffentlicht unter der MIT-Lizenz, © 2026 dahead.
