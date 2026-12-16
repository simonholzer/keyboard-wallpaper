//! Bringing windows that a keyword opened to the front.
//!
//! Windows only lets a process put a window in front if it got the last input.
//! Otherwise the window just flashes in the taskbar - for example when Chrome is
//! already running and opens a new tab. So: right before launching we send an
//! empty synthetic key event (same trick as PowerToys) and allow any process to
//! come to the front; and for a few seconds we watch the shell for new or
//! flashing windows and bring those forward ourselves.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// dwExtraInfo of our own synthetic key events, so the keyboard hook ignores them.
pub const INJECTED_TAG: usize = 0x4B42_5750; // "KBWP"

pub const HSHELL_WINDOWCREATED: usize = 1;
pub const HSHELL_FLASH: usize = 0x8006;

/// An empty key event from this process: afterwards Windows lets us decide
/// which window is in front.
fn claim_input() {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: 0, dwFlags: KEYBD_EVENT_FLAGS(0), time: 0, dwExtraInfo: INJECTED_TAG },
        },
    };
    unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32); }
}

/// Lets whatever we launch next take the foreground on its own.
pub fn allow_next_launch() {
    claim_input();
    unsafe { let _ = AllowSetForegroundWindow(ASFW_ANY); }
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0,
                             dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                             time: 0, dwExtraInfo: INJECTED_TAG },
        },
    }
}

/// The Windows key `vk` was pressed and released on its own and we held back
/// the release: let it go with a "mask" key in between (so Start doesn't open,
/// the same trick AutoHotkey uses), then press Win+D to show the desktop.
pub fn win_key_to_desktop(vk: u16) {
    let seq = [key(0xE8, false), key(0xE8, true), key(vk, true),
               key(0x5B, false), key(0x44, false), key(0x44, true), key(0x5B, true)];
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32); }
}

/// Some(true) once `hwnd` is the foreground window, Some(false) if that failed,
/// None if the window isn't shown yet (try again later).
pub fn bring_to_front(hwnd: HWND) -> Option<bool> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() { return Some(false); }
        if !IsWindowVisible(hwnd).as_bool() { return None; }
        let front = || GetForegroundWindow() == hwnd;
        if front() { return Some(true); }
        if IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); }

        // 1. after an input event of our own
        claim_input();
        let _ = SetForegroundWindow(hwnd);
        if front() { return Some(true); }

        // 2. borrow the input state of the window in front
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = windows::Win32::System::Threading::GetCurrentThreadId();
        if fg_thread != 0 && fg_thread != me && windows::Win32::System::Threading::AttachThreadInput(me, fg_thread, true).as_bool() {
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = windows::Win32::System::Threading::AttachThreadInput(me, fg_thread, false);
        }
        if front() { return Some(true); }

        // 3. a full Alt tap (both before switching, so no menu opens in the target)
        SendInput(&[key(0x12, false), key(0x12, true)], std::mem::size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
        Some(front())
    }
}

// ------------------------------------------------------------------ watching

use std::collections::HashMap;
use std::time::Instant;
use windows::core::{Interface, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

/// What was on screen when a keyword fired, to find the window it opens:
/// a new window, or (if we know the program) one of its windows whose title
/// changed - e.g. Chrome adding a tab to a minimized window.
pub struct Watch {
    pub until: Instant,
    exe: Option<String>,
    before: HashMap<isize, String>,
}

impl Watch {
    pub fn new(target: &str, seconds: u64) -> Watch {
        let before = top_windows().into_iter().map(|h| (h.0 as isize, title(h))).collect();
        Watch { until: Instant::now() + std::time::Duration::from_secs(seconds), exe: target_exe(target), before }
    }

    pub fn find(&self) -> Option<HWND> {
        let me = std::process::id();
        for h in top_windows() {
            let t = title(h);
            if t.is_empty() { continue; }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); }
            if pid == me { continue; }
            let is_new = !self.before.contains_key(&(h.0 as isize));
            let changed = self.before.get(&(h.0 as isize)).is_some_and(|old| *old != t);
            match &self.exe {
                Some(exe) if (is_new || changed) && process_exe(pid).as_deref() == Some(exe.as_str()) => return Some(h),
                None if is_new => return Some(h),
                _ => {}
            }
        }
        None
    }
}

