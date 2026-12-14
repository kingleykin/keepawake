<p align="center">
  <img src="assets/icon.png" width="96" alt="KeepAwake icon">
</p>

<h1 align="center">KeepAwake</h1>

<p align="center">
  Keep your computer awake. One click, from a tiny window or the tray.<br>
  macOS · Windows · Linux
</p>

<p align="center">
  <a href="https://github.com/kingleykin/keepawake/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/kingleykin/keepawake"></a>
  <a href="https://github.com/kingleykin/keepawake/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/kingleykin/keepawake/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-green"></a>
</p>

<p align="center"><a href="https://keepawake.vn">keepawake.vn</a> · <a href="README.vi.md">Tiếng Việt</a></p>

<p align="center">
  <img src="docs/demo.gif" width="640" alt="Picking 30 minutes, switching KeepAwake on, then setting it to keep awake until 18:30. The tray icon turns green while it is on.">
</p>

<details>
<summary>More screenshots</summary>
<p align="center">
  <img src="docs/screenshots/on-dark.png" width="240" alt="KeepAwake keeping the computer awake, dark theme">
  <img src="docs/screenshots/off-light.png" width="240" alt="KeepAwake switched off, light theme">
  <img src="docs/screenshots/settings-vi.png" width="240" alt="Settings in Vietnamese">
</p>
</details>

## Features

