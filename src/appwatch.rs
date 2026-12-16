//! Auto-updater for the installed-apps list.
//!
//! A background thread keeps `%APPDATA%\Keyboard Wallpaper\apps.json` in step
//! with the apps installed on this PC, so new apps can be typed on the desktop
//! right away and removed ones disappear - nobody has to edit a file.
//!
//! Instead of scanning all the time it sleeps until Windows reports a change
//! in one of the places installers touch:
//!
//! - the Start menu folders (yours and the one for all users): new or removed
//!   shortcuts of classic desktop programs,
//! - the "Uninstall" registry keys (HKCU, HKLM and the 32-bit HKLM view):
//!   the entries behind Settings > Apps,
//! - the per-user package repository in the registry: Store / MSIX apps.
//!
//! After a change it waits until the installer has been quiet for a moment,
//! scans the Start menu's app list (apps.rs), and once more a little later for
//! installers that create their shortcut last. A full scan every 10 minutes
//! catches anything Windows did not report.
//!
//! When an app was reinstalled under a new app ID (same name, different
//! target), keywords.json entries that pointed at the old ID are updated in
//! place (setting `updateKeywords`). Keywords whose app was removed are only
//! reported in log.txt, never deleted.

use crate::apps;
use crate::autocomplete::normalize;
use crate::config::{self, Keyword};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Scanning is skipped while `discoverApps` is off.
pub static ENABLED: AtomicBool = AtomicBool::new(true);
/// Mirrors the `updateKeywords` setting.
pub static UPDATE_KEYWORDS: AtomicBool = AtomicBool::new(true);

/// Scans after the last reported change, in seconds. Windows updates its app
/// list a few seconds after the shortcut or package appears, and installers
/// often create the shortcut last, so one scan right away is not enough.
const RESCANS: [u64; 4] = [2, 5, 10, 20];
/// While changes keep coming (a long install), scan at least this often.
const MAX_DELAY: Duration = Duration::from_secs(20);
/// A full scan this often, even without any reported change.
const FALLBACK: Duration = Duration::from_secs(10 * 60);

const HELP: &str = "Written by Keyboard Wallpaper and updated automatically when apps are installed or removed. Don't edit this file: add your own keywords to keywords.json, and hide apps with \"hiddenApps\" in settings.json.";

#[derive(Serialize, Deserialize)]
struct AppsFile {
    #[serde(rename = "_help", default)]
    help: String,
    #[serde(default)]
    updated: String,
    #[serde(default)]
    apps: Vec<Entry>,
    /// recently removed apps: if one comes back under a new ID, keywords.json
    /// entries that opened it are moved to the new ID
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    removed: Vec<Entry>,
}

/// How many removed apps are remembered.
const REMEMBER_REMOVED: usize = 50;

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    label: String,
    open: String,
}

fn keyword(label: String, open: String) -> Keyword {
    Keyword { word: normalize(&label).chars().collect(), label, open, ..Default::default() }
}

// ------------------------------------------------------------------ apps.json

/// The apps from apps.json (empty if it does not exist yet or is broken).
pub fn load() -> Vec<Keyword> { load_all().0 }

fn load_all() -> (Vec<Keyword>, Vec<Keyword>) {
    std::fs::read_to_string(config::apps_path()).ok()
        .and_then(|t| parse_apps(&t))
        .unwrap_or_default()
}

/// (installed apps, recently removed apps)
fn parse_apps(text: &str) -> Option<(Vec<Keyword>, Vec<Keyword>)> {
    let file: AppsFile = serde_json::from_str(text).ok()?;
    let conv = |v: Vec<Entry>| v.into_iter()
        .filter(|e| !e.label.trim().is_empty() && !e.open.trim().is_empty())
        .map(|e| keyword(e.label, e.open))
        .collect();
    Some((conv(file.apps), conv(file.removed)))
}

fn apps_json(list: &[Keyword], removed: &[Keyword]) -> String {
    let conv = |v: &[Keyword]| v.iter().map(|k| Entry { label: k.label.clone(), open: k.open.clone() }).collect();
    let file = AppsFile { help: HELP.into(), updated: utc_now(), apps: conv(list), removed: conv(removed) };
    serde_json::to_string_pretty(&file).unwrap_or_default() + "\n"
}

