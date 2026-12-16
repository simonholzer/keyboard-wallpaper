#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
//! Keyboard Wallpaper - a live desktop wallpaper that shows a keyboard outline,
//! lights up the keys you press and shows what you type on the desktop.
//! Typing a keyword on the desktop opens a program.

mod apps;
mod appwatch;
mod autocomplete;
mod config;
mod desktop;
mod focus;
mod gpu;
mod input;
mod install;
mod layout;
mod render;
mod text;

use config::{Keyword, Settings, Watched};
use render::{Area, KeyVis, Renderer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_LAUNCH: u32 = WM_APP + 2;
const WM_WINKEY: u32 = WM_APP + 3;
const TIMER_ANIM: usize = 1;
const TIMER_HOUSEKEEPING: usize = 2;
const TIMER_FOCUS: usize = 3;
const ID_PAUSE: usize = 1;
const ID_SETTINGS: usize = 2;
const ID_KEYWORDS: usize = 3;
const ID_FOLDER: usize = 4;
const ID_AUTOSTART: usize = 5;
const ID_QUIT: usize = 6;
const ID_INSTALL: usize = 7;
const ID_UNINSTALL: usize = 8;

struct App {
    host: HWND,
    wall: HWND,
    placement: Option<desktop::Placement>,
    gpu: Option<gpu::Gpu>,
    dirty: bool,
    renderer: Renderer,
    settings: Settings,
    settings_file: Watched,
    keywords: Vec<Keyword>,
    keywords_file: Watched,
    layout_kind: layout::Kind,
    keys: Vec<layout::Key>,
    vis: Vec<KeyVis>,
    index: HashMap<u32, usize>,
    held: HashMap<u32, u32>, // key code -> vk, keys currently down
    line: text::Line,
    translator: input::Translator,
    matcher: input::Matcher,
    suggestion: Option<Keyword>,
    all_apps: Vec<Keyword>,              // installed apps (apps.json, kept up to date by appwatch.rs)
    discovered: Vec<Keyword>,            // ... minus hiddenApps, or nothing with discoverApps off
    apps_rx: std::sync::mpsc::Receiver<Vec<Keyword>>,
    swallow_up: Option<u32>,             // key whose release is held back (Enter/Tab that opened an app)
    launches: Vec<Keyword>,
    paused: bool,
    busy: bool,
    animating: bool,
    taskbar_created: u32,
    shell_hook: u32,
    watch: Option<focus::Watch>,           // after a keyword: find its window and bring it forward
    flashed: Vec<HWND>,                    // windows that flashed in the taskbar meanwhile
    focus_tries: u32,
    win_held: bool,                        // a Windows key is down ...
    win_other: bool,                       // ... and another key was pressed meanwhile
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static HOOK: RefCell<Option<HHOOK>> = const { RefCell::new(None) };
}

/// Runs `f` with the app state, unless it is busy (re-entered from a modal loop).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--screenshot") {
        screenshot(&args[2..]);
        return;
    }

    let flag = |f: &str| args.iter().any(|a| a == f);
    if flag("--update-apps") || flag("--watch-apps") {
        app_cli(&args);
        return;
    }
    if flag("--uninstall") {
        // from Settings > Apps
        if install::ask("Remove Keyboard Wallpaper from this PC?\n\nYour settings and keywords in %APPDATA%\\Keyboard Wallpaper are kept.", "Uninstall Keyboard Wallpaper") {
            install::close_running();
            desktop::restore_wallpaper();
            install::uninstall();
        }
        return;
    }
    if flag("--wait") { install::wait_for_mutex_free(15_000); }

    // only one copy
    let mutex = unsafe { CreateMutexW(None, false, install::MUTEX) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // a downloaded (newer?) copy started while the installed one runs: offer to update
        if !install::running_installed() && install::exe().exists()
            && (flag("--install") || install::ask(&format!("Keyboard Wallpaper is already running.\n\nReplace the installed version with this one ({})?", env!("CARGO_PKG_VERSION")), "Keyboard Wallpaper")) {
            if let Ok(m) = mutex { unsafe { let _ = CloseHandle(m); } }
            install::close_running();
            match install::install(&icon_pixels(true)) {
                Ok(()) => install::start_installed(std::env::current_exe().ok().as_deref()),
                Err(e) => install::tell(&format!("Could not update: {e}")),
            }
        }
        return;
    }
    let _mutex = mutex;
    if flag("--install") && !install::running_installed() {
        match install::install(&icon_pixels(true)) {
            Ok(()) => { if let Ok(m) = _mutex { unsafe { let _ = CloseHandle(m); } } install::start_installed(std::env::current_exe().ok().as_deref()); }
            Err(e) => install::tell(&format!("Could not install: {e}")),
        }
        return;
    }

    config::ensure_files();
    config::reset_log();
    config::log(&format!("Keyboard Wallpaper {} started", env!("CARGO_PKG_VERSION")));
    let installed_from = args.iter().position(|a| a == "--installed-from").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        for (name, proc_) in [(w!("KeyboardWallpaperHost"), Some(host_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT)), (w!("KeyboardWallpaperWall"), Some(wall_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT))] {
            let wc = WNDCLASSW { lpfnWndProc: proc_, hInstance: hinst, lpszClassName: name, hCursor: cursor, ..Default::default() };
            RegisterClassW(&wc);
        }
        let host = CreateWindowExW(WS_EX_TOOLWINDOW, w!("KeyboardWallpaperHost"), w!("Keyboard Wallpaper"), WS_POPUP,
                                   0, 0, 0, 0, None, None, Some(hinst), None).expect("host window");
        let Ok(renderer) = Renderer::new() else { config::log("Direct2D not available"); return };

        let (apps_tx, apps_rx) = std::sync::mpsc::channel();
        let mut app = App {
            host, wall: HWND::default(), placement: None, gpu: None, dirty: true, renderer,
            settings: Settings::default(), settings_file: Watched::new(config::settings_path()),
            keywords: Vec::new(), keywords_file: Watched::new(config::keywords_path()),
            layout_kind: layout::Kind::Iso, keys: Vec::new(), vis: Vec::new(), index: HashMap::new(),
            held: HashMap::new(), line: text::Line::default(), translator: input::Translator::new(),
            matcher: input::Matcher::default(), suggestion: None,
            all_apps: appwatch::load(), discovered: Vec::new(), apps_rx, swallow_up: None, launches: Vec::new(),
            paused: false, busy: false, animating: false,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            shell_hook: RegisterWindowMessageW(w!("SHELLHOOK")),
            watch: None,
            flashed: Vec::new(),
            focus_tries: 0,
            win_held: false,
            win_other: false,
        };
        reload_config(&mut app);
        filter_apps(&mut app);
        APP.with(|a| *a.borrow_mut() = Some(app));
        appwatch::start(apps_tx);

        create_wall();
        add_tray(host);
        let _ = RegisterShellHookWindow(host); // new / flashing windows (see focus.rs)
        if let Some(from) = &installed_from {
            let removed = install::remove_download(from);
            notify(host, "Keyboard Wallpaper is installed",
                   if removed { "It starts with Windows and is in the Start menu. The downloaded file was removed." }
                   else { "It starts with Windows and is in the Start menu. You can delete the downloaded file." });
        }

        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(hinst), 0);
        match hook {
            Ok(h) => HOOK.with(|x| *x.borrow_mut() = Some(h)),
            Err(e) => config::log(&format!("keyboard hook failed: {e}")),
        }
        // repaint when the window in front changes (leaving a full-screen game)
        let _win_event = SetWinEventHook(0x0003 /* EVENT_SYSTEM_FOREGROUND */, 0x0003, None,
                                         Some(foreground_changed), 0, 0, 0 /* WINEVENT_OUTOFCONTEXT */);
        SetTimer(Some(host), TIMER_HOUSEKEEPING, 500, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        shutdown();
    }
}

