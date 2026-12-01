use crate::surfaces::{Rect, Window, WindowId};
use std::mem::size_of;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

struct DpiContext(DPI_AWARENESS_CONTEXT);
impl Drop for DpiContext {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

struct Capture {
    own: HWND,
    windows: Vec<Window>,
}

unsafe extern "system" fn read_window(hwnd: HWND, state: LPARAM) -> windows_sys::core::BOOL {
    unsafe {
        let capture = &mut *(state as *mut Capture);
        if hwnd == capture.own || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0
        {
            return 1;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        ) >= 0
            && cloaked != 0
        {
            return 1;
        }
        let mut class = [0u16; 256];
        let length = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return 1;
        }
        let mut bounds = RECT::default();
        // DWM gives visible frame edges rather than invisible resize borders.
        // The temporary thread context also makes the fallback use physical pixels.
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut bounds as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) < 0
            && GetWindowRect(hwnd, &mut bounds) == 0
        {
            return 1;
        }
        if bounds.right - bounds.left < 80 || bounds.bottom - bounds.top < 40 {
            return 1;
        }
        capture.windows.push(Window {
            id: WindowId(hwnd as usize),
            bounds: Rect {
                left: bounds.left as f64,
                top: bounds.top as f64,
                right: bounds.right as f64,
                bottom: bounds.bottom as f64,
            },
        });
        1
    }
}

/// Read geometry only; never show, focus, move or send input to other windows.
pub fn capture(own: HWND) -> Result<Vec<Window>, String> {
    unsafe {
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if previous.is_null() {
            return Err(format!(
                "SetThreadDpiAwarenessContext: {}",
                std::io::Error::last_os_error()
            ));
        }
        let _restore = DpiContext(previous);
        let mut capture = Capture {
            own,
            windows: Vec::new(),
        };
        if EnumWindows(Some(read_window), (&mut capture as *mut Capture) as LPARAM) == 0 {
            return Err(format!("EnumWindows: {}", std::io::Error::last_os_error()));
        }
        Ok(capture.windows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_geometry_read_restores_dpi_and_creates_no_windows() {
        let previous = unsafe { GetThreadDpiAwarenessContext() };
        let windows = capture(std::ptr::null_mut()).unwrap();
        let restored = unsafe { GetThreadDpiAwarenessContext() };
        assert_ne!(
            unsafe { AreDpiAwarenessContextsEqual(previous, restored) },
            0
        );
        assert!(
            windows
                .iter()
                .all(|w| w.bounds.right > w.bounds.left && w.bounds.bottom > w.bounds.top)
        );
        println!(
            "Read-only desktop geometry: {} eligible windows",
            windows.len()
        );
    }
}
