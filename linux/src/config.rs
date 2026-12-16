//! settings.json and keywords.json in ~/.config/keyboard-wallpaper/ (same
//! format as the Windows version), the log, autostart and installing.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn home() -> PathBuf { std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp")) }
fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}
pub fn dir() -> PathBuf { xdg("XDG_CONFIG_HOME", ".config").join("keyboard-wallpaper") }
pub fn settings_path() -> PathBuf { dir().join("settings.json") }
pub fn keywords_path() -> PathBuf { dir().join("keywords.json") }
pub fn log_path() -> PathBuf { dir().join("log.txt") }

/// Resolves the `font` setting to a font file. Absolute paths are used as-is;
/// relative paths are relative to the settings folder.
pub fn font_path_in(base: &Path, value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() { return None; }
    let p = PathBuf::from(value);
    let path = if p.is_absolute() { p } else { base.join(p) };
    path.is_file().then_some(path)
}
pub fn font_path(value: &str) -> Option<PathBuf> { font_path_in(&dir(), value) }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color { pub r: f64, pub g: f64, pub b: f64 }

impl Color {
    pub fn hex(s: &str) -> Option<Color> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 { return None; }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Color { r: ((v >> 16) & 0xFF) as f64 / 255.0, g: ((v >> 8) & 0xFF) as f64 / 255.0, b: (v & 0xFF) as f64 / 255.0 })
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
struct RawSettings {
    key_color: String,
    keyword_color: String,
    outline_color: String,
    outline_opacity: f64,
    background: String,
    key_fade_ms: f64,
    show_text: bool,
    text_seconds: f32,
    text_size: f64,
    font: String,
    size: f64,
    vertical_position: f64,
    layout: String,
}

impl Default for RawSettings {
    fn default() -> Self {
        RawSettings {
            key_color: "#EDEDF2".into(), keyword_color: "#66D999".into(), outline_color: "#FFFFFF".into(),
            outline_opacity: 22.0, background: "#101012".into(), key_fade_ms: 300.0, show_text: true,
            text_seconds: 1.2, text_size: 100.0, font: "OCR A Extended".into(), size: 60.0,
            vertical_position: 50.0, layout: "auto".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub accent: Color,
    pub kw_color: Color,
    pub outline: Color,
    pub outline_alpha: f64,
    pub bg: Color,
    pub fade_ms: f64,
    pub text_bar: bool,
    pub text_stay: f32,
    pub text_size: f64,
    pub font: String,
    pub scale: f64,
    pub pos_y: f64,
    pub layout: String,
}

impl Default for Settings {
    fn default() -> Self { convert(RawSettings::default()) }
}

fn convert(r: RawSettings) -> Settings {
    let d = RawSettings::default();
    let col = |s: &str, fallback: &str| Color::hex(s).unwrap_or_else(|| Color::hex(fallback).unwrap());
    Settings {
        accent: col(&r.key_color, &d.key_color),
        kw_color: col(&r.keyword_color, &d.keyword_color),
        outline: col(&r.outline_color, &d.outline_color),
        outline_alpha: (r.outline_opacity / 100.0).clamp(0.0, 1.0),
        bg: col(&r.background, &d.background),
        fade_ms: r.key_fade_ms.clamp(16.0, 5000.0),
        text_bar: r.show_text,
        text_stay: r.text_seconds.clamp(0.1, 30.0),
        text_size: (r.text_size / 100.0).clamp(0.2, 4.0),
        font: if r.font.trim().is_empty() { d.font } else { r.font },
        scale: (r.size / 100.0).clamp(0.1, 1.0),
        pos_y: (r.vertical_position / 100.0).clamp(0.0, 1.0),
        layout: r.layout.to_lowercase(),
    }
}

pub const DEFAULT_SETTINGS: &str = r##"{
  "_help": "Changes apply as soon as you save. Colours are #RRGGBB. layout: auto, iso (European) or ansi (US). font: an installed font name or a path to a .ttf/.otf/.ttc file (relative paths use this folder).",
  "keyColor": "#EDEDF2",
  "keywordColor": "#66D999",
  "outlineColor": "#FFFFFF",
  "outlineOpacity": 22,
  "background": "#101012",
  "keyFadeMs": 300,
  "showText": true,
  "textSeconds": 1.2,
  "textSize": 100,
  "font": "OCR A Extended",
  "size": 60,
  "verticalPosition": 50,
  "layout": "auto"
}
"##;

pub const DEFAULT_KEYWORDS: &str = r##"{
  "_help": "Click the desktop, then type a keyword to open it. 'open' can be a link (https://...), a file or folder (~/... works), an app ID (firefox.desktop, org.gnome.Nautilus.desktop - the file names in /usr/share/applications) or a command (firefox, code ~/project). Changes apply as soon as you save.",
  "files": { "label": "Files", "open": "~" },
  "web": { "label": "Browser", "open": "https://start.duckduckgo.com" },
  "terminal": { "label": "Terminal", "open": "x-terminal-emulator || gnome-terminal || konsole || xfce4-terminal || xterm" }
}
"##;

