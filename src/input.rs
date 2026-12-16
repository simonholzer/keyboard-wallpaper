//! Keyboard input: key codes, turning key presses into characters, desktop
//! detection and keyword matching. Typed characters are only worked out while
//! the desktop itself has the focus - text typed in apps is never looked at.

use crate::config::Keyword;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::{NormalizeString, NormalizationC};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Code used to find a key in the layout: scan code, +0xE000 if "extended".
/// A few keys are recognised by their virtual-key code instead.
pub fn key_code(vk: u32, sc: u32, extended: bool) -> u32 {
    match vk {
        0x13 => 0xE11D, // Pause
        0x90 => 0x0045, // Num Lock
        0x2C => 0xE037, // Print Screen
        0xA0 => 0x002A, // left Shift
        0xA1 => 0x0036, // right Shift
        // software keyboards and automation tools may send no scan code: derive it
        _ if sc == 0 => {
            let ex = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyW(vk, windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VK_TO_VSC_EX) };
            if ex & 0xFF00 == 0xE000 || ex & 0xFF00 == 0xE100 { ex } else { ex & 0xFF }
        }
        _ => sc | if extended { 0xE000 } else { 0 },
    }
}

/// True when the desktop (not an app window) has the keyboard focus.
/// That is the desktop window itself, or - when nothing but the desktop can be
/// seen - the taskbar, nothing at all, or a hidden/minimized window (which is
/// where Windows often leaves the focus after the last window closes or is
/// minimized).
pub fn on_desktop() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if !h.0.is_null() && matches!(class_name(h).as_str(), "Progman" | "WorkerW") { return true; }
        let stray = h.0.is_null()
            || matches!(class_name(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
            || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || cloaked(h);
        stray && !app_window_visible()
    }
}

fn cloaked(h: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut u32 as *mut _, 4).is_ok() && v != 0 }
}

/// Is any normal app window shown (not minimized, not on another virtual desktop)?
fn app_window_visible() -> bool {
    unsafe extern "system" fn check(h: HWND, found: windows::Win32::Foundation::LPARAM) -> windows::core::BOOL {
        unsafe {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let skip_ex = WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0;
            let mut r = windows::Win32::Foundation::RECT::default();
            let _ = GetWindowRect(h, &mut r);
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && ex & skip_ex == 0
                && r.right - r.left > 1 && r.bottom - r.top > 1 && !cloaked(h)
                && !matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
            {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != std::process::id() {
                    *(found.0 as *mut bool) = true;
                    return windows::core::BOOL(0);
                }
            }
        }
        windows::core::BOOL(1)
    }
    let mut found = false;
    unsafe { let _ = EnumWindows(Some(check), windows::Win32::Foundation::LPARAM(&mut found as *mut bool as isize)); }
    found
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

#[derive(Clone, Copy, Default)]
pub struct Mods { pub shift: bool, pub ctrl: bool, pub alt: bool, pub win: bool }

pub fn current_mods() -> Mods {
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };
    Mods { shift: down(0x10), ctrl: down(0x11), alt: down(0x12), win: down(0x5B) || down(0x5C) }
}

pub enum Typed { Text(String), Backspace, Clear }

const MODIFIER_VKS: [u32; 14] = [0x10, 0x11, 0x12, 0x14, 0x5B, 0x5C, 0x90, 0x91, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];

/// Dead keys (^ ´ ` ~ ¨ °) and their combining marks: ^ + e = ê
fn dead_mark(c: char) -> Option<char> {
    Some(match c {
        '^' => '\u{0302}', '\u{00B4}' => '\u{0301}', '`' => '\u{0300}',
        '~' => '\u{0303}', '\u{00A8}' => '\u{0308}', '\u{00B0}' => '\u{030A}',
        _ => return None,
    })
}

#[derive(Default)]
pub struct Translator {
    pub caps: bool,
    dead: Option<char>,
}

impl Translator {
    pub fn new() -> Self {
        Translator { caps: unsafe { GetKeyState(0x14) } & 1 != 0, dead: None }
    }