- **One click.** Press the big button, or left-click the tray icon on macOS and Windows.
- **Timer.** 15 min, 30 min, 1 h, 2 h, 4 h, no limit, or a custom time: any number of minutes, or "until 18:30". It switches itself off when time is up and tells you with a notification. "+15 min" adds time to a running timer, and on macOS the menu bar shows the time left.
- **Battery guard.** Optionally switch off when the charger is unplugged, or when the battery drops below 20%. Off by default.
- **Keyboard shortcut.** ⌥⌘K on macOS, Ctrl+Alt+K on Windows and Linux, from any app. Off by default; switch it on in Settings.
- **Two modes.** Keep the display on, or keep only the system awake and let the screen turn off.
- **Lives in the tray.** The menu shows the countdown and lets you pick a time, which also switches keep-awake on.
- **Launch at login.** Starts quietly in the tray. Optionally switch keep-awake on as soon as you log in, with the time and mode you picked. Off by default.
- **Updates.** A new version shows in Settings and the tray menu, with one notification if notifications are on. It installs only when you press Install.
- **Native look.** Liquid Glass on macOS 26 (a frosted background on older macOS), Mica on Windows 11, and a plain background on Windows 10, Linux, or when the system asks for less transparency.
- **English and Vietnamese.** English is the default. Change it in Settings.
- **Small.** Built with [Tauri](https://tauri.app) and Rust. The installer is a few megabytes.
- **Honest status.** "Keeping awake" only shows after the operating system has accepted the request. If it refuses, you see the error instead.

## Install

Download the file for your system from the **[latest release](https://github.com/kingleykin/keepawake/releases/latest)**, or from **[keepawake.vn](https://keepawake.vn)**, which picks the right file for you.

| System | File |
|---|---|
| macOS 10.15+ (Apple Silicon and Intel) | `KeepAwake_x.y.z_universal.dmg` |
| Windows 10 / 11 | `KeepAwake_x.y.z_x64-setup.exe` (recommended) or `KeepAwake_x.y.z_x64_en-US.msi` |
| Linux, any distro | `KeepAwake_x.y.z_amd64.AppImage` |
| Ubuntu / Debian | `KeepAwake_x.y.z_amd64.deb` |
| Fedora / openSUSE | `KeepAwake-x.y.z-1.x86_64.rpm` |
| Windows on ARM (1.2.0+) | `KeepAwake_x.y.z_arm64-setup.exe` |
| Linux on ARM64 (1.2.0+) | `KeepAwake_x.y.z_aarch64.AppImage`, `KeepAwake_x.y.z_arm64.deb` or `KeepAwake-x.y.z-1.aarch64.rpm` |

> The builds are not code-signed yet, because signing certificates cost money. Your system will warn you the first time. The steps below are needed once.

### macOS

With [Homebrew](https://brew.sh):

```bash
brew install --cask kingleykin/tap/keepawake
```

Or by hand:

1. Open the `.dmg` and drag **KeepAwake** into **Applications**.
2. Open KeepAwake. macOS says it cannot verify the developer. Click **Done**.
3. Open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to KeepAwake.

Or run this once in Terminal instead of steps 2 and 3. Homebrew users need it too if macOS refuses to open the app:

```bash
xattr -dr com.apple.quarantine /Applications/KeepAwake.app
```

### Windows

1. Run `KeepAwake_x.y.z_x64-setup.exe`. It installs for your user only and does not need admin rights.
2. If SmartScreen says "Windows protected your PC", click **More info → Run anyway**.

On managed or Smart App Control machines, "Run anyway" may be missing. Ask your administrator, or build from source.

On an ARM PC, such as one with a Snapdragon chip, run `KeepAwake_x.y.z_arm64-setup.exe` instead. The x64 build runs there too, but slower, and it keeps updating to x64 builds. Install the ARM64 build over it to switch.

### Linux

AppImage:

```bash
chmod +x KeepAwake_*_amd64.AppImage
./KeepAwake_*_amd64.AppImage
```

Debian or Ubuntu:

```bash
sudo apt install ./KeepAwake_*_amd64.deb
```

Fedora:

```bash
sudo dnf install ./KeepAwake-*.x86_64.rpm
```

On ARM64, use the files that end in `_aarch64.AppImage`, `_arm64.deb` or `.aarch64.rpm`, and put `aarch64` or `arm64` in place of `amd64` and `x86_64` in the commands above. They need a system as new as Ubuntu 22.04, such as 64-bit Raspberry Pi OS Bookworm on a Raspberry Pi 4 or 5.

Plain GNOME hides tray icons. Install the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) to see the KeepAwake icon. Ubuntu ships it already.

## What "awake" means

KeepAwake stops the computer from going to sleep **because nobody is using it**. In "Keep display on" mode it also stops the screen from turning off.

It does **not** stop sleep that you ask for yourself, such as closing a laptop lid or choosing Sleep from a menu. See [What happens when I close the lid?](#what-happens-when-i-close-the-lid)

| System | How it works | Check it |
|---|---|---|
| macOS | IOKit power assertions `PreventUserIdleSystemSleep` and `PreventUserIdleDisplaySleep` | `pmset -g assertions` |
| Windows | `SetThreadExecutionState` with `ES_SYSTEM_REQUIRED`, plus `ES_DISPLAY_REQUIRED` in display mode | `powercfg /requests` |
| Linux | Every one that answers: the GNOME session manager, the XDG desktop portal `Inhibit`, and `org.freedesktop.ScreenSaver` with systemd-logind (in System mode only if the others fail) | `gnome-session-inhibit --list`, `systemd-inhibit --list` |

**Linux notes.** GNOME and the desktops built on it, such as Ubuntu and Zorin OS, work on both Wayland and X11 through the session manager. KDE works through the desktop portal. Minimal Wayland compositors such as Sway or Hyprland may ignore these requests. If nothing accepts the request, KeepAwake shows an error instead of pretending to work. Left-click on the tray icon opens the menu on Linux, because Tauri cannot tell left and right clicks apart there.

## FAQ

### What happens when I close the lid?

On macOS and Windows, the laptop goes to sleep as usual. These systems do not let an ordinary app block it, so a laptop in a bag does not stay on and overheat. KeepAwake does not touch the lid setting on Linux either, but some Linux desktops may treat its request as a reason not to sleep. If yours stays awake with the lid closed, switch KeepAwake off before you pack the laptop away.

When you open the lid again, KeepAwake is still on and keeps working. The timer counts real time, so time spent asleep counts too. If the timer ran out while the laptop slept, KeepAwake switches off right after it wakes, with a notification if you have them on.

To keep a laptop running with the lid closed, change your system's lid setting:

- **macOS:** use closed-display mode (clamshell mode): connect power, an external display, and a keyboard or mouse, then close the lid.
- **Windows:** Control Panel → Hardware and Sound → Power Options → **Choose what closing the lid does** → **Do nothing**.
- **Linux:** create `/etc/systemd/logind.conf.d/lid.conf` with the two lines `[Login]` and `HandleLidSwitch=ignore`, then restart.

Remember to switch it back if you carry the laptop in a bag.

### Does KeepAwake change my power settings?

No. It only holds a request while it is on. When you switch it off or quit, the request is gone. If the app crashes, the operating system drops the request by itself.

### Why does my system warn me the first time I open it?

The builds are not code-signed yet. See [Install](#install) for the one-time steps.

### Does it collect any data?

No. KeepAwake only goes online to check for updates, by downloading `latest.json` from this repository's releases, and to download an update after you press **Install**.

## Settings

| Setting | Default | |
|---|---|---|
| Launch at login | Off | Starts hidden in the tray. |
| Turn on at login | Off | Switches keep-awake on after login, with the time and mode you picked. Needs launch at login. Not on battery when the battery guard is set for that (unplugged, or below 20%), and not when an "until" time passed less than 8 hours ago; a notification says why. |
| Close button hides to tray | On | Otherwise closing the window quits. |
| Notifications | On | One notification when the timer runs out, when the battery guard switches keep-awake off, and once for each new version. |
| On battery | Keep awake | Or switch off when the charger is unplugged, or when the battery drops below 20% while on battery. Only a change while KeepAwake is on counts, so switching it on when already low works. Greyed out on computers without a battery. |
| Show time left in the menu bar | On | macOS only. |
| Shortcut | Off | ⌥⌘K / Ctrl+Alt+K. Off by default because these keys mean something else in some places: Ctrl+Alt+K is AltGr+K on some Windows keyboard layouts, and ⌥⌘K opens Firefox's Web Console. If another app holds these keys, Settings shows a warning and the rest of the app works as usual. |
| Language | English | English or Vietnamese. |

**Shortcut on Linux.** Global shortcuts need X11. On Wayland they only work in desktops that pass them through to X11 apps, so the tray and window remain the reliable way. Settings shows a note under the switch when it runs on Wayland.

**Updates.** KeepAwake asks GitHub for `latest.json` from the newest release a few seconds after it starts, once a day while it runs, and whenever you open Settings. No other data is sent. A new version shows in Settings and as "Update to x.y.z…" in the tray menu, and you get one notification for it if notifications are on. An update is only installed after you press **Install**, and only if it is signed with the project's update key. On Linux, updates work for the AppImage, `.deb` and `.rpm` builds; the package builds ask for your password.

## Build from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 18 or newer, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```bash
git clone https://github.com/kingleykin/keepawake.git
cd keepawake
npm install
npm run dev
```

Build installers for your current system:

```bash
npm run build
```

Run the tests:

```bash
cd src-tauri && cargo test
```

On macOS, this also checks the real power assertions:

```bash
cd src-tauri && cargo test -- --ignored
```

### Project layout

```
src/                 window: plain HTML, CSS and JavaScript, no framework
src-tauri/src/
  awake.rs           talks to the operating system, on one dedicated thread
  power.rs           reads the battery for the battery guard
  tray.rs            tray icon and menu
  settings.rs        settings saved as JSON
  i18n.rs            tray menu text in English and Vietnamese
  lib.rs             state, timer, commands
scripts/             icon rendering, site build, launch test, latest.json writer and check
packaging/           Homebrew, winget and AUR files
site/                website: one static page, deployed by Vercel (vercel.json, scripts/build-site.sh)
.github/workflows/   CI and release builds
```

## Releasing

1. Update the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`, then run `npm install` and `cargo check` so `package-lock.json` and `Cargo.lock` follow (CI builds with `--locked`). Add an entry to `CHANGELOG.md`.
2. Merge that, then push a test tag first. A tag with a dash builds and checks everything but stays a draft that installed copies never see:

```bash
git tag v1.2.0-rc.1
git push origin v1.2.0-rc.1
```

3. When the draft looks right, push the real tag:

```bash
git tag v1.2.0
git push origin v1.2.0
```

GitHub Actions checks that the tag matches the app version, then builds macOS (universal), Windows x64 and ARM64, and Linux x64 and ARM64 in parallel into one draft release. Once every build is done, it writes `latest.json` with `scripts/latest-json.mjs` and checks the uploaded copy: every platform is there, each entry names the right file, and each signature verifies with the public key in `tauri.conf.json`. Only then does it publish, and it checks that installed copies can see the new version.

Release builds sign the update files with the key in the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The matching public key is in `src-tauri/tauri.conf.json`. Keep the private key safe: without it, installed copies cannot be updated. `npm run build` does not need the key. To build the signed update files locally, set both variables and run `npm run build -- --config src-tauri/tauri.release.conf.json`.

## Contributing

Bug reports and pull requests are welcome. Changes to `main` go through a pull request, must pass CI on every system, and need a review from the maintainer. To report a security problem, see [SECURITY.md](SECURITY.md). Please keep the app simple: one job, done well. If you are reporting a Linux problem, include your distro, desktop, and whether you use Wayland or X11.

## License

[MIT](LICENSE). Free to use, change and share.