#[derive(Deserialize)]
struct RawKeyword { label: Option<String>, open: Option<String> }

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Keyword { pub word: Vec<char>, pub label: String, pub open: String }

/// Re-reads a file only when its modification time changed.
pub struct Watched { path: PathBuf, mtime: Option<SystemTime> }

impl Watched {
    pub fn new(path: PathBuf) -> Self { Watched { path, mtime: None } }
    pub fn changed(&mut self) -> Option<String> {
        let m = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if m.is_some() && m == self.mtime { return None; }
        self.mtime = m;
        std::fs::read_to_string(&self.path).ok()
    }
}

pub fn ensure_files() {
    let _ = std::fs::create_dir_all(dir());
    if !settings_path().exists() { let _ = std::fs::write(settings_path(), DEFAULT_SETTINGS); }
    if !keywords_path().exists() { let _ = std::fs::write(keywords_path(), DEFAULT_KEYWORDS); }
}

fn strip_bom(t: &str) -> &str { t.trim_start_matches('\u{feff}') }

pub fn parse_settings(text: &str) -> Result<Settings, String> {
    serde_json::from_str::<RawSettings>(strip_bom(text)).map(convert).map_err(|e| e.to_string())
}

pub fn parse_keywords(text: &str) -> Result<Vec<Keyword>, String> {
    let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(strip_bom(text)).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (word, v) in raw {
        if word.starts_with('_') { continue; }
        let Ok(k) = serde_json::from_value::<RawKeyword>(v) else { continue };
        let Some(open) = k.open.filter(|o| !o.trim().is_empty()) else { continue };
        let w: Vec<char> = word.to_lowercase().chars().collect();
        if w.is_empty() { continue; }
        out.push(Keyword { label: k.label.unwrap_or_else(|| word.clone()), word: w, open });
    }
    out.sort_by(|a, b| b.word.len().cmp(&a.word.len()));
    Ok(out)
}

// ------------------------------------------------------------------ log

pub fn log(msg: &str) {
    use std::io::Write;
    let t = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (h, m, s) = ((t / 3600) % 24, (t / 60) % 60, t % 60);
    let line = format!("{h:02}:{m:02}:{s:02} UTC  {msg}");
    eprintln!("{line}");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "{line}");
    }
}

