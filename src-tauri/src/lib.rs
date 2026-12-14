//! KeepAwake: keep the computer from sleeping, from a small window or the tray.

mod appearance;
mod awake;
mod i18n;
mod power;
mod settings;
mod tray;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, LocalResult, NaiveTime, TimeDelta, TimeZone};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

use appearance::Platform;
use awake::{Awake, Mode};
use i18n::{Language, Text};
use power::Power;
use settings::{BatteryGuard, Custom, Settings, DURATIONS};

/// Passed by the login item so a launch at login starts in the tray.
const HIDDEN_ARG: &str = "--hidden";
const EVENT_STATE: &str = "state";
const EVENT_SHOW_SETTINGS: &str = "show-settings";
const EVENT_SHOW_CUSTOM: &str = "show-custom";
/// Wait this long after launch before looking for an update.
const UPDATE_CHECK_DELAY: Duration = Duration::from_secs(5);
/// Look again this often while the app runs, by the wall clock.
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// After a failed check, for example while offline, try again sooner.
const UPDATE_RETRY: Duration = Duration::from_secs(3600);
/// How often the update thread looks at the clock.
const UPDATE_TICK: Duration = Duration::from_secs(10 * 60);
/// A check that takes longer has failed, so a stalled connection never stops
/// the daily checks.
const UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// The whole download of an update, which can be 80 MB, must finish within this.
const UPDATE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How much "+15 min" adds.
const EXTEND_MS: u64 = 15 * 60_000;
/// "+15 min" never takes the time left past a day.
const MAX_REMAINING_MS: u64 = 24 * 3_600_000;
/// How often the battery guard reads the battery while keep-awake is on.
const POWER_CHECK_INTERVAL: Duration = Duration::from_secs(30);
/// "Below 20%" means below this.
const LOW_BATTERY_PERCENT: u8 = 20;
/// Right after login the OS may refuse a keep-awake request, e.g. while the
/// Linux session bus is still starting. Try this many times in all, which
/// covers about half a minute.
const LOGIN_START_ATTEMPTS: u32 = 6;
/// How long to wait before trying again.
const LOGIN_START_RETRY: Duration = Duration::from_secs(5);
/// "Until a time" at login: a timer longer than this means the time already
/// passed today (within the last 8 hours), and would run on until tomorrow.
const LOGIN_UNTIL_MAX_MS: u64 = 16 * 3_600_000;
/// Written next to the settings just before an update installs. The relaunch
/// after an update keeps the arguments of the old process, `--hidden` too, so
/// without it the relaunch would look like a launch at login.
const UPDATE_MARKER: &str = "update-restart";
/// A mark older than this was left behind by an update that never restarted.
const UPDATE_MARKER_MAX_AGE_MS: u64 = 10 * 60_000;

/// Why the battery guard switched keep-awake off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    Unplugged,
    LowBattery,
}

/// Whether this computer has a battery, for the Settings page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Battery {
    Present,
    Absent,
    /// The battery could not be read.
    #[default]
    Unknown,
}

impl Battery {
    fn of(reading: &Result<Option<Power>, String>) -> Self {
        match reading {
            Ok(Some(_)) => Battery::Present,
            Ok(None) => Battery::Absent,
            Err(_) => Battery::Unknown,
        }
    }
}

/// Whether `current`, read after `previous`, should switch keep-awake off.
/// Only a change while on counts: unplugging, or dropping below 20% on battery
/// from plugged in or from 20% or more. Starting below the line is the user's call.
fn battery_should_stop(guard: BatteryGuard, previous: Power, current: Power) -> Option<StopReason> {
    let on_battery = current.on_battery == Some(true);
    match guard {
        BatteryGuard::Off => None,
        BatteryGuard::Unplugged => {
            (previous.on_battery == Some(false) && on_battery).then_some(StopReason::Unplugged)
        }
        BatteryGuard::Below20 => {
            let low = current.percent.is_some_and(|p| p < LOW_BATTERY_PERCENT);
            let was_fine = previous.on_battery == Some(false)
                || previous.percent.is_some_and(|p| p >= LOW_BATTERY_PERCENT);
            (on_battery && low && was_fine).then_some(StopReason::LowBattery)
        }
    }
}

/// Why a launch at login did not switch keep-awake on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoginSkip {
    /// "Turn on at login" is off.
    NotAsked,
    /// On battery, with the battery guard set to "when unplugged".
    OnBattery,
    /// On battery below 20%, with the battery guard set to "below 20%".
    LowBattery,
    /// "Until" a time that passed a little while ago: the timer would run
    /// until the same time tomorrow.
    TimePassed,
}

impl LoginSkip {
    /// What to tell the user, if anything.
    fn text(self) -> Option<Text> {
        match self {
            LoginSkip::NotAsked => None,
            LoginSkip::OnBattery => Some(Text::LoginOnBattery),
            LoginSkip::LowBattery => Some(Text::LoginLowBattery),
            LoginSkip::TimePassed => Some(Text::LoginTimePassed),
        }
    }
}

/// Whether a launch at login should switch keep-awake on by itself. Not when
/// the user did not ask for it, and not on battery when the battery guard is
/// set for the situation the computer is already in: the guard itself only
/// reacts to a change, but someone who wants to save the battery when
/// unplugged would not want a computer that starts on battery to stay awake.
/// `power` is `None` when the battery could not be read or there is none; then
/// the user's choice stands.
fn login_skip<Tz: TimeZone>(
    settings: &Settings,
    power: Option<Power>,
    now: &DateTime<Tz>,
) -> Option<LoginSkip> {
    if !settings.activate_on_login {
        return Some(LoginSkip::NotAsked);
    }
    if let Some(power) = power {
        let on_battery = power.on_battery == Some(true);
        match settings.battery_guard {
            BatteryGuard::Off => {}
            BatteryGuard::Unplugged if on_battery => return Some(LoginSkip::OnBattery),
            BatteryGuard::Unplugged => {}
            BatteryGuard::Below20 => {
                if on_battery && power.percent.is_some_and(|p| p < LOW_BATTERY_PERCENT) {
                    return Some(LoginSkip::LowBattery);
                }
            }
        }
    }
    let until = settings.use_custom && matches!(settings.custom, Some(Custom::Until { .. }));
    if until && countdown(settings, now).is_some_and(|c| c.total_ms > LOGIN_UNTIL_MAX_MS) {
        return Some(LoginSkip::TimePassed);
    }
    None
}

/// Whether this launch follows an update that was just installed. Removes the
/// mark either way, so it counts once.
fn take_update_marker(path: &Path, now: u64) -> bool {
    let written = fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    let _ = fs::remove_file(path);
    written.is_some_and(|at| at <= now && now - at < UPDATE_MARKER_MAX_AGE_MS)
}

/// A running timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Countdown {
    ends_at_ms: u64,
    /// How long the timer was when it was set, for the progress ring.
    total_ms: u64,
}

impl Countdown {
    /// The countdown with up to `add_ms` more, capped at `MAX_REMAINING_MS` from
    /// `now`. `None` when it has run out or nothing can be added: a timer that
    /// already has more than a day left, e.g. across a daylight saving change,
    /// is never cut short.
    fn extended(self, now: u64, add_ms: u64) -> Option<Countdown> {
        if now >= self.ends_at_ms {
            return None;
        }
        let ends_at_ms = (self.ends_at_ms + add_ms).min(now + MAX_REMAINING_MS);
        let added = ends_at_ms
            .checked_sub(self.ends_at_ms)
            .filter(|&added| added > 0)?;
        Some(Countdown {
            ends_at_ms,
            total_ms: self.total_ms + added,
        })
    }
}

