# Changelog

All notable changes to KeepAwake are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Settings → "Turn on at login" switches keep-awake on when KeepAwake starts at
  login, with the time and mode you picked. It needs "Launch at login" and is off by
  default. It stays off, with a notification if notifications are on, when the
  computer starts on battery and the battery guard is set for that ("when
  unplugged", or "below 20%" with the battery below 20%), and when an "until"
  time passed less than 8 hours ago. A request the system refuses right after
  login is tried again for about half a minute. Restarting after an update does
  not count as a login.

### Changed

- New look, in the style of Klipp: the window sits on Liquid Glass on macOS 26
  (the frosted sidebar material on older macOS) and on Mica on Windows 11. The
  timer and mode sit on cards, the selected time is outlined in blue, and Settings is
  split into two cards. Windows 10, Linux, "Reduce transparency" and "Increase
  contrast" (macOS), and "Transparency effects" turned off or a contrast theme
  (Windows) get the same layout on a solid background. The window can be
  dragged by its top bar, which stays in place while Settings scrolls.

## [1.2.0] - 2026-11-25

### Added

- "+15 min" adds a quarter of an hour to a running timer, from the window or the
  tray menu. It never takes the time left past 24 hours, and never shortens a timer.
  The window now shows when the timer ends, e.g. "44:58 left · until 18:45".
- On macOS the menu bar shows the time left next to the icon, e.g. `29m` or `1h05`.
  It can be turned off in Settings.
- Battery guard: Settings → "On battery" can switch keep-awake off when the charger
  is unplugged, or when the battery drops below 20% while on battery. It is off by
  default, and only a change while KeepAwake is on counts. The window says why it
  switched off.
- Builds for ARM: Windows on ARM (`_arm64-setup.exe`) and Linux on ARM64
  (`_aarch64.AppImage`, `_arm64.deb`, `.aarch64.rpm`). Each updates itself like
  the other builds.
- KeepAwake now also looks for a new version once a day while it runs, not only at
  start and when Settings opens. A new version adds "Update to x.y.z…" to the tray
  menu and, if notifications are on, sends one notification. The notification setting is now simply "Notifications".

### Fixed

- If you added time or switched off and on again in the same second the timer ran
  out, KeepAwake could switch off the session you had just set, and say time was up.
- Linux: on GNOME and desktops built on it, such as Ubuntu and Zorin OS, the screen
  could still turn off while KeepAwake said it was on. KeepAwake now asks the GNOME
  session manager directly, and holds every other request the desktop accepts.

## [1.1.0] - 2026-10-30

### Added

- Custom time: pick any number of minutes (up to 24 hours), or "until" a time of day.
  A time that has already passed today means tomorrow. The tray menu has a
  "Custom…" item that opens the picker.
- A notification when the timer runs out and the computer may sleep again. It can be
  turned off in Settings.
- A keyboard shortcut to switch keep-awake on and off from anywhere: ⌥⌘K on macOS,
  Ctrl+Alt+K on Windows and Linux. It is off by default; switch it on in Settings.
  If another app already uses it, Settings says so.
- Updates: KeepAwake checks GitHub for a new version when it starts and when you open
  Settings. Settings shows "Update available" with an Install button. Nothing is
  installed until you press it, and the download must carry the project's signature.

### Fixed

- The Settings page was 8 pixels taller than the window, which cut off the bottom edge.

### Security

- The update plugin is 2.14.1, which uses `zip` 9.1.3 on Windows. Older `zip`
  versions had parser and extraction flaws (GHSA-m665-v7pm-7grj, GHSA-q7v9-x93c-xqv3,
  GHSA-8hxf-qr8p-62x4). `tokio` is 1.54.1 (GHSA-5wjr-9356-4wc8).

## [1.0.1] - 2026-10-21

### Fixed

- Switching between "keep the display on" and "keep only the system awake" while
  keep-awake is on no longer restarts the timer.

### Changed

- CI now runs the keep-awake request against the real operating system on macOS,
  Windows and Linux, and launches the app for a few seconds on each.

## [1.0.0] - 2026-10-20

### Added

- One-click keep awake from the window or the tray icon.
- Timer: 15 min, 30 min, 1 h, 2 h, 4 h or no limit. Keep-awake switches itself off when time is up.
- Two modes: keep the display on, or keep only the system awake.
- Tray menu with status and countdown, quick timer choices, open, settings and quit.
- Launch at login (starts hidden in the tray).
- Closing the window hides it to the tray (can be turned off).
- English and Vietnamese. English is the default.
- Light and dark themes that follow the system.
- Installers for macOS (universal `.dmg`), Windows (`.exe`, `.msi`) and Linux (`.AppImage`, `.deb`, `.rpm`).

[Unreleased]: https://github.com/kingleykin/keepawake/compare/v1.2.0...HEAD
[1.2.0]: https://github.com/kingleykin/keepawake/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/kingleykin/keepawake/compare/v1.0.1...v1.1.0
[1.0.1]: https://github.com/kingleykin/keepawake/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/kingleykin/keepawake/releases/tag/v1.0.0