// ------------------------------------------------------------------ wallpaper window

fn create_wall() {
    let Some(host) = with_app(|a| a.host) else { return };
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let Ok(wall) = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("KeyboardWallpaperWall"), w!(""),
                                       WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst), None) else {
            config::log("could not create the wallpaper window");
            return;
        };
        let placement = desktop::attach(wall);
        match &placement {
            Some(p) => config::log(&format!("attached to the desktop ({:?}), area {}x{}", p.mode,
                                            p.rect.right - p.rect.left, p.rect.bottom - p.rect.top)),
            None => config::log("could not find the desktop window - will retry"),
        }
        let ok = placement.is_some();
        with_app(|a| { a.wall = wall; a.placement = placement; a.gpu = None; a.dirty = true; });
        if !ok { let _ = DestroyWindow(wall); with_app(|a| a.wall = HWND::default()); }
        let _ = host;
        request_frame();
    }
}

fn destroy_wall() {
    if let Some(wall) = with_app(|a| { let w = a.wall; a.wall = HWND::default(); a.gpu = None; a.placement = None; w }) {
        if !wall.0.is_null() { unsafe { let _ = DestroyWindow(wall); } }
    }
}

/// Asks for a new frame; frames are drawn on the timer (about 60 per second)
/// only while something changes or moves - an idle wallpaper costs nothing.
fn request_frame() {
    with_app(|a| {
        a.dirty = true;
        if !a.animating && !a.wall.0.is_null() && !a.paused {
            unsafe { SetTimer(Some(a.host), TIMER_ANIM, 15, None); }
            a.animating = true;
        }
    });
}