#[derive(Default)]
struct Session {
    active: bool,
    /// `None` means no time limit.
    countdown: Option<Countdown>,
    error: Option<String>,
    /// Counts starts, so a decision made about an earlier session cannot stop a
    /// later one. Never goes back to zero.
    generation: u64,
    /// The last battery reading that worked, for the battery guard to compare with.
    power: Option<Power>,
    /// Set when the battery guard switched off, until the next start.
    stopped_reason: Option<StopReason>,
}

impl Session {
    /// A new session with a freshly set timer.
    fn started(&self, result: Result<(), String>, countdown: Option<Countdown>) -> Self {
        Session {
            generation: self.generation + 1,
            ..Self::answered(result, countdown)
        }
    }

    /// The same session with a new OS request, e.g. after a mode change.
    /// The countdown carries on instead of starting over.
    fn renewed(&self, result: Result<(), String>) -> Self {
        Session {
            generation: self.generation,
            power: self.power,
            ..Self::answered(result, self.countdown)
        }
    }

    fn stopped(&self) -> Self {
        Session {
            generation: self.generation,
            ..Session::default()
        }
    }

    /// Switch off if session `generation` is still the running one and its timer
    /// has run out. Returns whether it did.
    fn expire(&mut self, generation: u64, now: u64) -> bool {
        if !self.time_is_up(generation, now) {
            return false;
        }
        *self = self.stopped();
        true
    }

    /// Take a battery reading made for session `generation`, and switch off if
    /// the guard says so. Returns why it switched off. A failed reading, or none
    /// because there is no battery, changes nothing, so the next good one is
    /// compared with the last good one.
    fn check_battery(
        &mut self,
        generation: u64,
        guard: BatteryGuard,
        reading: &Result<Option<Power>, String>,
    ) -> Option<StopReason> {
        let &Ok(Some(current)) = reading else {
            return None;
        };
        if !self.active || self.generation != generation {
            return None;
        }
        let reason = self
            .power
            .and_then(|previous| battery_should_stop(guard, previous, current));
        // What this reading could not tell is still known from the one before,
        // so a reading without the charger state cannot hide an unplug.
        self.power = Some(match self.power {
            Some(previous) => Power {
                on_battery: current.on_battery.or(previous.on_battery),
                percent: current.percent.or(previous.percent),
            },
            None => current,
        });
        if reason.is_some() {
            *self = Session {
                stopped_reason: reason,
                ..self.stopped()
            };
        }
        reason
    }

    /// Add up to 15 minutes to a running timer. Returns whether anything was added.
    fn extend(&mut self, now: u64) -> bool {
        let extended = self
            .countdown
            .filter(|_| self.active)
            .and_then(|c| c.extended(now, EXTEND_MS));
        if extended.is_some() {
            self.countdown = extended;
        }
        extended.is_some()
    }

    /// Whether session `generation` is still the running one and its timer has run out.
    fn time_is_up(&self, generation: u64, now: u64) -> bool {
        self.active
            && self.generation == generation
            && self.countdown.is_some_and(|c| now >= c.ends_at_ms)
    }

    /// The session once the OS has answered a keep-awake request.
    fn answered(result: Result<(), String>, countdown: Option<Countdown>) -> Self {
        match result {
            Ok(()) => Session {
                active: true,
                countdown,
                ..Session::default()
            },
            Err(error) => {
                eprintln!("keep awake failed: {error}");
                Session {
                    error: Some(error),
                    ..Session::default()
                }
            }
        }
    }
}

struct AppState {
    awake: Awake,
    /// Serialises start/stop so the OS request and `session` never disagree.
    op: Mutex<()>,
    session: Mutex<Session>,
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    autostart: Mutex<bool>,
    /// Why the global shortcut could not be registered, e.g. another app holds it.
    shortcut_error: Mutex<Option<String>>,
    /// A newer release found by the last check. Only installed when the user asks.
    update: Mutex<Option<Update>>,
    tray: Mutex<Option<tray::Tray>>,
    battery: Mutex<Battery>,
    /// Goes up when the battery guard setting changes, so a reading taken under
    /// the old setting is dropped.
    guard_revision: AtomicU64,
    /// Held while a battery reading is taken and used, so readings are used in
    /// the order they were taken.
    power_check: Mutex<()>,
}

/// Everything the window and tray need to draw themselves.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub active: bool,
    pub ends_at_ms: Option<u64>,
    pub total_ms: Option<u64>,
    pub error: Option<String>,
    pub mode: Mode,
    pub duration_min: u32,
    pub custom: Option<Custom>,
    pub use_custom: bool,
    pub language: Language,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub activate_on_login: bool,
    pub notify_when_done: bool,
    pub show_time_in_menu_bar: bool,
    pub shortcut: bool,
    pub battery_guard: BatteryGuard,
    pub battery: Battery,
    pub stopped_reason: Option<StopReason>,
    pub shortcut_error: Option<String>,
    /// Global shortcuts may never fire here, although registering them succeeds.
    pub shortcut_may_fail: bool,
    /// Version of a newer release, if one was found.
    pub update: Option<String>,
    pub platform: Platform,
    /// Whether the system draws glass behind the window. When it doesn't, the
    /// page paints a solid background.
    pub glass: bool,
    /// Which session this is, for the timer thread. The window does not need it.
    #[serde(skip)]
    generation: u64,
}

impl Snapshot {
    pub fn remaining_ms(&self) -> Option<u64> {
        self.ends_at_ms.map(|end| end.saturating_sub(now_ms()))
    }

