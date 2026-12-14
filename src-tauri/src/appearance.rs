//! Whether the system draws glass behind the window.
//!
//! The window asks for Liquid Glass on macOS and Mica on Windows 11 (see
//! tauri.macos.conf.json and tauri.windows.conf.json). Where the system draws
//! nothing (Linux, Windows 10, "reduce transparency" turned on) the page paints
//! a solid background instead, so it needs to know.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Macos,
    Windows,
    Linux,
}

pub const PLATFORM: Platform = if cfg!(target_os = "macos") {
    Platform::Macos
} else if cfg!(windows) {
    Platform::Windows
} else {
    Platform::Linux
};

static GLASS: AtomicBool = AtomicBool::new(false);

/// The last reading. Cheap, so the window can be redrawn every second.
pub fn glass() -> bool {
    GLASS.load(Ordering::Relaxed)
}

/// Read the system settings again. Returns true when the answer changed.
pub fn refresh() -> bool {
    let now = system_glass();
    GLASS.swap(now, Ordering::Relaxed) != now
}

#[cfg(target_os = "macos")]
fn system_glass() -> bool {
    use objc2_app_kit::NSWorkspace;
    // Liquid Glass on macOS 26, the older blur before that. Both turn solid
    // with System Settings > Accessibility > Display > Reduce transparency.
    !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

#[cfg(windows)]
fn system_glass() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    // Mica needs Windows 11, which starts at build 22000.
    let build = registry::string(
        HKEY_LOCAL_MACHINE,
        w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
        w!("CurrentBuildNumber"),
    )
    .and_then(|build| build.trim().parse::<u32>().ok())
    .unwrap_or(0);
    // Settings > Personalisation > Colours > Transparency effects. On unless
    // the user turned it off.
    let transparency = registry::dword(
        HKEY_CURRENT_USER,
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("EnableTransparency"),
    )
    .unwrap_or(1);
    build >= 22000 && transparency != 0
}

#[cfg(windows)]
mod registry {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};

    pub fn dword(key: HKEY, path: PCWSTR, name: PCWSTR) -> Option<u32> {
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: the buffer and its size describe `value`.
        let status = unsafe {
            RegGetValueW(
                key,
                path,
                name,
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        status.is_ok().then_some(value)
    }

    pub fn string(key: HKEY, path: PCWSTR, name: PCWSTR) -> Option<String> {
        let mut buffer = [0u16; 64];
        let mut size = std::mem::size_of_val(&buffer) as u32;
        // SAFETY: the buffer and its size in bytes describe `buffer`.
        let status = unsafe {
            RegGetValueW(
                key,
                path,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if status.is_err() {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system_glass() -> bool {
    // No system glass on Linux: the window keeps its solid background.
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_names_match_the_page() {
        // main.js and tokens.css compare against these exact words.
        for (platform, name) in [
            (Platform::Macos, "\"macos\""),
            (Platform::Windows, "\"windows\""),
            (Platform::Linux, "\"linux\""),
        ] {
            assert_eq!(serde_json::to_string(&platform).unwrap(), name);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_never_has_glass() {
        refresh();
        assert!(!glass());
    }
}