/// Visible top-level windows that show up in the taskbar.
fn top_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(h: HWND, out: LPARAM) -> windows::core::BOOL {
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let owned = GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false);
            if IsWindowVisible(h).as_bool() && !owned && ex & WS_EX_TOOLWINDOW.0 == 0 {
                (*(out.0 as *mut Vec<HWND>)).push(h);
            }
        }
        windows::core::BOOL(1)
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe { let _ = EnumWindows(Some(add), LPARAM(&mut v as *mut Vec<HWND> as isize)); }
    v
}

pub fn title(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn process_exe(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        r.ok()?;
        file_name(&String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn file_name(path: &str) -> Option<String> {
    std::path::Path::new(path.trim_matches('"')).file_name().map(|f| f.to_string_lossy().to_lowercase())
}

/// The newest window of a running program (file name like "zen.exe"), if
/// any - optionally only one with a given taskbar app ID (one Chrome profile).
pub fn running_window(exe: &str, app_id: Option<&str>) -> Option<HWND> {
    let me = std::process::id();
    let exe = exe.to_lowercase();
    // EnumWindows goes front to back: the first match is the one used last
    top_windows().into_iter().find(|&h| {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); }
        pid != me && !title(h).is_empty() && process_exe(pid).as_deref() == Some(exe.as_str())
            && app_id.is_none_or(|id| window_app_id(h).is_some_and(|w| w.eq_ignore_ascii_case(id)))
    })
}

/// The taskbar app ID (AppUserModelID) a window has set for itself.
fn window_app_id(h: HWND) -> Option<String> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let mut v = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let s = PropVariantToStringAlloc(&v).ok();
        let _ = PropVariantClear(&mut v);
        let s = s?;
        let out = s.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(s.0 as *const _));
        out.filter(|x| !x.is_empty())
    }
}

/// Program path and arguments of a shortcut.
fn read_shortcut(path: &str) -> Option<(String, String)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let exe = String::from_utf16_lossy(&buf[..n]);
        let mut abuf = [0u16; 1024];
        let _ = link.GetArguments(&mut abuf);
        let n = abuf.iter().position(|&c| c == 0).unwrap_or(0);
        Some((exe, String::from_utf16_lossy(&abuf[..n])))
    }
}

/// The taskbar app ID of a Chrome profile window, for a shortcut that starts
/// chrome.exe --profile-directory="...": "Chrome" for the first profile,
/// "Chrome.UserData.Profile2" for "Profile 2" and so on.
pub fn target_app_id(target: &str) -> Option<String> {
    let t = crate::input::expand_env(target);
    if !t.to_lowercase().ends_with(".lnk") { return None; }
    let (exe, args) = read_shortcut(&t)?;
    if file_name(&exe).as_deref() != Some("chrome.exe") { return None; }
    let rest = &args[args.find("--profile-directory=")? + "--profile-directory=".len()..];
    let dir: String = if let Some(r) = rest.strip_prefix('"') { r.split('"').next()?.into() } else { rest.split_whitespace().next()?.into() };
    Some(if dir.eq_ignore_ascii_case("Default") { "Chrome".into() } else { format!("Chrome.UserData.{}", dir.replace(' ', "")) })
}

/// The program a keyword target starts, if it can be known: an .exe, a
/// shortcut, or a Start menu entry (shell:AppsFolder\...) of a desktop app.
pub fn target_exe(target: &str) -> Option<String> {
    let t0 = crate::input::expand_env(target);
    if t0.to_lowercase().starts_with("shell:appsfolder\\") {
        use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
        use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
        unsafe {
            let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(t0.as_str()), None).ok()?;
            let p = item.GetString(&PKEY_Link_TargetParsingPath).ok()?;
            let path = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            return if path.to_lowercase().ends_with(".exe") { file_name(&path) } else { None };
        }
    }
    let t = crate::input::expand_env(target);
    let lower = t.to_lowercase();
    if lower.ends_with(".exe") { return file_name(&t); }
    if lower.ends_with(".lnk") {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let file: IPersistFile = link.cast().ok()?;
            file.Load(&HSTRING::from(t.as_str()), STGM_READ).ok()?;
            let mut buf = [0u16; 520];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
            let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let path = String::from_utf16_lossy(&buf[..n]);
            if path.to_lowercase().ends_with(".exe") { return file_name(&path); }
        }
    }
    None
}
