//! Installing (and removing) the app for the current user, without admin rights:
//! the exe goes to %LOCALAPPDATA%\Programs\Keyboard Wallpaper, plus a Start menu
//! shortcut, autostart and an entry in Settings > Apps (to uninstall it there).
//!
//! The tray menu offers "Install on this PC" while the app runs from somewhere
//! else (e.g. Downloads). Starting a newer downloaded copy while the installed
//! one runs offers to update it.

use crate::config;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MUTEX: PCWSTR = w!("Local\\KeyboardWallpaperApp");
const UNINSTALL_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\KeyboardWallpaper");

pub fn dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Programs").join("Keyboard Wallpaper")
}
pub fn exe() -> PathBuf { dir().join("keyboard-wallpaper.exe") }
fn icon() -> PathBuf { dir().join("keyboard-wallpaper.ico") }
fn shortcut() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Microsoft\\Windows\\Start Menu\\Programs\\Keyboard Wallpaper.lnk")
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Is this the installed copy?
pub fn running_installed() -> bool {
    std::env::current_exe().map(|p| same(&p, &exe())).unwrap_or(false)
}

/// Copies this exe into place and registers it. Afterwards the installed copy
/// has to be started (`start_installed`).
pub fn install(icon_pixels: &[u32]) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    if !same(&me, &exe()) {
        // the old copy may still be closing
        let mut last = String::new();
        let ok = (0..20).any(|_| match std::fs::copy(&me, exe()) {
            Ok(_) => true,
            Err(e) => { last = e.to_string(); std::thread::sleep(std::time::Duration::from_millis(250)); false }
        });
        if !ok { return Err(format!("could not copy to {}: {last}", exe().display())); }
    }
    let _ = std::fs::write(icon(), ico_file(icon_pixels));
    if let Err(e) = make_shortcut() { config::log(&format!("Start menu shortcut failed: {e}")); }
    register_uninstall();
    config::set_autostart_to(Some(&exe().display().to_string()));
    config::log(&format!("installed to {}", dir().display()));
    Ok(())
}

/// Starts the installed copy; it waits until this process is gone and then
/// removes `remove` (the downloaded file), if given.
pub fn start_installed(remove: Option<&Path>) {
    let mut cmd = std::process::Command::new(exe());
    cmd.arg("--wait");
    if let Some(r) = remove { cmd.arg("--installed-from").arg(r); }
    let _ = cmd.spawn();
}

/// Removes autostart, shortcut and the Settings > Apps entry, and deletes the
/// program folder once this process has ended. Settings are kept.
pub fn uninstall() {
    config::set_autostart_to(None);
    let _ = std::fs::remove_file(shortcut());
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL_KEY); }
    config::log("uninstalled");
    let d = dir();
    if d.join("keyboard-wallpaper.exe").exists() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd.exe")
            .raw_arg(format!("/d /c ping 127.0.0.1 -n 4 >nul & rmdir /s /q \"{}\"", d.display()))
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn();
    }
}

/// Asks a running copy to quit and waits (up to 10 s) until it is gone.
pub fn close_running() -> bool {
    unsafe {
        if let Ok(h) = FindWindowW(w!("KeyboardWallpaperHost"), PCWSTR::null()) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    wait_for_mutex_free(10_000)
}

/// Waits until no copy holds the single-instance mutex.
pub fn wait_for_mutex_free(ms: u64) -> bool {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    loop {
        unsafe {
            if let Ok(h) = CreateMutexW(None, false, MUTEX) {
                let busy = GetLastError() == ERROR_ALREADY_EXISTS;
                let _ = CloseHandle(h);
                if !busy { return true; }
            }
        }
        if std::time::Instant::now() > until { return false; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Deletes the downloaded copy the app was installed from, if it really is a
/// copy of this exe (same size).
pub fn remove_download(path: &Path) -> bool {
    let me = std::env::current_exe().ok();
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    let is_copy = me.as_deref().is_some_and(|m| !same(m, path) && size(m).is_some() && size(m) == size(path))
        && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_copy { return false; }
    (0..20).any(|_| {
        let ok = std::fs::remove_file(path).is_ok();
        if !ok { std::thread::sleep(std::time::Duration::from_millis(250)); }
        ok
    })
}

pub fn ask(text: &str, title: &str) -> bool {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES
    }
}

pub fn tell(text: &str) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Keyboard Wallpaper"), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND); }
}

fn make_shortcut() -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe().as_os_str()))?;
        link.SetWorkingDirectory(&HSTRING::from(dir().as_os_str()))?;
        link.SetDescription(w!("Keyboard outline live wallpaper"))?;
        link.SetIconLocation(&HSTRING::from(icon().as_os_str()), 0)?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(shortcut().as_os_str()), true)
    }
}

fn register_uninstall() {
    let set_str = |name: PCWSTR, value: &str| unsafe {
        let v: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL_KEY, name, REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32);
    };
    let set_dword = |name: PCWSTR, value: u32| unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL_KEY, name, REG_DWORD.0, Some(&value as *const u32 as *const _), 4);
    };
    set_str(w!("DisplayName"), "Keyboard Wallpaper");
    set_str(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"));
    set_str(w!("Publisher"), "Keyboard Wallpaper contributors");
    set_str(w!("DisplayIcon"), &icon().display().to_string());
    set_str(w!("InstallLocation"), &dir().display().to_string());
    set_str(w!("UninstallString"), &format!("\"{}\" --uninstall", exe().display()));
    set_str(w!("URLInfoAbout"), "https://github.com/woldbx/keyboard-wallpaper-autocomplete");
    set_dword(w!("NoModify"), 1);
    set_dword(w!("NoRepair"), 1);
    let kb = std::fs::metadata(exe()).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    set_dword(w!("EstimatedSize"), kb);
}

/// A 32x32 .ico file from ARGB pixels (top row first).
fn ico_file(px: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    let image_size = 40 + 32 * 32 * 4 + 32 * 4;
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // icon, 1 image
    out.extend_from_slice(&[32, 32, 0, 0, 1, 0, 32, 0]);
    out.extend_from_slice(&(image_size as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    // BITMAPINFOHEADER (height doubled: colour + mask)
    for v in [40u32, 32, 64] { out.extend_from_slice(&v.to_le_bytes()); }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    for _ in 0..6 { out.extend_from_slice(&0u32.to_le_bytes()); }
    for y in (0..32).rev() {
        for x in 0..32 { out.extend_from_slice(&px[y * 32 + x].to_le_bytes()); } // BGRA in memory
    }
    out.extend(std::iter::repeat_n(0u8, 32 * 4)); // AND mask: all visible, alpha decides
    out
}
