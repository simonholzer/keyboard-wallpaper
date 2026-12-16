//! Installed apps from Windows' Applications folder (the Start menu's
//! "All apps" list). This includes classic desktop programs and Store apps.
//! A background thread calls `installed()` again every few seconds, so an app
//! installed while the wallpaper runs is picked up without a restart.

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
                // Skip broken Start menu entries whose name is a raw resource.
                if name.is_empty() || id.is_empty() || name.starts_with("@{") { continue; }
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

unsafe fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    let p: PWSTR = item.GetDisplayName(kind).ok()?;
    if p.is_null() { return None; }
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}