pub fn reset_log() { let _ = std::fs::write(log_path(), ""); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_path_resolves_relative_and_absolute() {
        let base = std::env::temp_dir().join(format!("kw-font-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join("My Font.ttf");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(font_path_in(&base, "My Font.ttf"), Some(file.clone()));
        assert_eq!(font_path_in(&base, &file.to_string_lossy()), Some(file));
        assert_eq!(font_path_in(&base, "missing.ttf"), None);
        assert_eq!(font_path_in(&base, "Consolas"), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}

// ------------------------------------------------------------------ autostart, install

pub fn current_exe() -> PathBuf { std::env::current_exe().unwrap_or_default() }
pub fn installed_exe() -> PathBuf { home().join(".local/bin/keyboard-wallpaper") }
fn autostart_file() -> PathBuf { xdg("XDG_CONFIG_HOME", ".config").join("autostart/keyboard-wallpaper.desktop") }
fn menu_file() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share").join("applications/keyboard-wallpaper.desktop") }
fn icon_file() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share").join("icons/hicolor/64x64/apps/keyboard-wallpaper.png") }

pub fn running_installed() -> bool { current_exe() == installed_exe() }

fn desktop_entry(exe: &Path, autostart: bool) -> String {
    format!("[Desktop Entry]\nType=Application\nName=Keyboard Wallpaper\nComment=Keyboard outline live wallpaper\nExec=\"{}\"\nIcon=keyboard-wallpaper\nTerminal=false\nCategories=Utility;\n{}",
            exe.display(), if autostart { "X-GNOME-Autostart-enabled=true\n" } else { "" })
}

pub fn autostart_enabled() -> bool {
    std::fs::read_to_string(autostart_file())
        .map(|t| t.contains(&format!("Exec=\"{}\"", current_exe().display())))
        .unwrap_or(false)
}

pub fn set_autostart(exe: Option<&Path>) {
    match exe {
        Some(exe) => {
            if let Some(p) = autostart_file().parent() { let _ = std::fs::create_dir_all(p); }
            let _ = std::fs::write(autostart_file(), desktop_entry(exe, true));
        }
        None => { let _ = std::fs::remove_file(autostart_file()); }
    }
}

/// Copies this program to ~/.local/bin, adds it to the app menu and to
/// autostart. Afterwards the installed copy has to be started.
pub fn install(icon_png: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let me = current_exe();
    let target = installed_exe();
    if let Some(p) = target.parent() { std::fs::create_dir_all(p).map_err(|e| e.to_string())?; }
    if me != target {
        // copy next to it and rename: works even while the old copy runs
        let tmp = target.with_extension("new");
        std::fs::copy(&me, &tmp).map_err(|e| format!("could not copy to {}: {e}", target.display()))?;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    }
    for (path, data) in [(icon_file(), icon_png.to_vec()), (menu_file(), desktop_entry(&target, false).into_bytes())] {
        if let Some(p) = path.parent() { let _ = std::fs::create_dir_all(p); }
        let _ = std::fs::write(&path, data);
    }
    set_autostart(Some(&target));
    log(&format!("installed to {}", target.display()));
    Ok(())
}

pub fn uninstall() {
    set_autostart(None);
    let _ = std::fs::remove_file(menu_file());
    let _ = std::fs::remove_file(icon_file());
    let _ = std::fs::remove_file(installed_exe());
    log("uninstalled");
}

/// Deletes the downloaded copy the app was installed from, if it really is a
/// copy of this program (same size).
pub fn remove_download(path: &Path) -> bool {
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    let me = current_exe();
    if path == me || size(path).is_none() || size(path) != size(&me) { return false; }
    std::fs::remove_file(path).is_ok()
}

// ------------------------------------------------------------------ single instance

fn lock_path() -> PathBuf {
    let uid = unsafe { libc::getuid() };
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/keyboard-wallpaper-{uid}")))
        .join("keyboard-wallpaper.lock")
}

/// Takes the single-instance lock (kept until the process ends), or returns
/// the pid of the copy that has it.
pub fn take_lock() -> Result<std::fs::File, Option<i32>> {
    use std::io::{Read, Seek, Write};
    use std::os::unix::io::AsRawFd;
    let path = lock_path();
    if let Some(p) = path.parent() { let _ = std::fs::create_dir_all(p); }
    let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path) else { return Err(None) };
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let mut s = String::new();
        let _ = f.read_to_string(&mut s);
        return Err(s.trim().parse().ok());
    }
    let _ = f.set_len(0);
    let _ = f.rewind();
    let _ = write!(f, "{}", std::process::id());
    Ok(f)
}

/// Waits (up to `ms`) until no copy holds the lock.
pub fn wait_for_lock(ms: u64) -> Option<std::fs::File> {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    loop {
        if let Ok(f) = take_lock() { return Some(f); }
        if std::time::Instant::now() > until { return None; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
