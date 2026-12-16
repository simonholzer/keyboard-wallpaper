//! Installed apps from the freedesktop application folders (.desktop entries).
//! A background thread calls `installed()` again every few seconds, so an app
//! installed while the wallpaper runs is picked up without a restart.

use crate::autocomplete::normalize;
use crate::config::Keyword;
use std::collections::HashSet;
use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"));
    dirs.push(data_home);
    let system = std::env::var_os("XDG_DATA_DIRS")
        .map(|v| std::env::split_paths(&v).filter(|p| p.is_absolute()).collect::<Vec<_>>())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]);
    dirs.extend(system);
    // Flatpak and Snap exports are not always listed in XDG_DATA_DIRS.
    dirs.push(home().join(".local/share/flatpak/exports/share"));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    dirs.push(PathBuf::from("/var/lib/snapd/desktop"));
    dirs
}

pub fn app_dirs() -> Vec<PathBuf> {
    data_dirs().into_iter().map(|d| d.join("applications")).collect()
}

/// Reads one .desktop file. Hidden, non-app and display-less entries are skipped.
pub fn parse_desktop_entry(text: &str, id: &str) -> Option<Keyword> {
    let mut in_entry = false;
    let mut is_app = false;
    let mut hidden = false;
    let mut no_display = false;
    let mut has_exec = false;
    let mut name: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') { continue; }
        let Some((key, value)) = line.split_once('=') else { continue; };
        let value = value.trim();
        match key.trim() {
            "Type" => is_app = value == "Application",
            "Name" => if name.is_none() { name = Some(value.to_string()); },
            "Exec" => has_exec = !value.is_empty(),
            "Hidden" => hidden = value == "true",
            "NoDisplay" => no_display = value == "true",
            _ => {}
        }
    }
    if !is_app || hidden || no_display || !has_exec { return None; }
    let label = name?;
    let word = normalize(&label);
    if word.is_empty() { return None; }
    Some(Keyword { word: word.chars().collect(), label, open: id.to_string() })
}

/// Apps found in `dirs`. Earlier folders win when two entries have the same id.
pub fn installed_in(dirs: &[PathBuf]) -> Vec<Keyword> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue; };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") { continue; }
            let Some(id) = path.file_name().and_then(|n| n.to_str()) else { continue; };
            if !seen.insert(id.to_string()) { continue; }
            let Ok(text) = std::fs::read_to_string(&path) else { continue; };
            if let Some(k) = parse_desktop_entry(&text, id) { out.push(k); }
        }
    }
    out.sort_by(|a, b| {
        a.label.to_lowercase().cmp(&b.label.to_lowercase()).then_with(|| a.label.cmp(&b.label))
    });
    out
}

pub fn installed() -> Vec<Keyword> {
    installed_in(&app_dirs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("kw-apps-{tag}-{}-{nanos}-{n}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }
        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).unwrap();
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn desktop(name: &str, exec: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n")
    }

    #[test]
    fn parses_desktop_apps() {
        let text = "[Desktop Entry]\nType=Application\nName=Visual Studio Code\nName[de]=Code\nExec=code %F\n\n[Desktop Action new]\nName=New Window\n";
        let app = parse_desktop_entry(text, "visual-studio-code.desktop").unwrap();
        assert_eq!(app.label, "Visual Studio Code");
        assert_eq!(app.word, "visualstudiocode".chars().collect::<Vec<_>>());
        assert_eq!(app.open, "visual-studio-code.desktop");
    }

    #[test]
    fn skips_hidden_and_invalid_entries() {
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Application\nName=Hidden\nExec=x\nHidden=true\n", "a.desktop").is_none());
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Application\nName=Helper\nExec=x\nNoDisplay=true\n", "a.desktop").is_none());
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Link\nName=Link\nExec=x\n", "a.desktop").is_none());
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Application\nName=NoExec\n", "a.desktop").is_none());
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Application\nExec=x\n", "a.desktop").is_none());
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Application\nName[de]=Nur Deutsch\nExec=x\n", "a.desktop").is_none());
    }

    #[test]
    fn detects_new_apps_and_skips_duplicate_ids() {
        let system = TempDir::new("system");
        let user = TempDir::new("user");
        system.write("visual-code.desktop", &desktop("Visual Studio Code", "code %F"));
        let first = installed_in(&[user.0.clone(), system.0.clone(), system.0.join("missing")]);
        assert_eq!(first.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), vec!["Visual Studio Code"]);

        // A newly installed app appears on the next scan.
        user.write("google-chrome.desktop", &desktop("Google Chrome", "google-chrome %U"));
        let second = installed_in(&[user.0.clone(), system.0.clone()]);
        assert_eq!(second.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), vec!["Google Chrome", "Visual Studio Code"]);

        // Same id in the user folder replaces the system entry; hidden entries hide the system one.
        user.write("visual-code.desktop", &desktop("Visual Studio Code Insiders", "code-insiders %F"));
        user.write("hidden.desktop", &desktop("Hidden App", "hidden"));
        system.write("hidden.desktop", &desktop("System Hidden", "hidden"));
        user.write("hidden.desktop", "[Desktop Entry]\nType=Application\nName=Hidden App\nExec=hidden\nHidden=true\n");
        let third = installed_in(&[user.0.clone(), system.0.clone()]);
        assert_eq!(third.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), vec!["Google Chrome", "Visual Studio Code Insiders"]);
    }
}