fn frame_tick() {
    with_app(|a| {
        let skip = a.paused || a.wall.0.is_null()
            || (a.settings.pause_in_fullscreen && desktop::fullscreen_app());
        if (!a.dirty && !a.busy) || skip {
            unsafe { let _ = KillTimer(Some(a.host), TIMER_ANIM); }
            a.animating = false;
            return;
        }
        a.dirty = false;
        let Some(p) = &a.placement else { return };
        let (w, h) = ((p.rect.right - p.rect.left) as u32, (p.rect.bottom - p.rect.top) as u32);
        if a.gpu.is_none() {
            match gpu::Gpu::new(&a.renderer.d2d, a.wall, w, h) {
                Ok(g) => a.gpu = Some(g),
                Err(e) => { config::log(&format!("graphics setup failed: {e}")); return; }
            }
        }
        let area = Area {
            x: (p.primary.left - p.rect.left) as f32, y: (p.primary.top - p.rect.top) as f32,
            w: (p.primary.right - p.primary.left) as f32, h: (p.primary.bottom - p.primary.top) as f32,
        };
        let g = a.gpu.take().unwrap();
        let mut busy = false;
        let r = g.frame(|rt| {
            let suggestion = a.suggestion.as_ref().map(|k| k.label.as_str());
            busy = a.renderer.draw(rt, &a.settings, &a.keys, &a.vis, &mut a.line, suggestion, area, Instant::now());
        });
        a.busy = busy;
        match r {
            Ok(()) => a.gpu = Some(g),
            Err(e) => { config::log(&format!("drawing failed, recreating graphics: {e}")); a.dirty = true; }
        }
    });
}

