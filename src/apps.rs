//! Installed apps from Windows' Applications folder (the Start menu's
//! "All apps" list). This includes classic desktop programs and Store apps.
//! The app watcher (appwatch.rs) calls `installed()` again whenever Windows
//! reports an install or uninstall, so new apps show up without a restart.

use crate::autocomplete::normalize;
use crate::config::Keyword;
use std::collections::HashSet;
use windows::core::PWSTR;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

pub fn installed() -> Result<Vec<Keyword>, String> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
            .map_err(|e| format!("Applications folder: {e}"))?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)
            .map_err(|e| format!("applications list: {e}"))?;

        let mut out = Vec::new();
        let mut seen = HashSet::new();
        loop {
            let mut batch: [Option<IShellItem>; 64] = std::array::from_fn(|_| None);
            let mut got = 0u32;
            if items.Next(&mut batch, Some(&mut got)).is_err() || got == 0 { break; }
            for item in batch.into_iter().take(got as usize).flatten() {
                let Some(name) = display_name(&item, SIGDN_NORMALDISPLAY) else { continue };
                let Some(id) = display_name(&item, SIGDN_PARENTRELATIVEPARSING) else { continue };
                let name = name.trim().to_string();
                let id = id.trim().to_string();
                if !wanted(&name, &id) { continue; }
                let word = normalize(&name);
                if word.is_empty() || !seen.insert(word.clone()) { continue; }
                let open = format!("shell:AppsFolder\\{id}");
                out.push(Keyword { word: word.chars().collect(), label: name, open, ..Default::default() });
            }
        }
        out.sort_by(|a, b| {
            a.label.to_lowercase().cmp(&b.label.to_lowercase()).then_with(|| a.label.cmp(&b.label))
        });
        Ok(out)
    }
}

/// Leaves out entries nobody wants to open by accident from autocomplete:
/// broken names (a raw resource string), uninstallers and documents such as
/// read-me files or help pages that installers put into the Start menu.
pub fn wanted(name: &str, id: &str) -> bool {
    if name.is_empty() || id.is_empty() || name.starts_with("@{") { return false; }
    let lower = name.to_lowercase();
    if ["uninstall", "deinstall", "désinstaller", "desinstalar", "disinstalla"].iter().any(|w| lower.contains(w)) {
        return false;
    }
    let id = id.to_lowercase();
    ![".txt", ".pdf", ".chm", ".rtf", ".htm", ".html", ".md", ".log", ".ini"].iter().any(|ext| id.ends_with(ext))
}

unsafe fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    let p: PWSTR = item.GetDisplayName(kind).ok()?;
    if p.is_null() { return None; }
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

#[cfg(test)]
mod tests {
    use super::wanted;

    #[test]
    fn skips_uninstallers_and_documents() {
        assert!(wanted("Visual Studio Code", "Microsoft.VisualStudioCode"));
        assert!(wanted("Google Chrome", "Chrome"));
        assert!(!wanted("Uninstall Zoom", "{7C5A40EF}\\Zoom\\uninstall.exe"));
        assert!(!wanted("7-Zip Deinstallieren", "x"));
        assert!(!wanted("Read me", "{6D809377}\\App\\readme.txt"));
        assert!(!wanted("Help", "C:\\App\\help.CHM"));
        assert!(!wanted("@{Microsoft.Foo?ms-resource://x}", "Microsoft.Foo!App"));
        assert!(!wanted("", "x"));
    }
}
