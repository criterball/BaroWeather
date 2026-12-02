//! Windows notifications without registration: a tray icon whose balloon
//! Windows 10/11 shows as a normal toast, attributed to BaroWeather. The tray
//! icon is added on the first warning and removed when the app closes. Works
//! for the portable .exe (no installer, no Start-menu shortcut needed).

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_TIP, NIIF_NOSOUND, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW;

static ADDED: AtomicBool = AtomicBool::new(false);
static HWND_VAL: AtomicIsize = AtomicIsize::new(0);
const ICON_ID: u32 = 1;

fn copy(dst: &mut [u16], s: &str) {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.truncate(dst.len() - 1);
    dst[..v.len()].copy_from_slice(&v);
    dst[v.len()] = 0;
}

/// Keep BaroWeather's own window handle (from eframe) for the tray icon.
pub fn remember_window(frame: &eframe::Frame) {
    if HWND_VAL.load(Ordering::Relaxed) != 0 {
        return;
    }
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(h) = frame.window_handle() {
        if let RawWindowHandle::Win32(w) = h.as_raw() {
            HWND_VAL.store(w.hwnd.get(), Ordering::Relaxed);
        }
    }
}

fn window() -> HWND {
    HWND_VAL.load(Ordering::Relaxed) as HWND
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = ICON_ID;
    d
}

/// Show a warning notification (title = warning, body = place and message).
pub fn show(title: &str, body: &str) {
    let hwnd = window();
    if hwnd.is_null() {
        return;
    }
    let mut d = base(hwnd);
    d.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
    // Resource 1 = the app icon embedded by build.rs.
    d.hIcon = unsafe { LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _) };
    copy(&mut d.szTip, "BaroWeather — pressure warnings");
    copy(&mut d.szInfoTitle, title);
    copy(&mut d.szInfo, body);
    d.dwInfoFlags = NIIF_WARNING | NIIF_NOSOUND; // silent, like the macOS banner
    let op = if ADDED.load(Ordering::SeqCst) { NIM_MODIFY } else { NIM_ADD };
    if unsafe { Shell_NotifyIconW(op, &d) } != 0 {
        ADDED.store(true, Ordering::SeqCst);
    }
}

/// Remove the tray icon (call once when the window closes).
pub fn cleanup() {
    if !ADDED.swap(false, Ordering::SeqCst) {
        return;
    }
    let d = base(window());
    unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
}

/// A plain error dialog for when no window can be opened at all.
pub fn error_box(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (t, c) = (w(text), w("BaroWeather"));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR) };
}