/// Writes apps.json through a temporary file, so readers never see half a file.
fn save(list: &[Keyword], removed: &[Keyword]) -> std::io::Result<()> {
    let path = config::apps_path();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, apps_json(list, removed))?;
    std::fs::rename(&tmp, &path)
}

fn utc_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // days since 1970-01-01 -> civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rest / 3600, rest / 60 % 60)
}

// ------------------------------------------------------------------ changes

#[derive(Default, Debug)]
pub struct Diff {
    pub added: Vec<Keyword>,
    pub removed: Vec<Keyword>,
    /// (old, new): the same app name with a new target (reinstalled, moved)
    pub moved: Vec<(Keyword, Keyword)>,
}

impl Diff {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool { self.added.is_empty() && self.removed.is_empty() && self.moved.is_empty() }
}

/// What changed between two app lists. Apps are the same when they open the
/// same target; an app that vanished while one with the same name appeared
/// counts as moved.
pub fn diff(old: &[Keyword], new: &[Keyword]) -> Diff {
    let key = |k: &Keyword| k.open.to_lowercase();
    let old_keys: HashSet<String> = old.iter().map(key).collect();
    let new_keys: HashSet<String> = new.iter().map(key).collect();
    let mut added: Vec<Keyword> = new.iter().filter(|k| !old_keys.contains(&key(k))).cloned().collect();
    let mut removed: Vec<Keyword> = old.iter().filter(|k| !new_keys.contains(&key(k))).cloned().collect();
    let mut moved = Vec::new();
    removed.retain(|r| {
        let name = normalize(&r.label);
        match added.iter().position(|a| normalize(&a.label) == name) {
            Some(i) => { moved.push((r.clone(), added.remove(i))); false }
            None => true,
        }
    });
    Diff { added, removed, moved }
}

fn keyword_entries(text: &str) -> Vec<(String, String)> {
    let Ok(raw) = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(text) else { return Vec::new() };
    raw.into_iter()
        .filter(|(w, _)| !w.starts_with('_'))
        .filter_map(|(w, v)| Some((w, v.get("open")?.as_str()?.to_string())))
        .collect()
}

/// keywords.json with every `open` that points at an old target of `moved`
/// changed to the new one. The rest of the file (order, spacing, other
/// entries) stays exactly as the user wrote it. Returns the new text and the
/// keywords that changed, or None if nothing had to change.
pub fn repair_keywords(text: &str, moved: &[(Keyword, Keyword)]) -> Option<(String, Vec<String>)> {
    let mut out = text.to_string();
    let mut fixed = Vec::new();
    for (word, open) in keyword_entries(text) {
        let Some((_, new)) = moved.iter().find(|(o, _)| o.open.eq_ignore_ascii_case(&open)) else { continue };
        let (Ok(from), Ok(to)) = (serde_json::to_string(&open), serde_json::to_string(&new.open)) else { continue };
        if out.contains(&from) {
            out = out.replace(&from, &to);
            fixed.push(word);
        }
    }
    if fixed.is_empty() { return None; }
    // never write something the app could not read back
    let ok = keyword_entries(&out).len() == keyword_entries(text).len();
    ok.then_some((out, fixed))
}

/// Keywords in keywords.json that open one of the removed apps.
pub fn stale_keywords(text: &str, removed: &[Keyword]) -> Vec<(String, String)> {
    keyword_entries(text).into_iter()
        .filter_map(|(word, open)| {
            removed.iter().find(|r| r.open.eq_ignore_ascii_case(&open)).map(|r| (word, r.label.clone()))
        })
        .collect()
}

// ------------------------------------------------------------------ scanning

/// Keeps the last known list and turns a fresh scan into apps.json, log
/// lines and keywords.json fixes.
pub struct Updater {
    known: Vec<Keyword>,
    removed: Vec<Keyword>,
    first: bool,
    last_error: Option<String>,
}

impl Default for Updater {
    fn default() -> Self { Self::new() }
}

impl Updater {
    /// Starts from apps.json, so changes made while the wallpaper was not
    /// running are noticed (and logged) at the first scan.
    pub fn new() -> Self {
        let (known, removed) = load_all();
        Updater { known, removed, first: true, last_error: None }
    }

