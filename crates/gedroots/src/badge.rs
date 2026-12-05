//! Proposals waiting in To Review, shown on the app's icon so that the user sees from another app
//! that it is their turn: the Dock badge on macOS; on Windows the taskbar button flashes when new
//! ones arrive while GEDRoots is in the background. Linux has no badge every desktop shows (the
//! Unity launcher API needs a desktop entry the dock knows): nothing there.

use std::collections::HashMap;
use std::sync::Mutex;

/// Proposals waiting in a window, and its native handle (Windows).
type Entry = (usize, Option<isize>);

/// By window (entity id).
static WINDOWS: Mutex<Option<HashMap<u64, Entry>>> = Mutex::new(None);
static SHOWN: Mutex<usize> = Mutex::new(0);

/// The number waiting in a window (its entity id), and its native handle when known.
pub fn set(window: u64, count: usize, handle: Option<isize>) {
    let (total, rose) = {
        let mut map = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
        let map = map.get_or_insert_with(HashMap::new);
        let (before, old) = map.get(&window).copied().unwrap_or((0, None));
        let handle = handle.or(old);
        map.insert(window, (count, handle));
        (map.values().map(|(n, _)| n).sum::<usize>(), (count > before).then_some(handle).flatten())
    };
    show(total);
    if let Some(h) = rose {
        imp::attention(h);
    }
}

/// A window closed: its proposals are gone with it.
pub fn remove(window: u64) {
    let total = {
        let mut map = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
        let map = map.get_or_insert_with(HashMap::new);
        map.remove(&window);
        map.values().map(|(n, _)| n).sum::<usize>()
    };
    show(total);
}

fn show(total: usize) {
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if *shown != total {
        *shown = total;
        imp::badge(total);
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub fn badge(n: usize) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let label = (n > 0).then(|| NSString::from_str(&n.to_string()));
        NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
    }

    /// The badge says it.
    pub fn attention(_window: isize) {}
}

#[cfg(target_os = "windows")]
mod imp {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx};

    /// Windows has no count on a taskbar button without drawing an icon for each number.
    pub fn badge(_n: usize) {}

    /// Flashes the taskbar button until the window comes to the front (nothing if it is in front).
    pub fn attention(window: isize) {
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: HWND(window as _),
            dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
            uCount: 0,
            dwTimeout: 0,
        };
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    pub fn badge(_n: usize) {}
    pub fn attention(_window: isize) {}
}
