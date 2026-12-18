//! Putting a window behind the desktop icons - the same trick Wallpaper Engine
//! and Lively use. Explorer is asked (message 0x052C) to create a "WorkerW"
//! window between the wallpaper and the icons, and our window goes there.
//!
//! Windows 11 24H2 and newer: WorkerW and the icon view (SHELLDLL_DefView) are
//! children of Progman, WorkerW below the icons -> our window becomes a child of
//! that WorkerW.
//! Older Windows: WorkerW is a top-level window behind the icons -> our window
//! becomes its child.

use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode { Progman24H2, LegacyWorkerW }

pub struct Placement {
    pub mode: Mode,
    /// size of our window as Windows really made it (the drawing surface)
    pub width: u32,
    pub height: u32,
    /// the main monitor, in our window's own coordinates (where the keyboard goes)
    pub primary: RECT,
}

/// Puts `hwnd` behind the desktop icons, covering the main monitor only, or
/// every monitor when `all_screens` is set.
pub fn attach(hwnd: HWND, all_screens: bool) -> Option<Placement> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        let mut res = 0usize;
        SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 1000, Some(&mut res));
        SendMessageTimeoutW(progman, 0x052C, WPARAM(0), LPARAM(0), SMTO_NORMAL, 1000, Some(&mut res));

        let worker_in_progman = FindWindowExW(Some(progman), None, w!("WorkerW"), None).ok();
        let (parent, mode) = if let Some(worker) = worker_in_progman {
            (worker, Mode::Progman24H2)
        } else {
            (legacy_worker()?, Mode::LegacyWorkerW)
        };

        // become a child window of the desktop
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let style = (style & !(WS_POPUP.0 | WS_CAPTION.0 | WS_THICKFRAME.0)) | WS_CHILD.0 | WS_VISIBLE.0;
        SetWindowLongW(hwnd, GWL_STYLE, style as i32);
        SetParent(hwnd, Some(parent)).ok()?;

        // layered + no redirection bitmap, drawn through DirectComposition (see gpu.rs)
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as i32);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);

        let screen = if all_screens { all_monitors() } else { primary_monitor() };
        let rect = to_client(None, Some(parent), screen);
        let _ = progman;
        let after = Some(HWND_TOP); // top of the WorkerW's own children
        let _ = SetWindowPos(hwnd, after, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top,
                             SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
        // measure what we really got instead of trusting the numbers above:
        // with several monitors (different sizes, scaling or positions) the
        // drawing surface and the keyboard position must match the real window
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).ok()?;
        let primary = to_client(None, Some(hwnd), primary_monitor());
        Some(Placement { mode, width: client.right.max(1) as u32, height: client.bottom.max(1) as u32, primary })
    }
}

unsafe fn legacy_worker() -> Option<HWND> {
    // the top-level window that holds the icons; the WorkerW right after it is ours
    unsafe extern "system" fn find(hwnd: HWND, out: LPARAM) -> BOOL {
        unsafe {
            if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok() {
                if let Ok(worker) = FindWindowExW(None, Some(hwnd), w!("WorkerW"), None) {
                    *(out.0 as *mut HWND) = worker;
                }
            }
        }
        BOOL(1)
    }
    let mut worker = HWND::default();
    unsafe { let _ = EnumWindows(Some(find), LPARAM(&mut worker as *mut HWND as isize)); }
    (!worker.0.is_null()).then_some(worker)
}

/// A rectangle from one window's coordinates to another's (None = screen).
unsafe fn to_client(from: Option<HWND>, to: Option<HWND>, r: RECT) -> RECT {
    unsafe {
        let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
        MapWindowPoints(from, to, &mut pts);
        RECT { left: pts[0].x, top: pts[0].y, right: pts[1].x, bottom: pts[1].y }
    }
}

/// The main monitor in screen pixels.
fn primary_monitor() -> RECT {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() { return mi.rcMonitor; }
        RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) }
    }
}

/// The smallest rectangle around all monitors, in screen pixels.
fn all_monitors() -> RECT {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            let u = &mut *(out.0 as *mut RECT);
            let r = &*r;
            if u.right <= u.left { *u = *r; } else {
                u.left = u.left.min(r.left); u.top = u.top.min(r.top);
                u.right = u.right.max(r.right); u.bottom = u.bottom.max(r.bottom);
            }
        }
        BOOL(1)
    }
    let mut u = RECT::default();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut u as *mut RECT as isize)); }
    if u.right <= u.left { primary_monitor() } else { u }
}

/// True when an app covers the whole primary monitor (games, videos, ...).
pub fn fullscreen_app() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() { return false; }
        if matches!(crate::input::class_name(fg).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() { return false; }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() { return false; }
        let primary = mi.dwFlags & 1 != 0; // MONITORINFOF_PRIMARY
        let m = mi.rcMonitor;
        primary && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Makes Explorer draw the normal wallpaper again (after we leave or pause).
pub fn restore_wallpaper() {
    unsafe {
        let mut buf = [0u16; 1024];
        let ok = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _),
                                       SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok();
        if ok && buf[0] != 0 {
            let _ = SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(buf.as_mut_ptr() as *mut _),
                                          SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        } else if let Ok(progman) = FindWindowW(w!("Progman"), None) {
            let _ = RedrawWindow(Some(progman), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
        }
    }
}