    /// Whether "+15 min" would add anything right now.
    pub fn can_extend(&self) -> bool {
        match (self.active, self.ends_at_ms, self.total_ms) {
            (true, Some(ends_at_ms), Some(total_ms)) => Countdown {
                ends_at_ms,
                total_ms,
            }
            .extended(now_ms(), EXTEND_MS)
            .is_some(),
            _ => false,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Global shortcuts on Linux go through X11. A Wayland session accepts them
/// and then usually never delivers the key press.
fn on_wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Wall-clock time, so a timer still ends on schedule after the machine sleeps.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// When a timer of `duration_min` started at `now` runs out. Zero means no limit.
fn ends_at(now: u64, duration_min: u32) -> Option<u64> {
    (duration_min > 0).then(|| now + u64::from(duration_min) * 60_000)
}

/// The next moment after `now` when the clock shows `hour:minute`: today, or
/// tomorrow if that time has passed.
fn next_clock_time<Tz: TimeZone>(now: &DateTime<Tz>, hour: u32, minute: u32) -> u64 {
    let zone = now.timezone();
    let time = NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or(NaiveTime::MIN);
    let today = now.date_naive();
    for date in today.iter_days().take(3) {
        let local = date.and_time(time);
        let candidates = match zone.from_local_datetime(&local) {
            LocalResult::Single(at) => [Some(at), None],
            // When the clocks go back this time happens twice, and the second one
            // may still be ahead even if the first has passed.
            LocalResult::Ambiguous(first, second) => [Some(first), Some(second)],
            // The clock skips this time when daylight saving starts. Use the hour after.
            LocalResult::None => [
                zone.from_local_datetime(&(local + TimeDelta::hours(1)))
                    .earliest(),
                None,
            ],
        };
        if let Some(at) = candidates.into_iter().flatten().find(|at| at > now) {
            return at.timestamp_millis() as u64;
        }
    }
    // Not reachable with real time zones; a day from now is a safe answer.
    now.timestamp_millis() as u64 + 24 * 3_600_000
}

/// The timer the settings ask for, set at `now`.
fn countdown<Tz: TimeZone>(settings: &Settings, now: &DateTime<Tz>) -> Option<Countdown> {
    let now_ms = now.timestamp_millis() as u64;
    let ends_at_ms = match settings.custom {
        Some(Custom::Minutes { minutes }) if settings.use_custom => ends_at(now_ms, minutes)?,
        Some(Custom::Until { hour, minute }) if settings.use_custom => {
            next_clock_time(now, hour, minute)
        }
        _ => ends_at(now_ms, settings.duration_min)?,
    };
    Some(Countdown {
        ends_at_ms,
        total_ms: ends_at_ms.saturating_sub(now_ms),
    })
}

fn snapshot(app: &AppHandle) -> Snapshot {
    let state = app.state::<AppState>();
    let settings = lock(&state.settings).clone();
    let autostart = *lock(&state.autostart);
    let shortcut_error = lock(&state.shortcut_error).clone();
    let update = lock(&state.update).as_ref().map(|u| u.version.clone());
    let battery = *lock(&state.battery);
    let session = lock(&state.session);
    let snap = Snapshot {
        active: session.active,
        ends_at_ms: session.countdown.map(|c| c.ends_at_ms),
        total_ms: session.countdown.map(|c| c.total_ms),
        error: session.error.clone(),
        mode: settings.mode,
        duration_min: settings.duration_min,
        custom: settings.custom,
        use_custom: settings.use_custom,
        language: settings.language,
        close_to_tray: settings.close_to_tray,
        autostart,
        activate_on_login: settings.activate_on_login,
        notify_when_done: settings.notify_when_done,
        show_time_in_menu_bar: settings.show_time_in_menu_bar,
        shortcut: settings.shortcut,
        battery_guard: settings.battery_guard,
        battery,
        stopped_reason: session.stopped_reason,
        shortcut_error,
        shortcut_may_fail: on_wayland(),
        update,
        platform: appearance::PLATFORM,
        glass: appearance::glass(),
        generation: session.generation,
    };
    drop(session);
    snap
}

/// Send the current state to the window and the tray.
fn publish(app: &AppHandle) -> Snapshot {
    let snap = snapshot(app);
    let _ = app.emit(EVENT_STATE, &snap);
    refresh_tray(app);
    snap
}

/// Bring the tray up to date. It reads the state when the main thread gets to
/// it, so a snapshot taken earlier on another thread can never overwrite a newer one.
fn refresh_tray(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let snap = snapshot(&handle);
        let state = handle.state::<AppState>();
        let mut tray = lock(&state.tray);
        if let Some(tray) = tray.as_mut() {
            tray.sync(&handle, &snap);
        }
    });
}

fn is_active(app: &AppHandle) -> bool {
    lock(&app.state::<AppState>().session).active
}

/// Ask the OS to keep the machine awake with the current mode and timer.
/// The session only reports "active" once the OS has accepted the request.
fn start(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    start_locked(&state);
}

/// `start` for a caller that already holds `op`.
fn start_locked(state: &AppState) {
    let settings = lock(&state.settings).clone();
    let result = state.awake.acquire(settings.mode);
    // The battery guard compares later readings with this one.
    let reading = (settings.battery_guard != BatteryGuard::Off).then(power::read);
    if let Some(reading) = &reading {
        *lock(&state.battery) = Battery::of(reading);
    }
    let mut session = lock(&state.session);
    *session = session.started(result, countdown(&settings, &Local::now()));
    if session.active {
        session.power = reading.and_then(|r| r.ok().flatten());
    }
}

/// Hand the OS a request for the current mode, keeping the running timer.
/// Does nothing when keep-awake is off.
fn renew(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    if !lock(&state.session).active {
        return;
    }
    let mode = lock(&state.settings).mode;
    let result = state.awake.acquire(mode);
    let mut session = lock(&state.session);
    *session = session.renewed(result);
}

fn stop(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    stop_locked(&state);
}

/// `stop` for a caller that already holds `op`.
fn stop_locked(state: &AppState) {
    state.awake.release();
    let mut session = lock(&state.session);
    *session = session.stopped();
}

/// Switch off if on, on if off. Decides under the lock, so two quick presses
/// always cancel out.
fn toggle(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    let active = lock(&state.session).active;
    if active {
        stop_locked(&state);
    } else {
        start_locked(&state);
    }
}

/// Switch off if the timer of session `generation` has run out. The timer thread
/// looked without the lock, so check again: the user may have added time or
/// started over since. Returns whether it switched off.
fn stop_if_time_is_up(app: &AppHandle, generation: u64) -> bool {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    let expired = lock(&state.session).expire(generation, now_ms());
    if expired {
        state.awake.release();
    }
    expired
}

/// Read the battery and let the guard switch off if it should. Reads without
/// holding `op`, so the reading is dropped if the session or the guard setting
/// changed meanwhile. A failed reading changes nothing. With `wait` false, does
/// nothing while another reading is under way.
fn check_power(app: &AppHandle, wait: bool) {
    let state = app.state::<AppState>();
    let _check = if wait {
        lock(&state.power_check)
    } else {
        match state.power_check.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        }
    };
    let generation = lock(&state.session).generation;
    let revision = state.guard_revision.load(Ordering::SeqCst);
    let reading = power::read();
    if let Err(e) = &reading {
        eprintln!("could not read the battery: {e}");
    }
    let reason = {
        let _op = lock(&state.op);
        let mut session = lock(&state.session);
        // A start since then took a newer reading of its own.
        if session.generation != generation
            || state.guard_revision.load(Ordering::SeqCst) != revision
        {
            return;
        }
        *lock(&state.battery) = Battery::of(&reading);
        let guard = lock(&state.settings).battery_guard;
        let reason = session.check_battery(generation, guard, &reading);
        if reason.is_some() {
            state.awake.release();
        }
        reason
    };
    if let Some(reason) = reason {
        publish(app);
        notify_off(
            app,
            match reason {
                StopReason::Unplugged => Text::Unplugged,
                StopReason::LowBattery => Text::LowBattery,
            },
        );
    }
}

/// Change the battery guard. The next reading starts a fresh comparison.
fn select_battery_guard(app: &AppHandle, guard: BatteryGuard) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    update_settings(app, |s| s.battery_guard = guard);
    state.guard_revision.fetch_add(1, Ordering::SeqCst);
    lock(&state.session).power = None;
}

/// Add up to 15 minutes to the running timer.
fn extend(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    lock(&state.session).extend(now_ms());
}

fn update_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) {
    let state = app.state::<AppState>();
    let mut settings = lock(&state.settings);
    change(&mut settings);
    if let Err(e) = settings::save(&state.settings_path, &settings) {
        eprintln!("could not save settings: {e}");
    }
}

/// Change the timer. A running countdown starts over with the new time.
fn select_timer(app: &AppHandle, change: impl FnOnce(&mut Settings)) {
    let state = app.state::<AppState>();
    let _op = lock(&state.op);
    update_settings(app, change);
    let settings = lock(&state.settings).clone();
    let mut session = lock(&state.session);
    if session.active {
        session.countdown = countdown(&settings, &Local::now());
    }
}

fn select_duration(app: &AppHandle, minutes: u32) -> Result<(), String> {
    if !DURATIONS.contains(&minutes) {
        return Err(format!("unsupported duration: {minutes}"));
    }
    select_timer(app, |s| {
        s.duration_min = minutes;
        s.use_custom = false;
    });
    Ok(())
}

fn select_custom(app: &AppHandle, custom: Custom) -> Result<(), String> {
    if !custom.is_valid() {
        return Err(format!("unsupported custom time: {custom:?}"));
    }
    select_timer(app, |s| {
        s.custom = Some(custom);
        s.use_custom = true;
    });
    Ok(())
}

/// Tell the user that keep-awake switched itself off, and why, if they want to know.
fn notify_off(app: &AppHandle, why: Text) {
    notify_if_wanted(app, why);
}

/// Show `text` as a notification if the user wants notifications.
fn notify_if_wanted(app: &AppHandle, text: Text) {
    let settings = lock(&app.state::<AppState>().settings).clone();
    if settings.notify_when_done {
        notify(app, i18n::text(settings.language, text));
    }
}