// ------------------------------------------------------------------ keyboard

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo == focus::INJECTED_TAG {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let extended = k.flags.0 & LLKHF_EXTENDED.0 != 0;
        let hold_back = win_key(k.vkCode, down);
        let swallow = on_key(k.vkCode, k.scanCode, extended, down);
        // keys held back: a lone Windows key release when winKeyShowsDesktop
        // is on (it is sent again right away, see WM_WINKEY), and the Enter or
        // Tab press (and its release) that opened a suggested app - otherwise
        // Explorer would also open the desktop icon its type-ahead selected
        if hold_back || swallow { return LRESULT(1); }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Tracks the Windows key; true if this is the release of a Windows key that
/// was pressed on its own and should show the desktop instead of Start.
fn win_key(vk: u32, down: bool) -> bool {
    with_app(|a| {
        if vk != 0x5B && vk != 0x5C {
            if down && a.win_held { a.win_other = true; }
            return false;
        }
        if down {
            if !a.win_held { a.win_held = true; a.win_other = false; }
            return false;
        }
        let alone = a.win_held && !a.win_other;
        a.win_held = false;
        let m = input::current_mods();
        if alone && a.settings.win_key_shows_desktop && !(m.shift || m.ctrl || m.alt) {
            unsafe { let _ = PostMessageW(Some(a.host), WM_WINKEY, WPARAM(vk as usize), LPARAM(0)); }
            return true;
        }
        false
    }).unwrap_or(false)
}

/// Handles a key press or release; true if the key must not reach Windows.
fn on_key(vk: u32, sc: u32, extended: bool, down: bool) -> bool {
    let mods = input::current_mods();
    let mut swallow = false;
    let launch = with_app(|a| {
        let code = input::key_code(vk, sc, extended);
        let now = Instant::now();
        let idx = a.index.get(&code).copied();
        if !down {
            a.held.remove(&code);
            if let Some(i) = idx { a.vis[i].held = false; a.vis[i].last_up = Some(now); }
            if a.swallow_up == Some(vk) { a.swallow_up = None; swallow = true; }
            return false;
        }
        // auto-repeat of a held-back Enter/Tab
        if a.swallow_up == Some(vk) { swallow = true; return false; }
        let repeat = a.held.insert(code, vk).is_some();
        if let Some(i) = idx { a.vis[i].held = true; }
        if vk == 0x14 && !repeat { a.translator.caps = !a.translator.caps; }

        // text and keywords only while the desktop itself has the focus
        if !input::on_desktop() {
            end_session(a);
            return false;
        }
        // Tab or Enter opens the proposed app. Space keeps typing a long name.
        if !repeat && matches!(vk, 0x09 | 0x0D) {
            if let Some(app) = accept_suggestion(a, now) {
                a.launches.push(app);
                a.swallow_up = Some(vk);
                swallow = true;
                return true;
            }
        }
        let Some(typed) = a.translator.translate(vk, sc, mods) else { return false };
        match &typed {
            input::Typed::Text(s) => {
                // A new session must not revive letters that were fading out.
                if a.matcher.is_empty() && !a.line.held { a.line.discard(); }
                a.line.push(s, a.settings.text_stay);
                a.line.hold();
            }
            input::Typed::Backspace => {
                a.line.backspace();
                a.line.hold();
            }
            input::Typed::Clear => { a.line.clear(); }
        }
        if let Some(hit) = a.matcher.feed(&typed, code, &a.keywords) {
            for c in &hit.codes {
                if let Some(&i) = a.index.get(c) { a.vis[i].kw_at = Some(now); }
            }
            a.line.mark_keyword(hit.keyword.word.len());
            a.line.release(a.settings.text_stay);
            a.suggestion = None;
            a.launches.push(hit.keyword);
            return true;
        }
        if a.matcher.is_empty() && matches!(typed, input::Typed::Backspace) {
            a.line.release(a.settings.text_stay);
        }
        refresh_suggestion(a);
        false
    });
    if launch == Some(true) {
        if let Some(host) = with_app(|a| a.host) {
            unsafe { let _ = PostMessageW(Some(host), WM_LAUNCH, WPARAM(0), LPARAM(0)); }
        }
    }
    request_frame();
    swallow
}

unsafe extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    if !input::on_desktop() { with_app(end_session); }
    request_frame();
}

// ------------------------------------------------------------------ config

fn reload_config(a: &mut App) -> bool {
    let mut changed = false;
    if let Some(text) = a.settings_file.changed() {
        match config::parse_settings(&text) {
            Ok(s) => {
                a.settings = s;
                changed = true;
                appwatch::ENABLED.store(a.settings.discover_apps, std::sync::atomic::Ordering::Relaxed);
                appwatch::UPDATE_KEYWORDS.store(a.settings.update_keywords, std::sync::atomic::Ordering::Relaxed);
                filter_apps(a);
                config::log("settings loaded");
            }
            Err(e) => config::log(&format!("settings.json has an error, keeping the old settings: {e}")),
        }
        let kind = match a.settings.layout.as_str() {
            "iso" => layout::Kind::Iso,
            "ansi" => layout::Kind::Ansi,
            _ => layout::detect(),
        };
        if kind != a.layout_kind || a.keys.is_empty() {
            a.layout_kind = kind;
            a.keys = layout::keys(kind);
            a.vis = vec![KeyVis::default(); a.keys.len()];
            a.index = a.keys.iter().enumerate().map(|(i, k)| (k.sc, i)).collect();
        }
        a.busy = true;
    }
    if let Some(text) = a.keywords_file.changed() {
        match config::parse_keywords(&text) {
            Ok(k) => {
                config::log(&format!("keywords loaded: {}", k.iter().map(|k| k.word.iter().collect::<String>()).collect::<Vec<_>>().join(", ")));
                a.keywords = k;
                changed = true;
            }
            Err(e) => config::log(&format!("keywords.json has an error, keeping the old keywords: {e}")),
        }
    }
    if changed { refresh_suggestion(a); }
    changed
}