    /// What a key press types, using the layout of the window in front.
    pub fn translate(&mut self, vk: u32, sc: u32, m: Mods) -> Option<Typed> {
        if MODIFIER_VKS.contains(&vk) { return None; }
        match vk {
            0x08 => return Some(Typed::Backspace),
            0x0D | 0x1B => return Some(Typed::Clear), // Enter, Esc
            _ => {}
        }
        // Win/Ctrl/Alt shortcuts type nothing (Ctrl+Alt = AltGr does)
        if m.win || m.ctrl != m.alt { return None; }
        if vk == 0x09 { return Some(Typed::Text(" ".into())); }

        let mut state = [0u8; 256];
        if m.shift { state[0x10] = 0x80; state[0xA0] = 0x80; }
        if m.ctrl && m.alt { for i in [0x11, 0xA2, 0x12, 0xA5] { state[i] = 0x80; } }
        if self.caps { state[0x14] = 0x01; }
        let mut buf = [0u16; 8];
        let n = unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let hkl = GetKeyboardLayout(thread);
            // flag 4: leave Windows' keyboard state alone, so dead keys still work in apps
            ToUnicodeEx(vk, sc, &state, &mut buf, 4, Some(hkl))
        };
        if n < 0 {
            self.dead = char::decode_utf16(buf[..1].iter().copied()).next().and_then(|r| r.ok());
            return None;
        }
        let text: String = char::decode_utf16(buf[..n as usize].iter().copied())
            .filter_map(|r| r.ok())
            .filter(|&c| c >= ' ' && c != '\u{7f}')
            .collect();
        if text.is_empty() { return None; }
        if let Some(dead) = self.dead.take() {
            if text == " " { return Some(Typed::Text(dead.to_string())); }
            if let Some(mark) = dead_mark(dead) {
                let mut chars = text.chars();
                let first = chars.next().unwrap();
                if let Some(c) = compose(first, mark) {
                    return Some(Typed::Text(std::iter::once(c).chain(chars).collect()));
                }
            }
            return Some(Typed::Text(format!("{dead}{text}")));
        }
        Some(Typed::Text(text))
    }
}

fn compose(base: char, mark: char) -> Option<char> {
    let src: Vec<u16> = format!("{base}{mark}").encode_utf16().collect();
    let mut dst = [0u16; 8];
    let n = unsafe { NormalizeString(NormalizationC, &src, Some(&mut dst)) };
    if n <= 0 { return None; }
    let s = String::from_utf16_lossy(&dst[..n as usize]);
    let mut it = s.chars();
    match (it.next(), it.next()) { (Some(c), None) => Some(c), _ => None }
}

const MAX_INPUT: usize = 80;

/// Remembers what was typed on the desktop, finds manual keywords in it and
/// feeds autocomplete. The state ends only on launch, clear, focus loss or
/// after an idle pause.
#[derive(Default)]
pub struct Matcher {
    typed: Vec<(char, u32)>, // (lower-case char, key code)
    last: Option<Instant>,
}

pub struct Hit { pub keyword: Keyword, pub codes: Vec<u32> }

impl Matcher {
    pub fn reset(&mut self) { self.typed.clear(); self.last = None; }
    pub fn is_empty(&self) -> bool { self.typed.is_empty() }
    pub fn len(&self) -> usize { self.typed.len() }
    pub fn codes(&self) -> Vec<u32> { self.typed.iter().map(|p| p.1).collect() }
    pub fn text(&self) -> String { self.typed.iter().map(|p| p.0).collect() }

    /// True after `idle` without a key press.
    pub fn expired(&self, now: Instant, idle: Duration) -> bool {
        self.last.is_some_and(|last| now.saturating_duration_since(last) > idle)
    }

    pub fn feed(&mut self, t: &Typed, code: u32, keywords: &[Keyword]) -> Option<Hit> {
        match t {
            Typed::Text(s) => for c in s.chars().flat_map(char::to_lowercase) { self.typed.push((c, code)) },
            Typed::Backspace => { self.typed.pop(); }
            Typed::Clear => { self.typed.clear(); }
        }
        if self.typed.len() > MAX_INPUT { self.typed.drain(..self.typed.len() - MAX_INPUT); }
        self.last = if self.typed.is_empty() { None } else { Some(Instant::now()) };
        for kw in keywords {
            let n = kw.word.len();
            if self.typed.len() >= n && self.typed[self.typed.len() - n..].iter().map(|p| p.0).eq(kw.word.iter().copied()) {
                let codes = self.typed[self.typed.len() - n..].iter().map(|p| p.1).collect();
                self.reset();
                return Some(Hit { keyword: kw.clone(), codes });
            }
        }
        None
    }
}

/// Opens a keyword's target through Explorer: Explorer has the desktop focus, so
/// the new window comes to the front, and it understands paths, links and app IDs.
pub fn launch(target: &str) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let expanded = expand_env(target);
    std::process::Command::new("explorer.exe").raw_arg(format!("\"{expanded}\"")).spawn().map(|_| ())
}

pub fn expand_env(s: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let src: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    let mut dst = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(windows::core::PCWSTR(src.as_ptr()), Some(&mut dst)) };
    if n == 0 || n as usize > dst.len() { return s.to_string(); }
    String::from_utf16_lossy(&dst[..n as usize - 1])
}
