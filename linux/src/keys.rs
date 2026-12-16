//! Global key presses from the input devices (/dev/input/event*), so keys
//! light up while you type anywhere - on X11 and Wayland alike. Only key
//! codes are used here (which key moved); what you type is only worked out
//! while the desktop itself has the focus (see main.rs).
//!
//! Reading the devices needs membership in the "input" group. Without it the
//! keys only light up while the desktop has the focus.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// evdev key code -> code of the key in the layout (PC scan codes, +0xE000
/// for "extended" keys). For the main block they are the same numbers.
pub fn layout_code(ev: u16) -> u32 {
    match ev {
        97 => 0xE01D,  // right Ctrl
        100 => 0xE038, // AltGr / right Alt
        125 => 0xE05B, // left Super
        126 => 0xE05C, // right Super
        127 => 0xE05D, // Menu
        c => c as u32,
    }
}

/// Starts watching all keyboards (and ones plugged in later). `send` gets
/// (evdev code, down) for every press and release. Returns false if no
/// keyboard could be opened at all (missing permission).
pub fn watch(send: fn(u16, bool)) -> bool {
    let opened: Arc<Mutex<HashSet<std::path::PathBuf>>> = Arc::default();
    let any = scan(&opened, send);
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        scan(&opened, send);
    });
    any
}

fn scan(opened: &Arc<Mutex<HashSet<std::path::PathBuf>>>, send: fn(u16, bool)) -> bool {
    let mut any = false;
    let Ok(dir) = std::fs::read_dir("/dev/input") else { return false };
    for entry in dir.flatten() {
        let path = entry.path();
        if !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event")) { continue; }
        if opened.lock().unwrap().contains(&path) { any = true; continue; }
        let Ok(mut dev) = evdev::Device::open(&path) else { continue };
        let is_keyboard = dev.supported_keys().is_some_and(|k| k.contains(evdev::Key::KEY_A) && k.contains(evdev::Key::KEY_SPACE));
        if !is_keyboard { continue; }
        any = true;
        opened.lock().unwrap().insert(path.clone());
        let opened = opened.clone();
        std::thread::spawn(move || {
            loop {
                let Ok(events) = dev.fetch_events() else { break };
                for e in events {
                    if e.event_type() == evdev::EventType::KEY && e.value() != 2 {
                        send(e.code(), e.value() == 1);
                    }
                }
            }
            opened.lock().unwrap().remove(&path); // unplugged
        });
    }
    any
}