/// Shows a notification. Returns whether the system took it.
fn notify(app: &AppHandle, body: &str) -> bool {
    let shown = app
        .notification()
        .builder()
        .title("KeepAwake")
        .body(body)
        .show();
    if let Err(e) = &shown {
        eprintln!("could not show the notification: {e}");
    }
    shown.is_ok()
}

/// Whether to announce this version: once each, and only to users who want notifications.
fn should_announce(settings: &Settings, version: &str) -> bool {
    settings.notify_when_done && settings.announced_update.as_deref() != Some(version)
}

/// Remember that the user knows about the update found, so it is not announced again.
fn mark_update_seen(app: &AppHandle) -> Option<String> {
    let state = app.state::<AppState>();
    let version = lock(&state.update).as_ref().map(|u| u.version.clone())?;
    if lock(&state.settings).announced_update.as_deref() != Some(&version) {
        update_settings(app, |s| s.announced_update = Some(version.clone()));
    }
    Some(version)
}

fn window_in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
}

/// Tell the user once about each newer release the background check finds.
/// A user looking at the window already sees it there.
fn announce_update(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(version) = lock(&state.update).as_ref().map(|u| u.version.clone()) else {
        return;
    };
    let settings = lock(&state.settings).clone();
    if !should_announce(&settings, &version) {
        return;
    }
    // A notification the system refused is tried again at the next check.
    if window_in_front(app) || notify(app, &i18n::update_ready(settings.language, &version)) {
        mark_update_seen(app);
    }
}

/// When to check next, after a check that worked or failed.
fn next_update_check(now: SystemTime, worked: bool) -> SystemTime {
    now + if worked {
        UPDATE_CHECK_INTERVAL
    } else {
        UPDATE_RETRY
    }
}

/// Whether the next update check is due. A wait longer than any the thread
/// schedules means the clock was set back, so it checks now instead.
fn update_due(now: SystemTime, next: SystemTime) -> bool {
    match next.duration_since(now) {
        Ok(wait) => wait.is_zero() || wait > UPDATE_CHECK_INTERVAL,
        Err(_) => true,
    }
}

/// Looks for an update soon after launch, then once a day while the app runs.
/// It goes by the wall clock, so a computer that slept through the day checks
/// soon after it wakes. Never installs anything.
fn spawn_update_checks(app: AppHandle) {
    std::thread::Builder::new()
        .name("updates".into())
        .spawn(move || {
            std::thread::sleep(UPDATE_CHECK_DELAY);
            let mut next = SystemTime::now();
            loop {
                let now = SystemTime::now();
                if update_due(now, next) {
                    let result = tauri::async_runtime::block_on(check_for_update(&app));
                    next = next_update_check(now, result.is_ok());
                    match result {
                        Ok(()) => {
                            publish(&app);
                            announce_update(&app);
                        }
                        Err(e) => eprintln!("could not check for updates: {e}"),
                    }
                }
                std::thread::sleep(UPDATE_TICK);
            }
        })
        .expect("failed to start the update thread");
}

/// Cmd+Option+K on macOS, Ctrl+Alt+K elsewhere.
fn toggle_shortcut() -> Shortcut {
    #[cfg(target_os = "macos")]
    let modifiers = Modifiers::SUPER | Modifiers::ALT;
    #[cfg(not(target_os = "macos"))]
    let modifiers = Modifiers::CONTROL | Modifiers::ALT;
    Shortcut::new(Some(modifiers), Code::KeyK)
}

/// Register or drop the global shortcut to match the setting. If another app
/// already holds the keys, the window shows why instead of failing.
/// Blocks on the main thread, so never call it from there or with a lock held.
fn apply_shortcut(app: &AppHandle) {
    let wanted = lock(&app.state::<AppState>().settings).shortcut;
    let shortcuts = app.global_shortcut();
    let shortcut = toggle_shortcut();
    let result = match (wanted, shortcuts.is_registered(shortcut)) {
        (true, false) => shortcuts.register(shortcut),
        (false, true) => shortcuts.unregister(shortcut),
        _ => Ok(()),
    };
    let error = result.err().map(|e| e.to_string());
    if let Some(e) = &error {
        eprintln!("could not set up the shortcut: {e}");
    }
    *lock(&app.state::<AppState>().shortcut_error) = error;
}

/// Look for a newer release. Never installs anything by itself.
async fn check_for_update(app: &AppHandle) -> Result<(), String> {
    let update = app
        .updater_builder()
        .timeout(UPDATE_CHECK_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .map(|mut update| {
            // The check's short limit would cut a slow download off.
            update.timeout = Some(UPDATE_DOWNLOAD_TIMEOUT);
            update
        });
    *lock(&app.state::<AppState>().update) = update;
    Ok(())
}

fn show_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        let _ = app.show();
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn hide_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    // A hidden tray app should not keep a Dock icon.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

fn quit(app: &AppHandle) {
    stop(app);
    app.exit(0);
}

/// Switch keep-awake on after a launch at login, if the user asked for that,
/// with the mode and timer they last picked. A refused request is tried again
/// a few times, unless the user has done something in the meantime: started
/// or stopped it themselves, which clears the error or starts a new session.
fn activate_at_login(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings = lock(&state.settings).clone();
    // `--hidden` from anywhere but the login item, e.g. typed by hand.
    if !*lock(&state.autostart) {
        eprintln!("turn on at login: skipped (launch at login is off)");
        return;
    }
    let power = if settings.battery_guard == BatteryGuard::Off {
        None
    } else {
        power::read().ok().flatten()
    };
    if let Some(skip) = login_skip(&settings, power, &Local::now()) {
        eprintln!("turn on at login: skipped ({skip:?})");
        if let Some(text) = skip.text() {
            notify_if_wanted(app, text);
        }
        return;
    }
    eprintln!("turn on at login: trying");
    let mut tried: Option<u64> = None;
    for attempt in 0..LOGIN_START_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(LOGIN_START_RETRY);
        }
        let started = {
            let _op = lock(&state.op);
            {
                let session = lock(&state.session);
                let untouched = match tried {
                    None => !session.active,
                    Some(generation) => session.generation == generation && session.error.is_some(),
                };
                if !untouched {
                    return;
                }
            }
            start_locked(&state);
            let session = lock(&state.session);
            tried = Some(session.generation);
            session.active
        };
        publish(app);
        if started {
            eprintln!("turn on at login: on");
            return;
        }
    }
    eprintln!("turn on at login: refused");
    notify_if_wanted(app, Text::LoginFailed);
}

/// Run tray actions off the main thread so a slow OS call never freezes the menu bar.
fn in_background(app: &AppHandle, job: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || job(&app));
}

pub(crate) fn toggle_in_background(app: &AppHandle) {
    in_background(app, |app| {
        toggle(app);
        publish(app);
    });
}

pub(crate) fn on_menu(app: &AppHandle, id: &str) {
    match id {
        tray::MENU_TOGGLE => toggle_in_background(app),
        tray::MENU_EXTEND => in_background(app, |app| {
            extend(app);
            publish(app);
        }),
        tray::MENU_OPEN => show_window(app),
        // Settings shows the update and its Install button.
        tray::MENU_SETTINGS | tray::MENU_UPDATE => {
            show_window(app);
            let _ = app.emit(EVENT_SHOW_SETTINGS, ());
        }
        tray::MENU_CUSTOM => {
            // The menu ticks a check item when it is clicked. Put the tick back
            // until a time is actually picked.
            refresh_tray(app);
            show_window(app);
            let _ = app.emit(EVENT_SHOW_CUSTOM, ());
        }
        tray::MENU_QUIT => quit(app),
        other => {
            let Some(minutes) = other
                .strip_prefix(tray::MENU_DURATION_PREFIX)
                .and_then(|m| m.parse::<u32>().ok())
            else {
                return;
            };
            // Picking a time from the tray also switches keep-awake on.
            in_background(app, move |app| {
                if select_duration(app, minutes).is_ok() && !is_active(app) {
                    start(app);
                }
                publish(app);
            });
        }
    }
}

