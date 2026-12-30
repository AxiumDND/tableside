//! Windows taskbar identity for the native Tableside apps.
//!
//! eframe/`ViewportBuilder::with_icon` sets the title-bar (`ICON_SMALL`) icon.
//! The taskbar and Alt+Tab use `ICON_BIG`, which has to be set separately.
//! Shortcuts already stamp `AppUserModelID`; the process must use the same id.

#[allow(dead_code)]
pub const DM_APP_ID: &str = "com.tableside.dm";
#[allow(dead_code)]
pub const PLAYER_APP_ID: &str = "com.tableside.player";

/// Call before any window is created so the taskbar groups the process with its shortcut.
pub fn prepare_process(app_id: &str) {
    #[cfg(windows)]
    windows::set_app_id(app_id);
    #[cfg(not(windows))]
    let _ = app_id;
}

/// Set `ICON_BIG` and `ICON_SMALL` on every visible top-level window of this process.
/// Safe to call every frame: the icon handles are loaded once, and the TV viewport
/// appears after the DM window.
pub fn apply_window_icons() {
    #[cfg(windows)]
    windows::apply_window_icons();
}

#[cfg(windows)]
mod windows {
    use std::sync::OnceLock;

    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetSystemMetrics, GetWindowThreadProcessId, IsWindowVisible,
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, SM_CXICON, SM_CXSMICON,
        SM_CYICON, SM_CYSMICON, WM_SETICON,
    };

    /// Resource id written by `winresource::WindowsResource::set_icon`.
    const APP_ICON_ID: usize = 1;

    pub fn set_app_id(app_id: &str) {
        let wide: Vec<u16> = app_id.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
    }

    pub fn apply_window_icons() {
        if process_icons().is_none() {
            return;
        }
        unsafe {
            EnumWindows(Some(enum_windows), 0);
        }
    }

    fn process_icons() -> Option<(isize, isize)> {
        static ICONS: OnceLock<Option<(isize, isize)>> = OnceLock::new();
        *ICONS.get_or_init(|| unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            if instance.is_null() {
                return None;
            }
            let big = load_icon(instance, SM_CXICON, SM_CYICON)?;
            let small = load_icon(instance, SM_CXSMICON, SM_CYSMICON)?;
            Some((big, small))
        })
    }

    unsafe fn load_icon(
        instance: windows_sys::Win32::Foundation::HINSTANCE,
        width_metric: i32,
        height_metric: i32,
    ) -> Option<isize> {
        let handle = LoadImageW(
            instance,
            APP_ICON_ID as *const u16,
            IMAGE_ICON,
            GetSystemMetrics(width_metric),
            GetSystemMetrics(height_metric),
            0,
        );
        if handle.is_null() {
            None
        } else {
            Some(handle as isize)
        }
    }

    unsafe extern "system" fn enum_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() || IsWindowVisible(hwnd) == 0 {
            return TRUE;
        }
        if is_console_window(hwnd) {
            return TRUE;
        }
        let _ = lparam;
        if let Some((big, small)) = process_icons() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small);
        }
        TRUE
    }

    unsafe fn is_console_window(hwnd: HWND) -> bool {
        let mut class = [0u16; 32];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if len <= 0 {
            return false;
        }
        String::from_utf16_lossy(&class[..len as usize]) == "ConsoleWindowClass"
    }
}
