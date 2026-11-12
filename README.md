# waydimmer

Tray-Icon für Wayland/Hyprland (StatusNotifierItem über D-Bus, z. B. in waybar).
**Mausrad hoch/runter** über dem Icon macht **alle Displays** heller/dunkler.

| Aktion           | Wirkung                                   |
|------------------|-------------------------------------------|
| Mausrad hoch     | heller (+5 %)                             |
| Mausrad runter   | dunkler (−5 %)                            |
| Linksklick       | 100 % ↔ zuletzt gedimmter Wert            |
| Rechtsklick      | Menü mit Presets (100/75/50/25/min), Beenden |

## Backends

`--backend auto` (Standard) nutzt Hardware-Backends, wenn vorhanden, sonst Gamma:

- **ddc** – echte Monitor-Helligkeit externer Bildschirme per DDC/CI (VCP 0x10).
- **backlight** – interne Laptop-Panels (`/sys/class/backlight`), gesetzt über
  `org.freedesktop.login1.Session.SetBrightness` (kein root nötig).
- **gamma** – Software-Dimmung über `hyprsunset` (IPC-Socket), wirkt auf alle Ausgänge.
  Mindestwert standardmäßig 20 %, damit der Bildschirm nie schwarz wird.

Mehrere Backends lassen sich kombinieren: `--backend ddc,gamma`.

### DDC/CI einrichten (für echte Hardware-Helligkeit)

```sh
sudo modprobe i2c-dev
echo i2c-dev | sudo tee /etc/modules-load.d/i2c-dev.conf
sudo usermod -aG i2c $USER   # danach neu einloggen
```

Außerdem muss DDC/CI im OSD-Menü des Monitors aktiviert sein.

### Gamma (hyprsunset)

`hyprsunset` muss laufen (Autostart, siehe unten). Ist es beim Start von waydimmer
noch nicht erreichbar, wird bis zu 15 s erneut gesucht.

## Bauen & Installieren

```sh
make              # Release-Build
make install      # → ~/.local/bin/waydimmer
make deploy       # install + laufende Instanz neu starten (Log: $XDG_RUNTIME_DIR/waydimmer.log)
make uninstall    # Instanz beenden, Binary entfernen
sudo make install PREFIX=/usr/local   # systemweit (vorher `make` als User)
```

Weitere Targets: `debug`, `test`, `lint`, `stop`, `restart`, `clean`.
Startoptionen lassen sich mitgeben: `make deploy ARGS="--step 10 --invert"`.

Programmoptionen (`waydimmer --help`): `--step 10`, `--min 5`, `--invert` (falls der
Tray-Host die Scrollrichtung andersherum meldet), `RUST_LOG=debug` für Debug-Ausgaben.

## Autostart

Hyprland ≥ 0.57 (Lua-Konfiguration, `~/.config/hypr/hyprland.lua`) – im Startblock
neben `hyprsunset`:

```lua
hl.exec_cmd("~/.local/bin/waydimmer")
```

Ältere Hyprland-Versionen (`hyprland.conf`):

```
exec-once = ~/.local/bin/waydimmer
```