fn spawn_timer(app: AppHandle) {
    std::thread::Builder::new()
        .name("timer".into())
        .spawn(move || {
            let mut next_power_check = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let snap = snapshot(&app);
                // Off the timer thread, so a slow battery reading never holds up the countdown.
                if snap.active
                    && snap.battery_guard != BatteryGuard::Off
                    && Instant::now() >= next_power_check
                {
                    next_power_check = Instant::now() + POWER_CHECK_INTERVAL;
                    in_background(&app, |app| check_power(app, false));
                }
                match snap.ends_at_ms {
                    Some(end) if snap.active && now_ms() >= end => {
                        // Whoever added time or started over has already published.
                        if stop_if_time_is_up(&app, snap.generation) {
                            publish(&app);
                            notify_off(&app, Text::TimeUp);
                        }
                    }
                    // Keep the countdown in the tray menu ticking.
                    Some(_) if snap.active => refresh_tray(&app),
                    _ => {}
                }
            }
        })
        .expect("failed to start the timer thread");
}

// ---- commands called from the window ----

#[tauri::command]
async fn get_state(app: AppHandle) -> Snapshot {
    snapshot(&app)
}

#[tauri::command]
async fn set_active(app: AppHandle, active: bool) -> Snapshot {
    if active {
        start(&app);
    } else {
        stop(&app);
    }
    publish(&app)
}

#[tauri::command]
async fn set_duration(app: AppHandle, minutes: u32) -> Result<Snapshot, String> {
    select_duration(&app, minutes)?;
    Ok(publish(&app))
}

#[tauri::command]
async fn set_custom(app: AppHandle, custom: Custom) -> Result<Snapshot, String> {
    select_custom(&app, custom)?;
    Ok(publish(&app))
}

#[tauri::command]
async fn extend_timer(app: AppHandle) -> Snapshot {
    extend(&app);
    publish(&app)
}

#[tauri::command]
async fn set_mode(app: AppHandle, mode: Mode) -> Snapshot {
    update_settings(&app, |s| s.mode = mode);
    renew(&app);
    publish(&app)
}

#[tauri::command]
async fn set_language(app: AppHandle, language: Language) -> Snapshot {
    update_settings(&app, |s| s.language = language);
    publish(&app)
}

#[tauri::command]
async fn set_close_to_tray(app: AppHandle, enabled: bool) -> Snapshot {
    update_settings(&app, |s| s.close_to_tray = enabled);
    publish(&app)
}

#[tauri::command]
async fn set_notify_when_done(app: AppHandle, enabled: bool) -> Snapshot {
    update_settings(&app, |s| s.notify_when_done = enabled);
    publish(&app)
}

#[tauri::command]
async fn set_show_time_in_menu_bar(app: AppHandle, enabled: bool) -> Snapshot {
    update_settings(&app, |s| s.show_time_in_menu_bar = enabled);
    publish(&app)
}

#[tauri::command]
async fn set_shortcut(app: AppHandle, enabled: bool) -> Snapshot {
    update_settings(&app, |s| s.shortcut = enabled);
    apply_shortcut(&app);
    publish(&app)
}

#[tauri::command]
async fn set_battery_guard(app: AppHandle, guard: BatteryGuard) -> Snapshot {
    select_battery_guard(&app, guard);
    check_power(&app, true);
    publish(&app)
}

/// Look at the battery again, e.g. when Settings opens.
#[tauri::command]
async fn refresh_battery(app: AppHandle) -> Snapshot {
    check_power(&app, true);
    publish(&app)
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Snapshot, String> {
    let checked = check_for_update(&app).await;
    // Settings is open and shows the update, even one found earlier when
    // this check fails, so no notification is needed for it.
    mark_update_seen(&app);
    checked?;
    Ok(publish(&app))
}

/// Download, verify and install the update found by the last check, then restart.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let update = lock(&app.state::<AppState>().update)
        .clone()
        .ok_or("no update to install")?;
    // Written first: on Windows the installer quits the app and starts the new
    // version itself, so nothing after `download_and_install` runs there.
    let marker = update_marker_path(&app);
    if let Err(e) = fs::write(&marker, now_ms().to_string()) {
        eprintln!("could not mark the update: {e}");
    }
    if let Err(e) = update.download_and_install(|_, _| {}, || {}).await {
        let _ = fs::remove_file(&marker);
        return Err(e.to_string());
    }
    stop(&app);
    app.restart();
}

fn update_marker_path(app: &AppHandle) -> PathBuf {
    app.state::<AppState>()
        .settings_path
        .with_file_name(UPDATE_MARKER)
}

#[tauri::command]
async fn set_autostart(app: AppHandle, enabled: bool) -> Result<Snapshot, String> {
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|e| e.to_string())?;
    *lock(&app.state::<AppState>().autostart) = launcher.is_enabled().unwrap_or(enabled);
    Ok(publish(&app))
}

#[tauri::command]
async fn set_activate_on_login(app: AppHandle, enabled: bool) -> Snapshot {
    update_settings(&app, |s| s.activate_on_login = enabled);
    publish(&app)
}

#[tauri::command]
fn hide_to_tray(app: AppHandle) {
    hide_window(&app);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    quit(&app);
}

