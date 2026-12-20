# TODO

Feature ideas, roughly ordered by everyday use.

1. **Keyboard control.** Add a small D-Bus interface on the session-bus name the running instance already
   owns (`org.codeberg.dahead.waydimmer`), plus subcommands such as `waydimmer up`, `down` and `toggle` that
   call it. Hyprland binds the brightness keys (`XF86MonBrightnessUp`/`Down`) to them, and the tray icon
   stays in step with the level.
2. **On-screen level while using the keys.** A desktop notification with a progress bar (hint `value`,
   shown by mako, dunst and others), e.g. "Brightness 45 %". Each new notice replaces the previous one
   (`replaces_id`), so it behaves like an OSD. `src/notice.rs` already sends such notices.
3. **Pause auto mode until the next time window.** Today a change by hand switches auto mode off for good.
   Instead it could only last until the next window begins, after which the schedule takes over again: a
   state of its own in `AutoMode`, possibly a choice in the settings. The notice would then read
   "Auto mode paused until 18:00".
4. **Smooth transitions in auto mode.** When a window begins, fade over a few minutes in small steps
   instead of jumping. DDC/CI writes take tens of milliseconds, so the steps there have to stay coarse.
5. **Schedule by sunrise and sunset.** Windows follow the sun for a configured location instead of fixed
   times, so they move with the seasons.
6. **Calibration between monitors in sync mode.** Different monitors look different at the same percentage;
   an offset or factor per screen in `config.toml` evens them out.
7. **Reload settings without a restart.** Watch `config.toml` and read the schedule again when it changes.