    /// Scans the installed apps. Returns the new list if it changed (always
    /// on the first scan), or None.
    pub fn scan(&mut self) -> Option<Vec<Keyword>> {
        let list = match apps::installed() {
            Ok(l) => { self.last_error = None; l }
            Err(e) => {
                if self.last_error.as_deref() != Some(e.as_str()) {
                    config::log(&format!("could not list installed apps: {e}"));
                    self.last_error = Some(e);
                }
                return None;
            }
        };
        let first = std::mem::replace(&mut self.first, false);
        let mut d = diff(&self.known, &list);
        self.remember(&mut d);
        if first && self.known.is_empty() {
            config::log(&format!("detected {} installed app{}", list.len(), if list.len() == 1 { "" } else { "s" }));
        } else {
            if first { config::log(&format!("{} installed apps", list.len())); }
            for k in &d.added { config::log(&format!("new app detected: {}", k.label)); }
            for k in &d.removed { config::log(&format!("app removed: {}", k.label)); }
            for (o, n) in &d.moved { config::log(&format!("app reinstalled under a new ID: {} ({} -> {})", n.label, o.open, n.open)); }
        }
        self.update_keywords(&d);
        // unchanged: nothing to write (a renamed app still rewrites apps.json)
        if !first && self.known == list { return None; }
        if let Err(e) = save(&list, &self.removed) { config::log(&format!("could not write apps.json: {e}")); }
        self.known = list.clone();
        Some(list)
    }

    /// An app that comes back after it was removed (uninstall, then install
    /// a newer version) counts as moved, so its keywords follow it. Removed
    /// apps are remembered for that.
    fn remember(&mut self, d: &mut Diff) {
        let mut back = Vec::new();
        d.added.retain(|a| {
            let name = normalize(&a.label);
            match self.removed.iter().position(|r| normalize(&r.label) == name) {
                Some(i) => {
                    let old = self.removed.remove(i);
                    if old.open.eq_ignore_ascii_case(&a.open) { return true; } // same ID again: just added
                    back.push((old, a.clone()));
                    false
                }
                None => true,
            }
        });
        d.moved.extend(back);
        for r in &d.removed {
            self.removed.retain(|x| !x.open.eq_ignore_ascii_case(&r.open));
            self.removed.push(r.clone());
        }
        let n = self.removed.len();
        if n > REMEMBER_REMOVED { self.removed.drain(..n - REMEMBER_REMOVED); }
    }

    fn update_keywords(&self, d: &Diff) {
        if d.moved.is_empty() && d.removed.is_empty() { return; }
        let path = config::keywords_path();
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let mut text_now = text.clone();
        if UPDATE_KEYWORDS.load(Ordering::Relaxed) {
            if let Some((new_text, fixed)) = repair_keywords(&text, &d.moved) {
                match std::fs::write(&path, &new_text) {
                    Ok(()) => {
                        config::log(&format!("keywords.json updated for reinstalled apps: {}", fixed.join(", ")));
                        text_now = new_text;
                    }
                    Err(e) => config::log(&format!("could not update keywords.json: {e}")),
                }
            }
        }
        let mut gone: Vec<Keyword> = d.removed.clone();
        if !UPDATE_KEYWORDS.load(Ordering::Relaxed) { gone.extend(d.moved.iter().map(|(o, _)| o.clone())); }
        for (word, label) in stale_keywords(&text_now, &gone) {
            config::log(&format!("keyword '{word}' opens {label}, which is no longer installed"));
        }
    }
}

/// `--update-apps`: one scan, then exit. For scripts or a scheduled task.
/// Returns (apps before, the scan result) - None if the scan failed.
pub fn update_once() -> (Vec<Keyword>, Option<Vec<Keyword>>) {
    let mut u = Updater::new();
    let before = u.known.clone();
    let after = u.scan();
    (before, after)
}

// ------------------------------------------------------------------ change signals