fn refresh_suggestion(a: &mut App) {
    // With the text bar hidden there is nothing to show, so do not accept a
    // suggestion that the user cannot see either.
    a.suggestion = if a.settings.text_bar {
        autocomplete::top_suggestion(&a.matcher.text(), &a.keywords, &a.discovered)
    } else {
        None
    };
}

fn end_session(a: &mut App) {
    a.matcher.reset();
    a.suggestion = None;
    a.line.release(a.settings.text_stay);
}

/// Opens the currently proposed app: green flash, typed-word highlight, then
/// the launch queue takes over.
fn accept_suggestion(a: &mut App, now: Instant) -> Option<Keyword> {
    let app = a.suggestion.clone()?;
    let codes = a.matcher.codes();
    let n = a.matcher.len();
    for c in codes {
        if let Some(&i) = a.index.get(&c) { a.vis[i].kw_at = Some(now); }
    }
    a.line.mark_keyword(n);
    a.line.release(a.settings.text_stay);
    end_session(a);
    Some(app)
}

/// The installed apps autocomplete may suggest: all of them minus
/// `hiddenApps`, or none while `discoverApps` is off.
fn filter_apps(a: &mut App) {
    a.discovered = if a.settings.discover_apps {
        a.all_apps.iter().filter(|k| !config::is_hidden(&k.label, &a.settings.hidden_apps)).cloned().collect()
    } else {
        Vec::new()
    };
    refresh_suggestion(a);
}

/// Picks up new app lists from the watcher thread (appwatch.rs, which also
/// logs what changed and keeps apps.json up to date).
fn receive_apps(a: &mut App) -> bool {
    let mut updated = false;
    while let Ok(list) = a.apps_rx.try_recv() {
        a.all_apps = list;
        updated = true;
    }
    if updated { filter_apps(a); }
    updated
}

/// `--update-apps`: refresh apps.json once and print what changed.
/// `--watch-apps [seconds]`: run the watcher without the wallpaper (default
/// 60 s) and print every change - for testing and troubleshooting.
fn app_cli(args: &[String]) {
    // print to the console we were started from, if any
    unsafe { let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS); }
    let _ = std::fs::create_dir_all(config::dir());
    if args.iter().any(|a| a == "--update-apps") {
        let (before, after) = appwatch::update_once();
        match after {
            Some(list) if !before.is_empty() && list == before => println!("apps.json is up to date: {} apps", list.len()),
            Some(list) => {
                let d = appwatch::diff(&before, &list);
                println!("apps.json updated: {} apps ({} new, {} removed, {} moved)", list.len(), d.added.len(), d.removed.len(), d.moved.len());
                // the very first run lists everything: just the count then
                if !before.is_empty() { for k in &d.added { println!("  + {}", k.label); } }
                for k in &d.removed { println!("  - {}", k.label); }
                for (_, n) in &d.moved { println!("  ~ {}", n.label); }
            }
            None if before.is_empty() => println!("could not list the installed apps, see {}", config::log_path().display()),
            None => println!("apps.json is up to date: {} apps", before.len()),
        }
        println!("{}", config::apps_path().display());
        return;
    }
    let secs = args.iter().position(|a| a == "--watch-apps").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(60u64);
    println!("watching for app installs for {secs} s ...");
    let mut prev: Option<Vec<Keyword>> = None;
    appwatch::run(|list| {
        match &prev {
            None => println!("{} apps", list.len()),
            Some(old) => {
                let d = appwatch::diff(old, &list);
                for k in &d.added { println!("+ {}  ({})", k.label, k.open); }
                for k in &d.removed { println!("- {}", k.label); }
                for (_, n) in &d.moved { println!("~ {}  ({})", n.label, n.open); }
            }
        }
        prev = Some(list);
        true
    }, Some(std::time::Duration::from_secs(secs)));
    println!("done");
}

