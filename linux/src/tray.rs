//! The icon in the system tray / top bar (StatusNotifierItem). GNOME needs the
//! "AppIndicator" extension for it (Ubuntu has it built in).

use crate::Action;

pub struct Tray {
    pub paused: bool,
    pub autostart: bool,
    pub installed: bool,
    pub icon: Vec<u8>, // 32x32 ARGB32, network byte order
    pub send: fn(Action),
}

impl ksni::Tray for Tray {
    fn id(&self) -> String { "keyboard-wallpaper".into() }
    fn title(&self) -> String { "Keyboard Wallpaper".into() }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon { width: 32, height: 32, data: self.icon.clone() }]
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{CheckmarkItem, StandardItem};
        let item = |label: &str, a: Action| -> ksni::MenuItem<Self> {
            StandardItem { label: label.into(), activate: Box::new(move |t: &mut Self| (t.send)(a)), ..Default::default() }.into()
        };
        let check = |label: &str, on: bool, a: Action| -> ksni::MenuItem<Self> {
            CheckmarkItem { label: label.into(), checked: on, activate: Box::new(move |t: &mut Self| (t.send)(a)), ..Default::default() }.into()
        };
        vec![
            check("Pause", self.paused, Action::Pause),
            ksni::MenuItem::Separator,
            item("Settings…", Action::Settings),
            item("Keywords…", Action::Keywords),
            item("Open settings folder", Action::Folder),
            ksni::MenuItem::Separator,
            check("Start at login", self.autostart, Action::Autostart),
            if self.installed { item("Uninstall", Action::Uninstall) } else { item("Install on this PC", Action::Install) },
            ksni::MenuItem::Separator,
            item("Quit", Action::Quit),
        ]
    }
}
