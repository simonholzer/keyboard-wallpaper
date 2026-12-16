//! settings.json and keywords.json in %APPDATA%\Keyboard Wallpaper\.
//! Both are created with defaults on first start and re-read when they change.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Keyboard Wallpaper")
}
pub fn settings_path() -> PathBuf { dir().join("settings.json") }
pub fn keywords_path() -> PathBuf { dir().join("keywords.json") }
pub fn log_path() -> PathBuf { dir().join("log.txt") }
/// Installed apps, written by the app watcher (see appwatch.rs).
pub fn apps_path() -> PathBuf { dir().join("apps.json") }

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
pub struct Color { pub r: f32, pub g: f32, pub b: f32 }

impl Color {
    pub fn hex(s: &str) -> Option<Color> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 { return None; }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Color {
            r: ((v >> 16) & 0xFF) as f32 / 255.0,
            g: ((v >> 8) & 0xFF) as f32 / 255.0,
            b: (v & 0xFF) as f32 / 255.0,
        })
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
struct RawSettings {
    key_color: String,
    keyword_color: String,
    outline_color: String,
    outline_opacity: f32,
    background: String,
    key_fade_ms: f32,
    show_text: bool,
    text_seconds: f32,
    text_size: f32,
    font: String,
    size: f32,
    vertical_position: f32,
    layout: String,
    pause_in_fullscreen: bool,
    win_key_shows_desktop: bool,
    discover_apps: bool,
    hidden_apps: Vec<String>,
    update_keywords: bool,
}

impl Default for RawSettings {
    fn default() -> Self {
        RawSettings {
            key_color: "#EDEDF2".into(),
            keyword_color: "#66D999".into(),
            outline_color: "#FFFFFF".into(),
            outline_opacity: 22.0,
            background: "#101012".into(),
            key_fade_ms: 300.0,
            show_text: true,
            text_seconds: 1.2,
            text_size: 100.0,
            font: "OCR A Extended".into(),
            size: 60.0,
            vertical_position: 50.0,
            layout: "auto".into(),
            pause_in_fullscreen: true,
            win_key_shows_desktop: false,
            discover_apps: true,
            hidden_apps: Vec::new(),
            update_keywords: true,
        }
    }
}

/// Settings, already converted to the units the renderer uses.
#[derive(Clone, Debug)]
pub struct Settings {
    pub accent: Color,
    pub kw_color: Color,
    pub outline: Color,
    pub outline_alpha: f32,
    pub bg: Color,
    pub fade_ms: f32,
    pub text_bar: bool,
    pub text_stay: f32,
    pub text_size: f32,
    pub font: String,
    pub scale: f32,
    pub pos_y: f32,
    pub layout: String,
    pub pause_in_fullscreen: bool,
    pub win_key_shows_desktop: bool,
    /// suggest installed apps (Start menu) while typing
    pub discover_apps: bool,
    /// app names (with * wildcards) never suggested
    pub hidden_apps: Vec<String>,
    /// fix keywords.json entries whose app was reinstalled under a new ID
    pub update_keywords: bool,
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
        pause_in_fullscreen: r.pause_in_fullscreen,
        win_key_shows_desktop: r.win_key_shows_desktop,
        discover_apps: r.discover_apps,
        hidden_apps: r.hidden_apps.into_iter().map(|h| h.trim().to_lowercase()).filter(|h| !h.is_empty()).collect(),
        update_keywords: r.update_keywords,
    }
}

const DEFAULT_SETTINGS: &str = r##"{
  "_help": "Changes apply as soon as you save. Colours are #RRGGBB. layout: auto, iso (European) or ansi (US). font: an installed font name or a path to a .ttf/.otf/.ttc file (relative paths use this folder). winKeyShowsDesktop: true = pressing the Windows key on its own shows the desktop (press again to get your windows back) instead of opening Start; Start still opens with Ctrl+Esc or a click. discoverApps: suggest installed apps while you type; the list in apps.json updates by itself when apps are installed or removed. hiddenApps: app names never suggested, * matches anything (e.g. \"Uninstall*\"). updateKeywords: fix keywords.json entries when their app is reinstalled under a new ID.",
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
  "layout": "auto",
  "pauseInFullscreen": true,
  "winKeyShowsDesktop": false,
  "discoverApps": true,
  "hiddenApps": [],
  "updateKeywords": true
}
"##;

const DEFAULT_KEYWORDS: &str = r##"{
  "_help": "Type a keyword while the desktop has the focus to open it. 'open' can be a program (.exe), a file or folder, a link (https://...) or an app ID (shell:AppsFolder\\...; list them with Get-StartApps in PowerShell). %VARIABLES% work. Changes apply as soon as you save.",
  "claude": { "label": "Claude", "open": "shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude" },
  "chrome": { "label": "Chrome", "open": "shell:AppsFolder\\Chrome" },
  "notes": { "label": "Obsidian", "open": "shell:AppsFolder\\md.obsidian" },
  "files": { "label": "Explorer", "open": "shell:MyComputerFolder" }
}
"##;