mod signals {
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::*;
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_CommonPrograms, FOLDERID_Programs, KNOWN_FOLDER_FLAG};

    enum Source {
        Folder(HANDLE),
        Key(HKEY, HANDLE),
    }

    /// Change notifications from the Start menu folders and registry keys.
    pub struct Signals {
        sources: Vec<Source>,
        handles: Vec<HANDLE>,
        pub names: Vec<String>,
    }

    const REG_KEYS: [(HKEY, &str); 4] = [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages"),
    ];

    fn known_folder(id: &windows::core::GUID) -> Option<String> {
        unsafe {
            let p: PWSTR = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    }

    impl Signals {
        pub fn new() -> Signals {
            let mut s = Signals { sources: Vec::new(), handles: Vec::new(), names: Vec::new() };
            for id in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] {
                let Some(dir) = known_folder(id) else { continue };
                let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
                if let Ok(h) = unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir.as_str()), true, filter) } {
                    s.sources.push(Source::Folder(h));
                    s.handles.push(h);
                    s.names.push(dir);
                }
            }
            for (root, path) in REG_KEYS {
                unsafe {
                    let mut key = HKEY::default();
                    if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_NOTIFY, &mut key).is_err() { continue; }
                    let Ok(event) = CreateEventW(None, false, false, PCWSTR::null()) else { let _ = RegCloseKey(key); continue };
                    if arm_key(key, event) {
                        s.sources.push(Source::Key(key, event));
                        s.handles.push(event);
                        let root_name = if root == HKEY_CURRENT_USER { "HKCU" } else { "HKLM" };
                        s.names.push(format!(r"{root_name}\{path}"));
                    } else {
                        let _ = RegCloseKey(key);
                        let _ = CloseHandle(event);
                    }
                }
            }
            s
        }

        /// Waits up to `timeout` for a change; Some(index of the source) or None.
        pub fn wait(&self, timeout: std::time::Duration) -> Option<usize> {
            let ms = timeout.as_millis().min(u32::MAX as u128 - 1) as u32;
            if self.handles.is_empty() {
                std::thread::sleep(timeout);
                return None;
            }
            let r = unsafe { WaitForMultipleObjects(&self.handles, false, ms) };
            let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            (i < self.handles.len()).then_some(i)
        }

        /// Asks for the next change of source `i` (notifications fire once).
        pub fn rearm(&self, i: usize) {
            match &self.sources[i] {
                Source::Folder(h) => unsafe { let _ = FindNextChangeNotification(*h); },
                Source::Key(key, event) => { arm_key(*key, *event); }
            }
        }
    }

    fn arm_key(key: HKEY, event: HANDLE) -> bool {
        unsafe {
            RegNotifyChangeKeyValue(key, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(event), true).is_ok()
        }
    }

    impl Drop for Signals {
        fn drop(&mut self) {
            for s in &self.sources {
                unsafe {
                    match s {
                        Source::Folder(h) => { let _ = FindCloseChangeNotification(*h); }
                        Source::Key(key, event) => { let _ = RegCloseKey(*key); let _ = CloseHandle(*event); }
                    }
                }
            }
        }
    }
}

/// The watcher loop: scans at the start, a few times after every reported
/// change and every 10 minutes. `publish` gets each new list and returns
/// false to stop; `run_for` ends the loop after a while (for `--watch-apps`).
pub fn run(mut publish: impl FnMut(Vec<Keyword>) -> bool, run_for: Option<Duration>) {
    let started = Instant::now();
    let end = run_for.map(|d| started + d);
    let signals = signals::Signals::new();
    config::log(&format!("watching {} places for app installs", signals.names.len()));
    let mut updater = Updater::new();
    let mut pending: Vec<Instant> = vec![started];
    let mut last_scan = started;
    loop {
        let mut deadline = pending.iter().copied().min().unwrap_or(last_scan + FALLBACK);
        if let Some(e) = end { deadline = deadline.min(e); }
        if let Some(i) = signals.wait(deadline.saturating_duration_since(Instant::now())) {
            signals.rearm(i);
            let now = Instant::now();
            // a steady stream of changes must not postpone the scan forever
            let overdue = !pending.is_empty() && last_scan + MAX_DELAY <= now;
            pending = RESCANS.iter().map(|s| now + Duration::from_secs(*s)).collect();
            if overdue { pending.push(now); }
            continue;
        }
        let now = Instant::now();
        if end.is_some_and(|e| now >= e) { break; }
        let due = pending.iter().any(|t| *t <= now) || now >= last_scan + FALLBACK;
        if !due { continue; }
        pending.retain(|t| *t > now);
        last_scan = now;
        if !ENABLED.load(Ordering::Relaxed) { continue; }
        if let Some(list) = updater.scan() {
            if !publish(list) { break; }
        }
    }
}