fn housekeeping() {
    let state = with_app(|a| {
        let config_updated = reload_config(a);
        let apps_updated = receive_apps(a);
        // key-up events can get lost (Win+L, UAC prompts): release what Windows no longer reports
        let now = Instant::now();
        let stuck: Vec<u32> = a.held.iter()
            .filter(|(_, vk)| unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(**vk as i32) } as u16 & 0x8000 == 0)
            .map(|(c, _)| *c).collect();
        for c in stuck {
            a.held.remove(&c);
            if let Some(&i) = a.index.get(&c) { a.vis[i].held = false; a.vis[i].last_up = Some(now); }
        }
        // Only a real idle pause ends the typing session. While keys keep
        // coming, the suggestion and typed name stay on screen.
        let idle = std::time::Duration::from_secs_f32(a.settings.text_stay.max(autocomplete::IDLE_SECONDS));
        let expired = !a.matcher.is_empty() && a.matcher.expired(now, idle);
        if expired { end_session(a); }
        let need_wall = !a.paused && (a.wall.0.is_null() || !unsafe { IsWindow(Some(a.wall)) }.as_bool());
        (need_wall, expired || config_updated || apps_updated)
    });
    if let Some((need_wall, redraw)) = state {
        if need_wall { destroy_wall(); create_wall(); }
        if redraw { request_frame(); }
    }
    if with_app(|a| a.busy) == Some(true) { request_frame(); }
}