#[derive(Deserialize)]
struct RawKeyword {
    label: Option<String>,
    open: Option<String>,
    switch: Option<bool>,
    process: Option<String>,
    #[serde(rename = "appId")]
    app_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Keyword {
    pub word: Vec<char>,
    pub label: String,
    pub open: String,
    /// switch to the program's open window instead of starting it again
    pub switch: bool,
    /// program to look for (e.g. zen.exe); found from `open` when not given
    pub process: Option<String>,
    /// taskbar app ID the window must have (e.g. one Chrome profile); found
    /// from a Chrome shortcut with --profile-directory when not given
    pub app_id: Option<String>,
}

/// True if `name` matches one of the (lower-case) `hiddenApps` patterns.
/// `*` stands for any text; matching ignores case.
pub fn is_hidden(name: &str, patterns: &[String]) -> bool {
    let name = name.trim().to_lowercase();
    patterns.iter().any(|p| glob(p, &name))
}

fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 { return pattern == text; }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || text.len() < first.len() + last.len() || !text.ends_with(last) { return false; }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

/// Re-reads a file only when its modification time changed.
pub struct Watched {
    path: PathBuf,
    mtime: Option<SystemTime>,
}

impl Watched {
    pub fn new(path: PathBuf) -> Self { Watched { path, mtime: None } }
    /// Some(text) if the file changed since the last call.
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

pub fn parse_settings(text: &str) -> Result<Settings, String> {
    serde_json::from_str::<RawSettings>(text).map(convert).map_err(|e| e.to_string())
}

pub fn parse_keywords(text: &str) -> Result<Vec<Keyword>, String> {
    let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (word, v) in raw {
        if word.starts_with('_') { continue; }
        let Ok(k) = serde_json::from_value::<RawKeyword>(v) else { continue };
        let Some(open) = k.open.filter(|o| !o.trim().is_empty()) else { continue };
        let w: Vec<char> = word.to_lowercase().chars().collect();
        if w.is_empty() { continue; }
        out.push(Keyword { label: k.label.unwrap_or_else(|| word.clone()), word: w, open,
                           switch: k.switch.unwrap_or(false), process: k.process.filter(|p| !p.trim().is_empty()),
                           app_id: k.app_id.filter(|p| !p.trim().is_empty()) });
    }
    // longest first, so "notes2" wins over "notes"
    out.sort_by(|a, b| b.word.len().cmp(&a.word.len()));
    Ok(out)
}

// ------------------------------------------------------------------ autostart

const RUN_KEY: windows::core::PCWSTR = windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: windows::core::PCWSTR = windows::core::w!("KeyboardWallpaper");

pub fn exe_path() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

pub fn autostart_enabled() -> bool {
    use windows::Win32::System::Registry::*;
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None,
                     Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if r.is_err() { return false; }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let value = String::from_utf16_lossy(&buf[..len]);
    value.trim_matches('"').eq_ignore_ascii_case(&exe_path())
}

pub fn set_autostart(on: bool) {
    set_autostart_to(if on { Some(exe_path()) } else { None }.as_deref());
}

/// Starts `exe` with Windows, or nothing if None.
pub fn set_autostart_to(exe: Option<&str>) {
    use windows::Win32::System::Registry::*;
    unsafe {
        if let Some(exe) = exe {
            let v: Vec<u16> = format!("\"{}\"", exe).encode_utf16().chain(Some(0)).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0,
                                    Some(v.as_ptr() as *const _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        }
    }
}

// ------------------------------------------------------------------ log

pub fn log(msg: &str) {
    use std::io::Write;
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (h, m, s) = ((t / 3600) % 24, (t / 60) % 60, t % 60);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "{h:02}:{m:02}:{s:02} UTC  {msg}");
    }
}

pub fn reset_log() {
    let _ = std::fs::write(log_path(), "");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_app_patterns() {
        let p = vec!["uninstall*".to_string(), "*help*".to_string(), "zoom".to_string(), "a*b*c".to_string()];
        assert!(is_hidden("Uninstall Foo", &p));
        assert!(is_hidden("Foo Help Center", &p));
        assert!(is_hidden("ZOOM", &p));
        assert!(!is_hidden("Zoom Workplace", &p));
        assert!(is_hidden("aXbYc", &p));
        assert!(!is_hidden("ac", &p));
        assert!(!is_hidden("Chrome", &[]));
    }

    #[test]
    fn default_settings_parse_and_new_options() {
        let s = parse_settings(DEFAULT_SETTINGS).unwrap();
        assert!(s.discover_apps && s.update_keywords && s.hidden_apps.is_empty());
        // older settings.json files without the new options keep working
        let s = parse_settings(r##"{ "keyColor": "#FF0000" }"##).unwrap();
        assert!(s.discover_apps);
        let s = parse_settings(r#"{ "discoverApps": false, "hiddenApps": [" Uninstall* ", ""], "updateKeywords": false }"#).unwrap();
        assert!(!s.discover_apps && !s.update_keywords);
        assert_eq!(s.hidden_apps, vec!["uninstall*".to_string()]);
        assert!(parse_keywords(DEFAULT_KEYWORDS).unwrap().len() >= 4);
    }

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
