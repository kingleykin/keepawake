//! Strings shown by the tray menu and notifications. The window has its own copy in `src/i18n.js`.

use serde::{Deserialize, Serialize};

use crate::settings::Custom;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Vi,
}

pub enum Text {
    KeepAwake,
    Open,
    Settings,
    Quit,
    Custom,
    AddTime,
    TimeUp,
    Unplugged,
    LowBattery,
    LoginOnBattery,
    LoginLowBattery,
    LoginTimePassed,
    LoginFailed,
}

pub fn text(lang: Language, key: Text) -> &'static str {
    use Language::*;
    use Text::*;
    match (lang, key) {
        (En, KeepAwake) => "Keep awake",
        (Vi, KeepAwake) => "Giữ thức",
        (En, Open) => "Open KeepAwake",
        (Vi, Open) => "Mở cửa sổ",
        (En, Settings) => "Settings…",
        (Vi, Settings) => "Cài đặt…",
        (En, Quit) => "Quit",
        (Vi, Quit) => "Thoát",
        (En, Custom) => "Custom…",
        (Vi, Custom) => "Tùy chỉnh…",
        (En, AddTime) => "Add 15 minutes",
        (Vi, AddTime) => "Thêm 15 phút",
        (En, TimeUp) => "KeepAwake is off, your computer may sleep again",
        (Vi, TimeUp) => "KeepAwake đã tắt, máy có thể ngủ lại",
        (En, Unplugged) => "KeepAwake switched off because the charger was unplugged",
        (Vi, Unplugged) => "KeepAwake đã tự tắt vì máy đã rút sạc",
        (En, LowBattery) => "KeepAwake switched off because the battery is below 20%",
        (Vi, LowBattery) => "KeepAwake đã tự tắt vì pin dưới 20%",
        (En, LoginOnBattery) => {
            "KeepAwake did not switch on at login because the computer is on battery"
        }
        (Vi, LoginOnBattery) => "KeepAwake không tự bật khi đăng nhập vì máy đang chạy pin",
        (En, LoginLowBattery) => {
            "KeepAwake did not switch on at login because the battery is below 20%"
        }
        (Vi, LoginLowBattery) => "KeepAwake không tự bật khi đăng nhập vì pin dưới 20%",
        (En, LoginTimePassed) => {
            "KeepAwake did not switch on at login because the time you picked has passed"
        }
        (Vi, LoginTimePassed) => "KeepAwake không tự bật khi đăng nhập vì đã qua giờ bạn chọn",
        (En, LoginFailed) => "KeepAwake could not switch on at login",
        (Vi, LoginFailed) => "KeepAwake không bật được khi đăng nhập",
    }
}

pub fn duration(lang: Language, minutes: u32) -> String {
    match (lang, minutes) {
        (Language::En, 0) => "Indefinitely".into(),
        (Language::Vi, 0) => "Vô thời hạn".into(),
        (Language::En, 1) => "1 minute".into(),
        (Language::En, 60) => "1 hour".into(),
        (Language::En, m) if m % 60 == 0 => format!("{} hours", m / 60),
        (Language::En, m) => format!("{m} minutes"),
        (Language::Vi, m) if m % 60 == 0 => format!("{} giờ", m / 60),
        (Language::Vi, m) => format!("{m} phút"),
    }
}

/// The tray menu item for a newer release.
pub fn update_item(lang: Language, version: &str) -> String {
    match lang {
        Language::En => format!("Update to {version}…"),
        Language::Vi => format!("Cập nhật lên {version}…"),
    }
}

/// The notification for a newer release.
pub fn update_ready(lang: Language, version: &str) -> String {
    match lang {
        Language::En => {
            format!("KeepAwake {version} is available. Install it from Settings or the tray menu.")
        }
        Language::Vi => {
            format!("Đã có KeepAwake {version}. Cập nhật trong Cài đặt hoặc menu khay.")
        }
    }
}