// ------------------------------------------------------------------ host window, tray

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (taskbar_created, shell_hook) = with_app(|a| (a.taskbar_created, a.shell_hook)).unwrap_or((0, 0));
    match msg {
        WM_TIMER if wp.0 == TIMER_ANIM => { frame_tick(); LRESULT(0) }
        WM_TIMER if wp.0 == TIMER_HOUSEKEEPING => { housekeeping(); LRESULT(0) }
        WM_TIMER if wp.0 == TIMER_FOCUS => { focus_tick(hwnd); LRESULT(0) }
        m if m == shell_hook && m != 0 => { on_shell_event(hwnd, wp.0, HWND(lp.0 as *mut core::ffi::c_void)); LRESULT(0) }
        WM_LAUNCH => {
            let list = with_app(|a| std::mem::take(&mut a.launches)).unwrap_or_default();
            if let Some(k) = list.last() {
                let watch = focus::Watch::new(&k.open, 8);
                with_app(|a| { a.watch = Some(watch); a.flashed.clear(); a.focus_tries = 0; });
                focus::allow_next_launch();
                unsafe { SetTimer(Some(hwnd), TIMER_FOCUS, 150, None); }
            }
            for k in list {
                if k.switch {
                    let exe = k.process.clone().or_else(|| focus::target_exe(&k.open));
                    let app_id = k.app_id.clone().or_else(|| focus::target_app_id(&k.open));
                    match exe.as_deref().and_then(|e| focus::running_window(e, app_id.as_deref())) {
                        Some(win) => {
                            config::log(&format!("keyword '{}' -> switching to '{}'", k.word.iter().collect::<String>(), focus::title(win)));
                            // bring it forward now, and retry for a moment if Windows refuses
                            if focus::bring_to_front(win) != Some(true) {
                                with_app(|a| a.flashed = vec![win]);
                            } else {
                                with_app(|a| a.watch = None);
                            }
                            continue;
                        }
                        None if exe.is_none() => config::log(&format!("keyword '{}': can't tell which program it opens - add \"process\": \"name.exe\"", k.word.iter().collect::<String>())),
                        None => {}
                    }
                }
                match input::launch(&k.open) {
                    Ok(()) => config::log(&format!("opened '{}' -> {}", k.label, k.open)),
                    Err(e) => config::log(&format!("could not open {}: {e}", k.open)),
                }
            }
            LRESULT(0)
        }
        WM_WINKEY => { focus::win_key_to_desktop(wp.0 as u16); LRESULT(0) }
        WM_TRAY => {
            let event = (lp.0 as u32) & 0xFFFF;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU { unsafe { show_menu(hwnd) }; }
            if event == WM_LBUTTONDBLCLK { open_in_editor(&config::settings_path()); }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wp.0 & 0xFFFF {
                ID_PAUSE => toggle_pause(),
                ID_SETTINGS => open_in_editor(&config::settings_path()),
                ID_KEYWORDS => open_in_editor(&config::keywords_path()),
                ID_FOLDER => open_folder(),
                ID_AUTOSTART => config::set_autostart(!config::autostart_enabled()),
                ID_QUIT => unsafe { PostQuitMessage(0) },
                ID_INSTALL => install_from_tray(),
                ID_UNINSTALL => {
                    if install::ask("Remove Keyboard Wallpaper from this PC?\n\nYour settings and keywords in %APPDATA%\\Keyboard Wallpaper are kept.", "Uninstall Keyboard Wallpaper") {
                        install::uninstall();
                        unsafe { PostQuitMessage(0) };
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => { destroy_wall(); create_wall(); LRESULT(0) }
        WM_ENDSESSION => { shutdown(); LRESULT(0) }
        // "taskkill" / Task Manager "End task": quit cleanly (restores the normal wallpaper)
        WM_CLOSE => { unsafe { PostQuitMessage(0) }; LRESULT(0) }
        m if m == taskbar_created && m != 0 => {
            // Explorer restarted: tray icon and desktop windows are new
            unsafe { add_tray(hwnd) };
            destroy_wall();
            create_wall();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn wall_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe { BeginPaint(hwnd, &mut ps); let _ = EndPaint(hwnd, &ps); }
            request_frame();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => {
            with_app(|a| if a.wall == hwnd { a.wall = HWND::default(); a.gpu = None; });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// A window was created or flashes in the taskbar while a keyword's window is
/// awaited: a candidate.
fn on_shell_event(_host: HWND, code: usize, win: HWND) {
    if code != focus::HSHELL_WINDOWCREATED && code != focus::HSHELL_FLASH { return; }
    with_app(|a| if a.watch.is_some() && !a.flashed.contains(&win) { a.flashed.push(win); });
}

fn focus_tick(host: HWND) {
    let stop = |a: &mut App| { a.watch = None; a.flashed.clear(); unsafe { let _ = KillTimer(Some(host), TIMER_FOCUS); } };
    let candidate = with_app(|a| {
        let Some(w) = &a.watch else { stop(a); return None };
        if Instant::now() > w.until { stop(a); return None; }
        let found = w.find();
        found.or_else(|| a.flashed.first().copied())
    }).flatten();
    let Some(win) = candidate else { return };
    match focus::bring_to_front(win) {
        Some(true) => {
            config::log(&format!("brought '{}' to the front", focus::title(win)));
            with_app(|a| stop(a));
        }
        None => {} // not shown yet
        Some(false) => {
            let give_up = with_app(|a| { a.focus_tries += 1; a.focus_tries >= 5 }).unwrap_or(true);
            if give_up {
                config::log(&format!("could not bring '{}' to the front", focus::title(win)));
                with_app(|a| stop(a));
            }
        }
    }
}

fn toggle_pause() {
    let paused = with_app(|a| { a.paused = !a.paused; a.paused }).unwrap_or(false);
    if paused {
        destroy_wall();
        desktop::restore_wallpaper();
        config::log("paused");
    } else {
        create_wall();
        config::log("resumed");
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let paused = with_app(|a| a.paused).unwrap_or(false);
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | check(paused), ID_PAUSE, w!("Pause"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Settings…"));
        let _ = AppendMenuW(menu, MF_STRING, ID_KEYWORDS, w!("Keywords…"));
        let _ = AppendMenuW(menu, MF_STRING, ID_FOLDER, w!("Open settings folder"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING | check(config::autostart_enabled()), ID_AUTOSTART, w!("Start with Windows"));
        if install::running_installed() {
            let _ = AppendMenuW(menu, MF_STRING, ID_UNINSTALL, w!("Uninstall…"));
        } else {
            let _ = AppendMenuW(menu, MF_STRING, ID_INSTALL, w!("Install on this PC"));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

fn open_in_editor(path: &std::path::Path) {
    unsafe {
        ShellExecuteW(None, w!("open"), w!("notepad.exe"), &HSTRING::from(format!("\"{}\"", path.display())),
                      PCWSTR::null(), SW_SHOWNORMAL);
    }
}

fn open_folder() {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(config::dir().as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: make_icon(),
        ..Default::default()
    };
    for (i, c) in "Keyboard Wallpaper".encode_utf16().enumerate() { nid.szTip[i] = c; }
    nid
}

unsafe fn add_tray(hwnd: HWND) {
    let nid = tray_data(hwnd);
    unsafe { let _ = Shell_NotifyIconW(NIM_ADD, &nid); }
}

/// Copies the app to the Programs folder, starts that copy and quits this one.
fn install_from_tray() {
    match install::install(&icon_pixels(true)) {
        Ok(()) => {
            install::start_installed(std::env::current_exe().ok().as_deref());
            unsafe { PostQuitMessage(0) };
        }
        Err(e) => install::tell(&format!("Could not install: {e}")),
    }
}

/// A balloon message from the tray icon.
fn notify(hwnd: HWND, title: &str, text: &str) {
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_INFO;
    for (i, c) in title.encode_utf16().take(63).enumerate() { nid.szInfoTitle[i] = c; }
    for (i, c) in text.encode_utf16().take(255).enumerate() { nid.szInfo[i] = c; }
    nid.dwInfoFlags = NIIF_INFO;
    unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &nid); }
}

fn make_icon() -> HICON {
    let px = icon_pixels(false);
    unsafe {
        let color = CreateBitmap(32, 32, 1, 32, Some(px.as_ptr() as *const _));
        let mask = CreateBitmap(32, 32, 1, 1, Some(vec![0u8; 32 * 4].as_ptr() as *const _));
        let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

/// A tiny keyboard in 32x32 ARGB pixels (no image files needed). With a dark
/// tile behind it for the Start menu, where the background may be light.
fn icon_pixels(tile: bool) -> Vec<u32> {
    let mut px = vec![0u32; 32 * 32];
    if tile {
        for y in 1..31 { for x in 1..31 {
            let corner = (x == 1 || x == 30) && (y == 1 || y == 30);
            if !corner { px[y * 32 + x] = 0xFF1C1C21; }
        } }
    }
    let white = 0xFFEDEDF2u32;
    let mut set = |x: usize, y: usize| px[y * 32 + x] = white;
    for x in 2..30 { set(x, 8); set(x, 24); }
    for y in 8..25 { set(2, y); set(29, y); }
    for row in [12usize, 16] {
        for col in 0..6 { let x = 6 + col * 4; set(x, row); set(x + 1, row); set(x, row + 1); set(x + 1, row + 1); }
    }
    for x in 9..23 { set(x, 20); set(x, 21); }
    px
}

fn shutdown() {
    HOOK.with(|h| if let Some(h) = h.borrow_mut().take() { unsafe { let _ = UnhookWindowsHookEx(h); } });
    if let Some(host) = with_app(|a| a.host) {
        let nid = tray_data(host);
        unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &nid); }
    }
    destroy_wall();
    desktop::restore_wallpaper();
    config::log("stopped");
}

// ------------------------------------------------------------------ screenshots

/// keyboard-wallpaper.exe --screenshot out.png idle|typing|suggest|keyword [iso|ansi] [width height]
fn screenshot(args: &[String]) {
    let path = args.first().cloned().unwrap_or_else(|| "screenshot.png".into());
    let scene = args.get(1).map(String::as_str).unwrap_or("idle");
    let kind = if args.get(2).map(String::as_str) == Some("ansi") { layout::Kind::Ansi } else { layout::Kind::Iso };
    let width = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1600);
    let height = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(900);
    let s = Settings::default();
    let keys = layout::keys(kind);
    let mut vis = vec![KeyVis::default(); keys.len()];
    let mut line = text::Line::default();
    let now = Instant::now();
    let light = |vis: &mut Vec<KeyVis>, codes: &[u32], kw: bool| {
        for c in codes {
            if let Some(i) = keys.iter().position(|k| k.sc == *c) {
                if kw { vis[i].kw_at = Some(now + std::time::Duration::from_secs(3600)); } else { vis[i].held = true; }
            }
        }
    };
    match scene {
        "typing" => { line.push("hello world", 3600.0); light(&mut vis, &[0x20], false); }
        "suggest" => {
            line.push("visual st", 3600.0);
            line.hold();
            light(&mut vis, &[0x1F], false);
        }
        "keyword" => {
            line.push("claude", 3600.0);
            line.mark_keyword(6);
            light(&mut vis, &[0x2E, 0x26, 0x1E, 0x16, 0x20, 0x12], true);
        }
        _ => {}
    }
    let suggestion = (scene == "suggest").then_some("Visual Studio Code");
    if let Err(e) = render::render_png(&path, width, height, &s, &keys, &vis, &mut line, suggestion, now) {
        eprintln!("screenshot failed: {e}");
    }
}