/// Starts the watcher on its own thread; new lists arrive through `tx`.
pub fn start(tx: std::sync::mpsc::Sender<Vec<Keyword>>) {
    std::thread::spawn(move || {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        run(|list| tx.send(list).is_ok(), None);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(label: &str, open: &str) -> Keyword { keyword(label.into(), open.into()) }

    #[test]
    fn diff_finds_added_removed_and_moved() {
        let old = [app("Zen", "shell:AppsFolder\\A"), app("Old Tool", "shell:AppsFolder\\B"), app("Claude", "shell:AppsFolder\\Claude_1!Claude")];
        let new = [app("Zen", "shell:AppsFolder\\a"), app("New Tool", "shell:AppsFolder\\C"), app("Claude", "shell:AppsFolder\\Claude_2!Claude")];
        let d = diff(&old, &new);
        assert_eq!(d.added.iter().map(|k| k.label.as_str()).collect::<Vec<_>>(), ["New Tool"]);
        assert_eq!(d.removed.iter().map(|k| k.label.as_str()).collect::<Vec<_>>(), ["Old Tool"]);
        assert_eq!(d.moved.len(), 1);
        assert_eq!(d.moved[0].1.open, "shell:AppsFolder\\Claude_2!Claude");
        assert!(diff(&new, &new).is_empty());
    }

    #[test]
    fn repairs_moved_keywords_and_keeps_the_rest() {
        let text = "{\n  \"_help\": \"x\",\n  \"claude\": { \"label\": \"Claude\", \"open\": \"shell:AppsFolder\\\\Claude_1!Claude\", \"switch\": true },\n  \"files\":  { \"label\": \"Explorer\", \"open\": \"shell:MyComputerFolder\" }\n}\n";
        let moved = vec![(app("Claude", "shell:AppsFolder\\Claude_1!Claude"), app("Claude", "shell:AppsFolder\\Claude_2!Claude"))];
        let (out, fixed) = repair_keywords(text, &moved).expect("changed");
        assert_eq!(fixed, ["claude"]);
        assert!(out.contains("\"open\": \"shell:AppsFolder\\\\Claude_2!Claude\", \"switch\": true }"));
        assert!(out.contains("\"files\":  { \"label\": \"Explorer\""));
        assert_eq!(out.len(), text.len());
        assert!(repair_keywords(text, &[]).is_none());
        assert!(repair_keywords("not json", &moved).is_none());
    }

    #[test]
    fn reinstalled_app_counts_as_moved() {
        let mut u = Updater { known: Vec::new(), removed: vec![app("Claude", "shell:AppsFolder\\Claude_1!Claude")], first: false, last_error: None };
        let mut d = diff(&[], &[app("Claude", "shell:AppsFolder\\Claude_2!Claude"), app("Zoom", "shell:AppsFolder\\zoom")]);
        u.remember(&mut d);
        assert_eq!(d.moved.len(), 1);
        assert_eq!(d.added.iter().map(|k| k.label.as_str()).collect::<Vec<_>>(), ["Zoom"]);
        assert!(u.removed.is_empty());
        let mut d = diff(&[app("Zoom", "shell:AppsFolder\\zoom")], &[]);
        u.remember(&mut d);
        assert_eq!(u.removed.len(), 1);
    }

    #[test]
    fn reports_keywords_of_removed_apps() {
        let text = r#"{ "dc": { "label": "Discord", "open": "shell:AppsFolder\\com.squirrel.Discord.Discord" }, "files": { "open": "shell:MyComputerFolder" } }"#;
        let removed = [app("Discord", "shell:AppsFolder\\com.squirrel.discord.discord")];
        assert_eq!(stale_keywords(text, &removed), vec![("dc".to_string(), "Discord".to_string())]);
    }

    #[test]
    fn apps_json_round_trip() {
        let list = vec![app("Visual Studio Code", "shell:AppsFolder\\Microsoft.VisualStudioCode"), app("Zoom", "shell:AppsFolder\\zoom")];
        let text = apps_json(&list, &[]);
        assert!(text.contains("\"_help\""));
        assert!(!text.contains("\"removed\""));
        assert_eq!(parse_apps(&text).unwrap().0, list);
        let gone = vec![app("Old", "shell:AppsFolder\\old")];
        assert_eq!(parse_apps(&apps_json(&list, &gone)).unwrap().1, gone);
        assert!(parse_apps("{ broken").is_none());
    }

    #[test]
    fn utc_date_format() {
        let s = utc_now();
        assert_eq!(s.len(), "2026-12-16 17:00 UTC".len(), "{s}");
        assert!(s.starts_with("20"));
    }
}