/// A custom time, e.g. "45 minutes" or "Until 18:30".
pub fn custom(lang: Language, custom: Custom) -> String {
    match (lang, custom) {
        (_, Custom::Minutes { minutes }) => duration(lang, minutes),
        (Language::En, Custom::Until { hour, minute }) => format!("Until {hour:02}:{minute:02}"),
        (Language::Vi, Custom::Until { hour, minute }) => format!("Đến {hour:02}:{minute:02}"),
    }
}

/// Status line at the top of the tray menu, also used as the tooltip.
pub fn status(lang: Language, active: bool, remaining_ms: Option<u64>, failed: bool) -> String {
    let state = match (lang, active, remaining_ms) {
        (Language::En, true, Some(ms)) => format!("On · {} left", clock(ms)),
        (Language::Vi, true, Some(ms)) => format!("Đang bật · còn {}", clock(ms)),
        (Language::En, true, None) => "On · no time limit".into(),
        (Language::Vi, true, None) => "Đang bật · không giới hạn".into(),
        (Language::En, false, _) if failed => "Couldn't keep awake".into(),
        (Language::Vi, false, _) if failed => "Không giữ thức được".into(),
        (Language::En, false, _) => "Off".into(),
        (Language::Vi, false, _) => "Đang tắt".into(),
    };
    format!("KeepAwake — {state}")
}

/// `1:29:58` above an hour, `29:58` below.
pub fn clock(ms: u64) -> String {
    let total = ms.div_ceil(1000);
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Time left next to the tray icon: `29m`, `1h05`. Rounds up to the minute, so
/// the last seconds still read `1m`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn menu_bar_time(ms: u64) -> String {
    let minutes = ms.div_ceil(60_000);
    if minutes < 60 {
        format!("{minutes}m")
    } else {
        format!("{}h{:02}", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_time_format() {
        assert_eq!(menu_bar_time(10_000), "1m");
        assert_eq!(menu_bar_time(59_000), "1m");
        assert_eq!(menu_bar_time(60_000), "1m");
        assert_eq!(menu_bar_time(61_000), "2m");
        assert_eq!(menu_bar_time(59 * 60_000), "59m");
        assert_eq!(menu_bar_time(59 * 60_000 + 1), "1h00");
        assert_eq!(menu_bar_time(65 * 60_000), "1h05");
        assert_eq!(menu_bar_time((24 * 60 + 59) * 60_000), "24h59");
    }

    #[test]
    fn clock_format() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(1), "0:01");
        assert_eq!(clock(59_000), "0:59");
        assert_eq!(clock(5_398_000), "1:29:58");
        assert_eq!(clock(3_600_000), "1:00:00");
    }

    #[test]
    fn duration_labels() {
        assert_eq!(duration(Language::En, 15), "15 minutes");
        assert_eq!(duration(Language::En, 60), "1 hour");
        assert_eq!(duration(Language::En, 240), "4 hours");
        assert_eq!(duration(Language::Vi, 120), "2 giờ");
        assert_eq!(duration(Language::Vi, 0), "Vô thời hạn");
    }

    #[test]
    fn custom_labels() {
        let until = Custom::Until { hour: 7, minute: 5 };
        assert_eq!(custom(Language::En, until), "Until 07:05");
        assert_eq!(custom(Language::Vi, until), "Đến 07:05");
        let minutes = Custom::Minutes { minutes: 45 };
        assert_eq!(custom(Language::En, minutes), "45 minutes");
        assert_eq!(custom(Language::Vi, minutes), "45 phút");
    }

    #[test]
    fn status_line() {
        assert_eq!(
            status(Language::En, true, Some(90_000), false),
            "KeepAwake — On · 1:30 left"
        );
        assert_eq!(
            status(Language::Vi, false, None, false),
            "KeepAwake — Đang tắt"
        );
        assert_eq!(
            status(Language::En, false, None, true),
            "KeepAwake — Couldn't keep awake"
        );
    }
}