pub fn run() {
    tauri::Builder::default()
        // Must be registered first: a second launch just shows the running window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app)
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN_ARG]),
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle_in_background(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            let settings = settings::load(&settings_path);
            let autostart = app.autolaunch().is_enabled().unwrap_or(false);
            app.manage(AppState {
                awake: Awake::spawn(),
                op: Mutex::new(()),
                session: Mutex::new(Session::default()),
                settings: Mutex::new(settings),
                settings_path,
                autostart: Mutex::new(autostart),
                shortcut_error: Mutex::new(None),
                update: Mutex::new(None),
                tray: Mutex::new(None),
                battery: Mutex::new(Battery::Unknown),
                guard_revision: AtomicU64::new(0),
                power_check: Mutex::new(()),
            });

            appearance::refresh();
            let handle = app.handle().clone();
            let tray = tray::Tray::new(&handle, &snapshot(&handle))?;
            *lock(&app.state::<AppState>().tray) = Some(tray);
            spawn_timer(handle.clone());
            in_background(&handle, |app| {
                apply_shortcut(app);
                check_power(app, true);
                publish(app);
            });
            spawn_update_checks(handle.clone());

            // Read on every launch, so a mark never outlives the launch it was for.
            let after_update = take_update_marker(&update_marker_path(&handle), now_ms());
            if std::env::args().any(|arg| arg == HIDDEN_ARG) {
                hide_window(&handle);
                if !after_update {
                    in_background(&handle, activate_at_login);
                }
            } else {
                show_window(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let close_to_tray = lock(&window.state::<AppState>().settings).close_to_tray;
                if close_to_tray {
                    api.prevent_close();
                    hide_window(window.app_handle());
                }
            }
            // "Reduce transparency" may have changed while the window was away.
            WindowEvent::Focused(true) if appearance::refresh() => {
                publish(window.app_handle());
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            set_active,
            set_duration,
            set_custom,
            extend_timer,
            set_mode,
            set_language,
            set_close_to_tray,
            set_autostart,
            set_activate_on_login,
            set_notify_when_done,
            set_show_time_in_menu_bar,
            set_shortcut,
            set_battery_guard,
            refresh_battery,
            check_update,
            install_update,
            hide_to_tray,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building KeepAwake")
        .run(|app, event| match event {
            // Hand the power request back before the process goes away.
            RunEvent::Exit => app.state::<AppState>().awake.release(),
            #[cfg(target_os = "macos")]
            RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } => show_window(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    const NOW: u64 = 1_000_000;

    /// A fixed countdown of `minutes`, as a preset would set it at `NOW`.
    fn minutes(minutes: u32) -> Option<Countdown> {
        ends_at(NOW, minutes).map(|ends_at_ms| Countdown {
            ends_at_ms,
            total_ms: ends_at_ms - NOW,
        })
    }

    /// 2026-10-26 at `h:m:s` in UTC+7.
    fn at(h: u32, m: u32, s: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(7 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 10, 26, h, m, s)
            .unwrap()
    }

    fn ms(time: DateTime<FixedOffset>) -> u64 {
        time.timestamp_millis() as u64
    }

    fn with_custom(custom: Custom) -> Settings {
        Settings {
            custom: Some(custom),
            use_custom: true,
            ..Settings::default()
        }
    }

    #[test]
    fn timer_ends_after_the_chosen_minutes() {
        assert_eq!(ends_at(NOW, 15), Some(NOW + 15 * 60_000));
        assert_eq!(ends_at(NOW, 0), None, "zero means no limit");
    }

    #[test]
    fn starting_begins_a_new_countdown() {
        let session = Session::default().started(Ok(()), minutes(60));
        assert!(session.active);
        assert_eq!(
            session.countdown,
            Some(Countdown {
                ends_at_ms: NOW + 60 * 60_000,
                total_ms: 60 * 60_000,
            })
        );
        assert_eq!(session.error, None);
    }

    #[test]
    fn renewing_keeps_the_countdown() {
        let session = Session::default().started(Ok(()), minutes(30));
        let renewed = session.renewed(Ok(()));
        assert!(renewed.active);
        assert_eq!(renewed.countdown, session.countdown);

        let unlimited = Session::default()
            .started(Ok(()), minutes(0))
            .renewed(Ok(()));
        assert!(unlimited.active);
        assert_eq!(unlimited.countdown, None);
    }

    #[test]
    fn a_refused_request_switches_off() {
        let session = Session::default().started(Ok(()), minutes(30));
        let refused = session.renewed(Err("denied".into()));
        assert!(!refused.active);
        assert_eq!(refused.countdown, None);
        assert_eq!(refused.error.as_deref(), Some("denied"));

        let refused = Session::default().started(Err("denied".into()), minutes(30));
        assert!(!refused.active);
        assert_eq!(refused.countdown, None);
    }

    #[test]
    fn each_start_is_a_new_session() {
        let first = Session::default().started(Ok(()), minutes(30));
        assert_eq!(first.generation, 1);
        assert_eq!(
            first.renewed(Ok(())).generation,
            1,
            "a mode change keeps it"
        );
        let stopped = first.stopped();
        assert!(!stopped.active);
        assert_eq!(stopped.generation, 1, "stopping never resets the count");
        assert_eq!(stopped.started(Ok(()), minutes(30)).generation, 2);
    }

    #[test]
    fn time_is_up_only_for_the_session_that_ran_out() {
        let session = Session::default().started(Ok(()), minutes(30));
        let end = NOW + 30 * 60_000;
        assert!(!session.time_is_up(1, end - 1));
        assert!(session.time_is_up(1, end));
        assert!(!Session::default()
            .started(Ok(()), minutes(0))
            .time_is_up(1, end));
        assert!(!session.stopped().time_is_up(1, end));
    }

    #[test]
    fn expiring_switches_off_once() {
        let mut session = Session::default().started(Ok(()), minutes(30));
        let end = NOW + 30 * 60_000;
        assert!(session.expire(1, end));
        assert!(!session.active);
        assert_eq!(session.generation, 1);
        assert!(
            !session.expire(1, end),
            "already off: no second notification"
        );
    }

    #[test]
    fn a_late_stop_spares_a_timer_that_was_extended() {
        // The timer thread sees session 1 run out...
        let mut session = Session::default().started(Ok(()), minutes(30));
        let end = NOW + 30 * 60_000;
        assert!(session.time_is_up(1, end));
        // ...the user adds 15 minutes before it gets the lock...
        assert!(session.extend(end - 1));
        // ...so the timer thread must leave it running, and not say time is up.
        assert!(!session.expire(1, end));
        assert!(session.active);
    }

    #[test]
    fn a_late_stop_spares_a_session_started_again() {
        let session = Session::default().started(Ok(()), minutes(30));
        let end = NOW + 30 * 60_000;
        assert!(session.time_is_up(1, end));
        // The user switches off and on again before the timer thread gets the lock.
        let mut again = session.stopped().started(Ok(()), minutes(15));
        assert!(!again.expire(1, end), "the old decision is about session 1");
        assert!(again.active);
        assert_eq!(again.generation, 2);
    }

    #[test]
    fn extending_does_nothing_without_a_running_timer() {
        let mut off = Session::default();
        assert!(!off.extend(NOW));
        assert_eq!(off.countdown, None);

        let mut unlimited = Session::default().started(Ok(()), minutes(0));
        assert!(!unlimited.extend(NOW));
        assert_eq!(unlimited.countdown, None);

        let mut finished = Session::default().started(Ok(()), minutes(30));
        let before = finished.countdown;
        assert!(!finished.extend(NOW + 30 * 60_000));
        assert_eq!(finished.countdown, before);
    }

    #[test]
    fn extending_adds_fifteen_minutes() {
        let countdown = minutes(30).unwrap();
        assert_eq!(
            countdown.extended(NOW + 60_000, EXTEND_MS),
            Some(Countdown {
                ends_at_ms: NOW + 45 * 60_000,
                total_ms: 45 * 60_000,
            })
        );
    }

    #[test]
    fn extending_stops_at_a_day_left() {
        let countdown = Countdown {
            ends_at_ms: NOW + 23 * 3_600_000 + 50 * 60_000,
            total_ms: 23 * 3_600_000 + 50 * 60_000,
        };
        let extended = countdown.extended(NOW, EXTEND_MS).unwrap();
        assert_eq!(extended.ends_at_ms, NOW + MAX_REMAINING_MS);
        assert_eq!(
            extended.total_ms, MAX_REMAINING_MS,
            "counts only what was added"
        );
        assert_eq!(
            extended.extended(NOW, EXTEND_MS),
            None,
            "already a day left"
        );
    }

    #[test]
    fn extending_never_shortens_a_longer_timer() {
        // "Until" across the night the clocks go back can be 24h59 away.
        let countdown = Countdown {
            ends_at_ms: NOW + 24 * 3_600_000 + 59 * 60_000,
            total_ms: 24 * 3_600_000 + 59 * 60_000,
        };
        assert_eq!(countdown.extended(NOW, EXTEND_MS), None);
    }

    #[test]
    fn a_finished_timer_cannot_be_extended() {
        let countdown = minutes(30).unwrap();
        assert_eq!(countdown.extended(countdown.ends_at_ms, EXTEND_MS), None);
    }

    #[test]
    fn until_a_later_time_ends_today() {
        let now = at(10, 0, 0);
        assert_eq!(next_clock_time(&now, 18, 30), ms(at(18, 30, 0)));
        assert_eq!(next_clock_time(&at(18, 29, 30), 18, 30), ms(at(18, 30, 0)));
    }

    #[test]
    fn until_a_past_time_ends_tomorrow() {
        let tomorrow = ms(at(18, 30, 0)) + 24 * 3_600_000;
        assert_eq!(next_clock_time(&at(19, 0, 0), 18, 30), tomorrow);
        assert_eq!(
            next_clock_time(&at(18, 30, 0), 18, 30),
            tomorrow,
            "the time right now has passed"
        );
        assert_eq!(
            next_clock_time(&at(23, 59, 0), 0, 0),
            ms(at(23, 59, 0)) + 60_000,
            "midnight is tomorrow"
        );
    }

    #[test]
    fn until_handles_daylight_saving_changes() {
        use chrono_tz::Europe::Berlin;
        // 29 March 2026: Berlin clocks jump from 02:00 to 03:00, so 02:30 never happens.
        let night = Berlin.with_ymd_and_hms(2026, 3, 29, 1, 0, 0).unwrap();
        let end = next_clock_time(&night, 2, 30);
        let three_thirty = Berlin.with_ymd_and_hms(2026, 3, 29, 3, 30, 0).unwrap();
        assert_eq!(end, three_thirty.timestamp_millis() as u64);

        // 25 October 2026: 02:30 happens twice. The first one counts.
        let night = Berlin.with_ymd_and_hms(2026, 10, 25, 1, 0, 0).unwrap();
        let end = next_clock_time(&night, 2, 30);
        assert_eq!(end, night.timestamp_millis() as u64 + 90 * 60_000);

        // Same night, between the two 02:30s: the second one is still ahead tonight.
        let first_pass = Berlin
            .with_ymd_and_hms(2026, 10, 25, 2, 45, 0)
            .earliest()
            .unwrap();
        let end = next_clock_time(&first_pass, 2, 30);
        assert_eq!(end, first_pass.timestamp_millis() as u64 + 45 * 60_000);
        // After the second 02:30 has also passed, it is tomorrow's.
        let second_pass = Berlin
            .with_ymd_and_hms(2026, 10, 25, 2, 45, 0)
            .latest()
            .unwrap();
        let tomorrow = Berlin.with_ymd_and_hms(2026, 10, 26, 2, 30, 0).unwrap();
        assert_eq!(
            next_clock_time(&second_pass, 2, 30),
            tomorrow.timestamp_millis() as u64
        );
    }

    #[test]
    fn countdown_follows_the_chosen_timer() {
        let now = at(10, 0, 0);
        let preset = Settings {
            duration_min: 30,
            ..Settings::default()
        };
        assert_eq!(
            countdown(&preset, &now),
            Some(Countdown {
                ends_at_ms: ms(now) + 30 * 60_000,
                total_ms: 30 * 60_000,
            })
        );

        let no_limit = Settings {
            duration_min: 0,
            ..Settings::default()
        };
        assert_eq!(countdown(&no_limit, &now), None);

        let custom = with_custom(Custom::Minutes { minutes: 45 });
        assert_eq!(
            countdown(&custom, &now).map(|c| c.total_ms),
            Some(45 * 60_000)
        );

        let until = with_custom(Custom::Until {
            hour: 12,
            minute: 15,
        });
        assert_eq!(
            countdown(&until, &now),
            Some(Countdown {
                ends_at_ms: ms(at(12, 15, 0)),
                total_ms: (2 * 60 + 15) * 60_000,
            })
        );
    }

    #[test]
    fn a_saved_custom_time_is_ignored_while_a_preset_is_chosen() {
        let now = at(10, 0, 0);
        let settings = Settings {
            duration_min: 15,
            use_custom: false,
            ..with_custom(Custom::Until {
                hour: 18,
                minute: 0,
            })
        };
        assert_eq!(
            countdown(&settings, &now).map(|c| c.total_ms),
            Some(15 * 60_000)
        );
    }

    // ---- battery guard ----

    fn plugged(percent: u8) -> Power {
        Power {
            on_battery: Some(false),
            percent: Some(percent),
        }
    }

    fn battery(percent: u8) -> Power {
        Power {
            on_battery: Some(true),
            percent: Some(percent),
        }
    }

    fn ok(power: Power) -> Result<Option<Power>, String> {
        Ok(Some(power))
    }

    /// Feeds `readings` to a session started with the first one, and returns
    /// why it switched off, if it did, with the reading that did it.
    fn run(guard: BatteryGuard, readings: &[Power]) -> Option<(StopReason, usize)> {
        let mut session = Session::default().started(Ok(()), None);
        session.power = Some(readings[0]);
        for (i, &reading) in readings.iter().enumerate().skip(1) {
            if let Some(reason) = session.check_battery(session.generation, guard, &ok(reading)) {
                assert!(!session.active);
                assert_eq!(session.stopped_reason, Some(reason));
                return Some((reason, i));
            }
        }
        assert!(session.active);
        None
    }

    /// Whether a launch at login at noon would switch keep-awake on.
    fn should_activate_at_login(settings: &Settings, power: Option<Power>) -> bool {
        login_skip(settings, power, &at(12, 0, 0)).is_none()
    }

    #[test]
    fn login_start_needs_the_setting() {
        let off = Settings::default();
        assert!(!off.activate_on_login, "off by default");
        assert!(!should_activate_at_login(&off, None));
        assert!(!should_activate_at_login(&off, Some(plugged(100))));
        assert_eq!(
            login_skip(&off, None, &at(12, 0, 0)),
            Some(LoginSkip::NotAsked)
        );
        assert!(LoginSkip::NotAsked.text().is_none(), "no notification");

        let on = Settings {
            activate_on_login: true,
            ..Settings::default()
        };
        assert!(should_activate_at_login(&on, None));
        assert!(should_activate_at_login(&on, Some(battery(5))), "no guard");
    }

    #[test]
    fn login_start_respects_the_battery_guard() {
        use BatteryGuard::*;
        let with = |guard| Settings {
            activate_on_login: true,
            battery_guard: guard,
            ..Settings::default()
        };
        let unknown = Power {
            on_battery: None,
            percent: None,
        };

        assert!(should_activate_at_login(
            &with(Unplugged),
            Some(plugged(50))
        ));
        assert!(!should_activate_at_login(
            &with(Unplugged),
            Some(battery(90))
        ));
        assert!(should_activate_at_login(&with(Unplugged), Some(unknown)));
        assert!(should_activate_at_login(&with(Unplugged), None));

        assert!(should_activate_at_login(&with(Below20), Some(plugged(5))));
        assert!(should_activate_at_login(&with(Below20), Some(battery(20))));
        assert!(!should_activate_at_login(&with(Below20), Some(battery(19))));
        assert!(should_activate_at_login(&with(Below20), Some(unknown)));
        assert!(should_activate_at_login(&with(Below20), None));

        let now = at(12, 0, 0);
        assert_eq!(
            login_skip(&with(Unplugged), Some(battery(90)), &now),
            Some(LoginSkip::OnBattery)
        );
        assert_eq!(
            login_skip(&with(Below20), Some(battery(19)), &now),
            Some(LoginSkip::LowBattery)
        );
    }

    #[test]
    fn login_start_skips_an_until_time_that_just_passed() {
        let until = |hour, minute| Settings {
            activate_on_login: true,
            ..with_custom(Custom::Until { hour, minute })
        };
        // Until 18:00, logging in at 19:00: it would run until tomorrow.
        assert_eq!(
            login_skip(&until(18, 0), None, &at(19, 0, 0)),
            Some(LoginSkip::TimePassed)
        );
        // Until 18:00, logging in in the morning: today, as meant.
        assert_eq!(login_skip(&until(18, 0), None, &at(8, 0, 0)), None);
        // Until 00:30, logging in late in the evening: an hour and a half.
        assert_eq!(login_skip(&until(0, 30), None, &at(23, 0, 0)), None);
        // A saved "until" time is ignored while a preset is chosen.
        let preset = Settings {
            use_custom: false,
            ..until(18, 0)
        };
        assert_eq!(login_skip(&preset, None, &at(19, 0, 0)), None);
    }

    #[test]
    fn an_update_mark_counts_once_and_only_while_fresh() {
        let dir = std::env::temp_dir().join(format!("keepawake-marker-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(UPDATE_MARKER);
        let now = 1_000_000_000;

        assert!(!take_update_marker(&path, now), "no mark");

        fs::write(&path, (now - 60_000).to_string()).unwrap();
        assert!(take_update_marker(&path, now), "written a minute ago");
        assert!(!path.exists(), "removed");
        assert!(!take_update_marker(&path, now), "counts once");

        fs::write(&path, (now - UPDATE_MARKER_MAX_AGE_MS).to_string()).unwrap();
        assert!(!take_update_marker(&path, now), "too old");
        assert!(!path.exists(), "an old mark is removed too");

        fs::write(&path, "not a time").unwrap();
        assert!(!take_update_marker(&path, now));
        assert!(!path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unplugging_switches_off() {
        use BatteryGuard::*;
        assert_eq!(
            run(Unplugged, &[plugged(80), battery(80)]),
            Some((StopReason::Unplugged, 1))
        );
        assert_eq!(
            run(Unplugged, &[battery(80), plugged(80)]),
            None,
            "plugging in"
        );
        assert_eq!(run(Off, &[plugged(80), battery(80)]), None, "guard off");
        assert_eq!(
            run(Below20, &[plugged(80), battery(80)]),
            None,
            "unplugging above 20% is fine for the 20% guard"
        );
    }

    #[test]
    fn dropping_below_twenty_percent_on_battery_switches_off() {
        use BatteryGuard::Below20;
        assert_eq!(
            run(Below20, &[battery(21), battery(20), battery(19)]),
            Some((StopReason::LowBattery, 2))
        );
        assert_eq!(
            run(Below20, &[plugged(25), plugged(15)]),
            None,
            "the battery may drop while plugged in"
        );
        assert_eq!(
            run(Below20, &[plugged(15), battery(15)]),
            Some((StopReason::LowBattery, 1)),
            "unplugging when already low"
        );
    }

    #[test]
    fn starting_below_the_line_is_the_users_call() {
        use BatteryGuard::*;
        assert_eq!(run(Below20, &[battery(15), battery(14), battery(10)]), None);
        assert_eq!(run(Unplugged, &[battery(50), battery(40)]), None);
    }

    #[test]
    fn the_guard_compares_with_the_reading_just_before() {
        use BatteryGuard::*;
        assert_eq!(
            run(Unplugged, &[battery(60), plugged(61), battery(61)]),
            Some((StopReason::Unplugged, 2)),
            "on battery, plugged in, then unplugged again"
        );
        assert_eq!(
            run(
                Below20,
                &[
                    battery(15),
                    plugged(20),
                    plugged(25),
                    battery(25),
                    battery(19)
                ]
            ),
            Some((StopReason::LowBattery, 4)),
            "charged back above the line, then dropped again"
        );
    }

    #[test]
    fn readings_that_say_too_little_never_switch_off() {
        use BatteryGuard::*;
        let charger_only = |on_battery| Power {
            on_battery: Some(on_battery),
            percent: None,
        };
        assert_eq!(
            run(Unplugged, &[charger_only(false), charger_only(true)]),
            Some((StopReason::Unplugged, 1)),
            "the charger state is enough to see an unplug"
        );
        assert_eq!(
            run(Below20, &[charger_only(false), charger_only(true)]),
            None,
            "but not to see a low battery"
        );
        let unknown = Power {
            on_battery: None,
            percent: Some(5),
        };
        assert_eq!(run(Below20, &[battery(30), unknown]), None);
        assert_eq!(run(Unplugged, &[plugged(30), unknown]), None);
        assert_eq!(
            run(Unplugged, &[plugged(30), unknown, battery(30)]),
            Some((StopReason::Unplugged, 2)),
            "a reading without the charger state does not hide an unplug"
        );
        assert_eq!(
            run(Below20, &[battery(30), charger_only(true), battery(15)]),
            Some((StopReason::LowBattery, 2)),
            "nor does one without the charge hide a drop"
        );
    }

    #[test]
    fn a_failed_reading_keeps_the_last_good_one() {
        let mut session = Session::default().started(Ok(()), None);
        session.power = Some(plugged(50));
        let generation = session.generation;
        let guard = BatteryGuard::Unplugged;
        assert_eq!(
            session.check_battery(generation, guard, &Err("timed out".into())),
            None
        );
        assert_eq!(session.check_battery(generation, guard, &Ok(None)), None);
        assert_eq!(session.power, Some(plugged(50)));
        assert!(session.active, "a failed reading never switches off");
        assert_eq!(
            session.check_battery(generation, guard, &ok(battery(50))),
            Some(StopReason::Unplugged),
            "compared with the plugged-in reading from before the failures"
        );
    }

    #[test]
    fn without_a_first_reading_the_next_one_only_sets_the_baseline() {
        let mut session = Session::default().started(Ok(()), None);
        let generation = session.generation;
        assert_eq!(
            session.check_battery(generation, BatteryGuard::Unplugged, &ok(battery(50))),
            None
        );
        assert_eq!(session.power, Some(battery(50)));
        assert!(session.active);
    }

    #[test]
    fn a_reading_for_an_earlier_session_is_dropped() {
        let first = Session::default().started(Ok(()), None);
        let mut session = first.stopped().started(Ok(()), None);
        session.power = Some(plugged(50));
        assert_eq!(
            session.check_battery(first.generation, BatteryGuard::Unplugged, &ok(battery(50))),
            None
        );
        assert!(session.active);
        assert_eq!(session.power, Some(plugged(50)), "and not kept");

        let mut off = session.stopped();
        assert_eq!(
            off.check_battery(off.generation, BatteryGuard::Unplugged, &ok(battery(50))),
            None,
            "nothing to switch off"
        );
    }

    #[test]
    fn renewing_keeps_the_battery_reading_and_starting_clears_the_reason() {
        let mut session = Session::default().started(Ok(()), None);
        session.power = Some(plugged(50));
        assert_eq!(session.renewed(Ok(())).power, Some(plugged(50)));

        let generation = session.generation;
        session.check_battery(generation, BatteryGuard::Unplugged, &ok(battery(50)));
        assert_eq!(session.stopped_reason, Some(StopReason::Unplugged));
        let again = session.started(Ok(()), None);
        assert_eq!(again.stopped_reason, None);
        assert_eq!(
            again.power, None,
            "a reading never carries into a new session"
        );
        assert_eq!(
            session.stopped().stopped_reason,
            None,
            "switching off by hand clears it"
        );
    }

    #[test]
    fn each_update_is_announced_once() {
        let mut settings = Settings::default();
        assert!(should_announce(&settings, "1.2.1"));
        settings.announced_update = Some("1.2.1".into());
        assert!(!should_announce(&settings, "1.2.1"), "already told");
        assert!(
            should_announce(&settings, "1.3.0"),
            "a newer one is news again"
        );
        settings.notify_when_done = false;
        assert!(
            !should_announce(&settings, "1.3.0"),
            "notifications are off"
        );
    }

    #[test]
    fn a_failed_update_check_is_tried_again_sooner() {
        let now = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        assert_eq!(next_update_check(now, true), now + UPDATE_CHECK_INTERVAL);
        assert_eq!(next_update_check(now, false), now + UPDATE_RETRY);
        assert!(UPDATE_RETRY < UPDATE_CHECK_INTERVAL);
    }

    #[test]
    fn update_checks_follow_the_wall_clock() {
        let now = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let hour = Duration::from_secs(3600);
        assert!(update_due(now, now), "due on the dot");
        assert!(
            update_due(now, now - hour),
            "a computer that slept past it checks on waking"
        );
        assert!(!update_due(now, now + hour), "not yet");
        assert!(
            !update_due(now, now + UPDATE_CHECK_INTERVAL),
            "a full day away"
        );
        assert!(
            update_due(now, now + UPDATE_CHECK_INTERVAL + hour),
            "the clock was set back"
        );
    }
}
