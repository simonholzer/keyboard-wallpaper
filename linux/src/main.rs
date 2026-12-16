//! Keyboard Wallpaper for Linux - a live desktop wallpaper that shows a
//! keyboard outline, lights up the keys you press and shows what you type on
//! the desktop. Typing a keyword on the desktop opens a program.
//!
//! The wallpaper is a GTK window: on Wayland a "background" layer surface
//! (KDE Plasma, Sway, Hyprland, ... - any compositor with wlr-layer-shell), on
//! X11 (and GNOME, through XWayland) a window of the "desktop" type.

#[path = "../../src/autocomplete.rs"]
mod autocomplete;
#[path = "../../src/layout.rs"]
mod layout;
#[path = "../../src/text.rs"]
mod text;
mod apps;
mod config;
mod draw;
mod keys;
mod tray;

use config::{Keyword, Settings, Watched};
use draw::{Area, KeyVis, Renderer};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub enum Action { Pause, Settings, Keywords, Folder, Autostart, Install, Uninstall, Quit }

enum Event { Key(u16, bool), Tray(Action) }

/// Events from other threads (input devices, tray menu), handled on the GTK thread.
static QUEUE: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());

fn post(e: Event) {
    QUEUE.lock().unwrap().push_back(e);
    glib::idle_add_once(drain);
}
fn post_key(code: u16, down: bool) { post(Event::Key(code, down)); }
fn post_action(a: Action) { post(Event::Tray(a)); }

fn drain() {
    loop {
        let Some(e) = QUEUE.lock().unwrap().pop_front() else { break };
        match e {
            Event::Key(code, down) => on_key(code, down),
            Event::Tray(a) => on_action(a),
        }
    }
}

struct Win { window: gtk::Window, area: gtk::DrawingArea, primary: bool }

struct App {
    wins: Vec<Win>,
    layer_shell: bool,
    renderer: Renderer,
    settings: Settings,
    settings_file: Watched,
    keywords: Vec<Keyword>,
    keywords_file: Watched,
    layout_kind: layout::Kind,
    keys: Vec<layout::Key>,
    vis: Vec<KeyVis>,
    index: HashMap<u32, usize>,
    line: text::Line,
    matcher: Matcher,
    suggestion: Option<Keyword>,
    discovered: Vec<Keyword>,
    apps_rx: std::sync::mpsc::Receiver<Vec<Keyword>>,
    apps_ready: bool,
    im: gtk::IMContextSimple,
    focused: bool,
    paused: bool,
    busy: bool,
    animating: bool,
    tray: Option<ksni::blocking::Handle<tray::Tray>>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static COMMITTED: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Runs `f` with the app state, unless it is already in use.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--screenshot") => { screenshot(&args[2..]); return; }
        Some("--selftest") => std::process::exit(selftest()),
        _ => {}
    }
    let flag = |f: &str| args.iter().any(|a| a == f);
    let layer_shell = init_gtk();
    config::ensure_files();

    let lock = if flag("--wait") { config::wait_for_lock(15_000).ok_or(None) } else { config::take_lock() };
    let _lock = match lock {
        Ok(l) => l,
        Err(pid) => {
            // a downloaded (newer?) copy started while the installed one runs: offer to update
            if !config::running_installed() && config::installed_exe().exists()
                && ask(&format!("Keyboard Wallpaper is already running.\n\nReplace the installed version with this one ({})?", env!("CARGO_PKG_VERSION"))) {
                if let Some(pid) = pid { unsafe { libc::kill(pid, libc::SIGTERM); } }
                drop(config::wait_for_lock(10_000));
                match config::install(&draw::icon(64, true).0) {
                    Ok(()) => start_installed(),
                    Err(e) => tell(&format!("Could not update: {e}")),
                }
            } else {
                eprintln!("Keyboard Wallpaper is already running.");
            }
            return;
        }
    };

    config::reset_log();
    config::log(&format!("Keyboard Wallpaper {} started ({})", env!("CARGO_PKG_VERSION"),
                         if layer_shell { "Wayland layer shell" } else { "X11 desktop window" }));

    let im = gtk::IMContextSimple::new();
    im.connect_commit(|_, s| COMMITTED.with(|c| c.borrow_mut().push_str(s)));
    let (apps_tx, apps_rx) = std::sync::mpsc::channel();
    let mut app = App {
        wins: Vec::new(), layer_shell, renderer: Renderer::default(),
        settings: Settings::default(), settings_file: Watched::new(config::settings_path()),
        keywords: Vec::new(), keywords_file: Watched::new(config::keywords_path()),
        layout_kind: layout::Kind::Iso, keys: Vec::new(), vis: Vec::new(), index: HashMap::new(),
        line: text::Line::default(), matcher: Matcher::default(),
        suggestion: None, discovered: Vec::new(), apps_rx, apps_ready: false, im,
        focused: false, paused: false, busy: false, animating: false, tray: None,
    };
    reload_config(&mut app);
    APP.with(|a| *a.borrow_mut() = Some(app));
    start_app_discovery(apps_tx);
    build_windows();

    if let Some(d) = gdk::Display::default() {
        d.connect_monitor_added(|_, _| { glib::timeout_add_local_once(Duration::from_millis(500), build_windows); });
        d.connect_monitor_removed(|_, _| { glib::timeout_add_local_once(Duration::from_millis(500), build_windows); });
    }
    if !keys::watch(post_key) {
        config::log("can't read the keyboards: keys only light up while the desktop has the focus. \
                     To see them everywhere: sudo usermod -aG input $USER, then log out and in again");
    }
    start_tray();
    glib::timeout_add_local(Duration::from_millis(500), || { housekeeping(); glib::ControlFlow::Continue });
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        glib::unix_signal_add_local(sig, || { gtk::main_quit(); glib::ControlFlow::Break });
    }

    if let Some(from) = args.iter().position(|a| a == "--installed-from").and_then(|i| args.get(i + 1)) {
        let removed = config::remove_download(std::path::Path::new(from));
        let _ = std::process::Command::new("notify-send").arg("Keyboard Wallpaper is installed")
            .arg(if removed { "It starts at login and is in your app menu. The downloaded file was removed." }
                 else { "It starts at login and is in your app menu. You can delete the downloaded file." })
            .spawn();
    }

    gtk::main();
    config::log("stopped");
}

/// Starts GTK. On a Wayland desktop without the layer-shell protocol (GNOME)
/// the app restarts itself on XWayland, where a "desktop" window works.
/// Returns whether the layer shell is used.
fn init_gtk() -> bool {
    if gtk::init().is_err() {
        eprintln!("Keyboard Wallpaper needs a graphical desktop (no display found).");
        std::process::exit(1);
    }
    let wayland = gdk::Display::default().is_some_and(|d| d.type_().name().contains("Wayland"));
    if !wayland { return false; }
    if gtk_layer_shell::is_supported() { return true; }
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("KBWP_NO_X11").is_none() {
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(config::current_exe()).args(std::env::args_os().skip(1))
            .env("GDK_BACKEND", "x11").env("KBWP_NO_X11", "1").exec();
        eprintln!("could not restart on X11: {err}");
    }
    false
}

// ------------------------------------------------------------------ windows

fn build_windows() {
    let old = with_app(|a| std::mem::take(&mut a.wins)).unwrap_or_default();
    for w in old { unsafe { w.window.destroy(); } }
    let Some(display) = gdk::Display::default() else { return };
    let layer_shell = with_app(|a| a.layer_shell).unwrap_or(false);
    let primary = display.primary_monitor().or_else(|| display.monitor(0));
    let mut wins = Vec::new();
    for i in 0..display.n_monitors() {
        let Some(m) = display.monitor(i) else { continue };
        let is_primary = primary.as_ref() == Some(&m);
        wins.push(make_window(&m, is_primary, layer_shell));
    }
    config::log(&format!("{} screen(s)", wins.len()));
    let paused = with_app(|a| { a.wins = wins; a.paused }).unwrap_or(false);
    if !paused { with_app(|a| for w in &a.wins { w.window.show_all(); }); }
    request_frame();
}

fn make_window(m: &gdk::Monitor, primary: bool, layer_shell: bool) -> Win {
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("Keyboard Wallpaper");
    window.set_decorated(false);
    window.set_skip_taskbar_hint(true);
    window.set_skip_pager_hint(true);
    if layer_shell {
        use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
        window.init_layer_shell();
        window.set_layer(Layer::Background);
        window.set_monitor(m);
        for e in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] { window.set_anchor(e, true); }
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::OnDemand); // a click on the desktop gives it the keyboard
        window.set_namespace("keyboard-wallpaper");
    } else {
        let g = m.geometry();
        window.set_type_hint(gdk::WindowTypeHint::Desktop);
        window.move_(g.x(), g.y());
        window.set_default_size(g.width(), g.height());
        window.set_size_request(g.width(), g.height());
        window.stick();
    }
    let area = gtk::DrawingArea::new();
    window.add(&area);
    window.set_can_focus(true);
    window.add_events(gdk::EventMask::KEY_PRESS_MASK | gdk::EventMask::KEY_RELEASE_MASK
        | gdk::EventMask::FOCUS_CHANGE_MASK | gdk::EventMask::BUTTON_PRESS_MASK);
    area.connect_draw(move |area, cr| { draw_window(area, cr, primary); glib::Propagation::Stop });
    window.connect_key_press_event(|_, e| { on_gtk_key(e, true); glib::Propagation::Stop });
    window.connect_key_release_event(|_, e| { on_gtk_key(e, false); glib::Propagation::Stop });
    window.connect_focus_in_event(|_, _| { set_focus(true); glib::Propagation::Proceed });
    window.connect_focus_out_event(|_, _| { set_focus(false); glib::Propagation::Proceed });
    window.connect_button_press_event(|w, _| { w.present(); glib::Propagation::Proceed });
    window.connect_delete_event(|_, _| glib::Propagation::Stop); // only Quit ends it
    window.connect_realize(|w| { with_app(|a| a.im.set_client_window(w.window().as_ref())); });
    Win { window, area, primary }
}

fn draw_window(area: &gtk::DrawingArea, cr: &gtk::cairo::Context, primary: bool) {
    with_app(|a| {
        let (w, h) = (area.allocated_width() as f64, area.allocated_height() as f64);
        if primary {
            let suggestion = a.suggestion.as_ref().map(|k| k.label.as_str());
            a.busy = a.renderer.draw(cr, &a.settings, &a.keys, &a.vis, &mut a.line, suggestion, Area { x: 0.0, y: 0.0, w, h }, Instant::now());
            if a.busy { start_animation(a); }
        } else {
            let c = a.settings.bg;
            cr.set_source_rgb(c.r, c.g, c.b);
            let _ = cr.paint();
        }
    });
}

/// Draws a new frame; frames keep coming (about 60 per second) only while
/// something moves - an idle wallpaper costs nothing.
fn request_frame() {
    with_app(|a| {
        if a.paused { return; }
        for w in &a.wins { if w.primary { w.area.queue_draw(); } }
        start_animation(a);
    });
}

fn start_animation(a: &mut App) {
    if a.animating || a.paused { return; }
    a.animating = true;
    glib::timeout_add_local(Duration::from_millis(16), || {
        with_app(|a| {
            if a.busy && !a.paused {
                for w in &a.wins { if w.primary { w.area.queue_draw(); } }
                glib::ControlFlow::Continue
            } else {
                a.animating = false;
                glib::ControlFlow::Break
            }
        }).unwrap_or(glib::ControlFlow::Continue)
    });
}

// ------------------------------------------------------------------ keyboard

/// A key moved somewhere (input devices, or the desktop window itself).
fn on_key(ev: u16, down: bool) {
    with_app(|a| {
        let Some(&i) = a.index.get(&keys::layout_code(ev)) else { return };
        if down { a.vis[i].held = true; } else { a.vis[i].held = false; a.vis[i].last_up = Some(Instant::now()); }
    });
    request_frame();
}

fn set_focus(on: bool) {
    with_app(|a| {
        a.focused = on;
        if on { a.im.focus_in(); } else { a.im.focus_out(); end_session(a); }
    });
}

/// A key press while the desktop has the focus: text, autocomplete and keywords.
fn on_gtk_key(e: &gdk::EventKey, down: bool) {
    let ev = e.hardware_keycode().saturating_sub(8);
    on_key(ev, down);
    if !down { return; }
    let launch = with_app(|a| {
        use gdk::keys::constants as k;
        let kv = e.keyval();
        // Tab or Return opens the proposed app. Space keeps typing a long name.
        if kv == k::Tab || kv == k::Return || kv == k::KP_Enter {
            if let Some(app) = accept_suggestion(a) { return Some(app); }
        }
        let shortcut = e.state().intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::MOD1_MASK
            | gdk::ModifierType::SUPER_MASK | gdk::ModifierType::META_MASK);
        let typed = if kv == k::BackSpace { Some(Typed::Backspace) }
            else if kv == k::Return || kv == k::KP_Enter || kv == k::Escape { Some(Typed::Clear) }
            else if kv == k::Tab { Some(Typed::Text(" ".into())) }
            else if shortcut { None }
            else {
                COMMITTED.with(|c| c.borrow_mut().clear());
                a.im.filter_keypress(e); // dead keys / compose; the text arrives in COMMITTED
                let s: String = COMMITTED.with(|c| c.borrow_mut().drain(..).collect());
                let s: String = s.chars().filter(|&c| c >= ' ' && c != '\u{7f}').collect();
                if s.is_empty() { None } else { Some(Typed::Text(s)) }
            };
        let typed = typed?;
        match &typed {
            Typed::Text(s) => {
                // A new session must not revive letters that were fading out.
                if a.matcher.is_empty() && !a.line.held { a.line.discard(); }
                a.line.push(s, a.settings.text_stay);
                a.line.hold();
            }
            Typed::Backspace => {
                a.line.backspace();
                a.line.hold();
            }
            Typed::Clear => { a.line.clear(); }
        }
        let code = keys::layout_code(ev);
        if let Some(hit) = a.matcher.feed(&typed, code, &a.keywords) {
            let now = Instant::now();
            for c in &hit.codes { if let Some(&i) = a.index.get(c) { a.vis[i].kw_at = Some(now); } }
            a.line.mark_keyword(hit.keyword.word.len());
            a.line.release(a.settings.text_stay);
            a.suggestion = None;
            return Some(hit.keyword);
        }
        if a.matcher.is_empty() && matches!(typed, Typed::Backspace) {
            a.line.release(a.settings.text_stay);
        }
        refresh_suggestion(a);
        None
    }).flatten();
    if let Some(k) = launch {
        match launch_target(&k.open) {
            Ok(()) => config::log(&format!("opened '{}' -> {}", k.label, k.open)),
            Err(e) => config::log(&format!("could not open {}: {e}", k.open)),
        }
    }
    request_frame();
}

pub enum Typed { Text(String), Backspace, Clear }

const MAX_INPUT: usize = 80;

/// Remembers what was typed on the desktop, finds manual keywords in it and
/// feeds autocomplete. The state ends only on launch, clear, focus loss or
/// after an idle pause.
#[derive(Default)]
pub struct Matcher { typed: Vec<(char, u32)>, last: Option<Instant> }
pub struct Hit { pub keyword: Keyword, pub codes: Vec<u32> }

impl Matcher {
    pub fn reset(&mut self) { self.typed.clear(); self.last = None; }
    pub fn is_empty(&self) -> bool { self.typed.is_empty() }
    pub fn count(&self) -> usize { self.typed.len() }
    pub fn codes(&self) -> Vec<u32> { self.typed.iter().map(|p| p.1).collect() }
    pub fn text(&self) -> String { self.typed.iter().map(|p| p.0).collect() }

    /// True after `idle` without a key press.
    pub fn expired(&self, now: Instant, idle: Duration) -> bool {
        self.last.is_some_and(|last| now.saturating_duration_since(last) > idle)
    }

    pub fn feed(&mut self, t: &Typed, code: u32, keywords: &[Keyword]) -> Option<Hit> {
        match t {
            Typed::Text(s) => for c in s.chars().flat_map(char::to_lowercase) { self.typed.push((c, code)) },
            Typed::Backspace => { self.typed.pop(); }
            Typed::Clear => { self.typed.clear(); }
        }
        if self.typed.len() > MAX_INPUT { self.typed.drain(..self.typed.len() - MAX_INPUT); }
        self.last = if self.typed.is_empty() { None } else { Some(Instant::now()) };
        for kw in keywords {
            let n = kw.word.len();
            if self.typed.len() >= n && self.typed[self.typed.len() - n..].iter().map(|p| p.0).eq(kw.word.iter().copied()) {
                let codes = self.typed[self.typed.len() - n..].iter().map(|p| p.1).collect();
                self.reset();
                return Some(Hit { keyword: kw.clone(), codes });
            }
        }
        None
    }
}

/// ~ and $VARIABLES in a keyword target.
fn expand(t: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let t = if t == "~" { home.clone() } else if let Some(r) = t.strip_prefix("~/") { format!("{home}/{r}") } else { t.to_string() };
    let mut out = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' && chars.peek().is_some_and(|c| c.is_ascii_alphabetic() || *c == '_') {
            let mut name = String::new();
            while let Some(&c) = chars.peek() { if c.is_ascii_alphanumeric() || c == '_' { name.push(c); chars.next(); } else { break; } }
            out.push_str(&std::env::var(&name).unwrap_or_default());
        } else { out.push(c); }
    }
    out
}

/// Opens a keyword target: link, file/folder, app ID (.desktop) or command.
/// Started with a launch context, so the new window may take the focus.
fn launch_target(target: &str) -> Result<(), String> {
    let t = expand(target.trim());
    let ctx = gdk::Display::default().and_then(|d| d.app_launch_context());
    let ctx = ctx.as_ref().map(|c| c.upcast_ref::<gio::AppLaunchContext>());
    let r = if t.contains("://") {
        gio::AppInfo::launch_default_for_uri(&t, ctx)
    } else if t.starts_with('/') {
        gio::AppInfo::launch_default_for_uri(&gio::File::for_path(&t).uri(), ctx)
    } else if t.ends_with(".desktop") {
        let app = gio::DesktopAppInfo::new(&t).ok_or_else(|| format!("no app called {t}"))?;
        app.launch(&[], ctx)
    } else {
        let cmd = format!("sh -c {}", glib::shell_quote(&t).to_string_lossy());
        gio::AppInfo::create_from_commandline(cmd, None, gio::AppInfoCreateFlags::SUPPORTS_STARTUP_NOTIFICATION)
            .and_then(|app| app.launch(&[], ctx))
    };
    r.map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ config, tray

fn detect_layout() -> layout::Kind {
    let out = std::process::Command::new("localectl").arg("status").output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let layout = out.lines().find_map(|l| l.trim().strip_prefix("X11 Layout:").map(|s| s.trim().to_string()))
        .or_else(|| std::env::var("XKB_DEFAULT_LAYOUT").ok())
        .unwrap_or_default();
    let first = layout.split(',').next().unwrap_or("").trim();
    if first == "us" || (first.is_empty() && std::env::var("LANG").is_ok_and(|l| l.starts_with("en_US"))) { layout::Kind::Ansi } else { layout::Kind::Iso }
}

fn reload_config(a: &mut App) -> bool {
    let mut changed = false;
    if let Some(text) = a.settings_file.changed() {
        match config::parse_settings(&text) {
            Ok(s) => { a.settings = s; changed = true; config::log("settings loaded"); }
            Err(e) => config::log(&format!("settings.json has an error, keeping the old settings: {e}")),
        }
        let kind = match a.settings.layout.as_str() { "iso" => layout::Kind::Iso, "ansi" => layout::Kind::Ansi, _ => detect_layout() };
        if kind != a.layout_kind || a.keys.is_empty() {
            a.layout_kind = kind;
            a.keys = layout::keys(kind);
            a.vis = vec![KeyVis::default(); a.keys.len()];
            a.index = a.keys.iter().enumerate().map(|(i, k)| (k.sc, i)).collect();
        }
        for w in &a.wins { w.area.queue_draw(); }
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

/// Opens the currently proposed app: green flash, typed-word highlight, then launch.
fn accept_suggestion(a: &mut App) -> Option<Keyword> {
    let app = a.suggestion.clone()?;
    let now = Instant::now();
    for c in a.matcher.codes() {
        if let Some(&i) = a.index.get(&c) { a.vis[i].kw_at = Some(now); }
    }
    a.line.mark_keyword(a.matcher.count());
    a.line.release(a.settings.text_stay);
    end_session(a);
    Some(app)
}

/// Background app discovery: scan the application folders now, then every few
/// seconds, and tell the UI thread when the list changed.
fn start_app_discovery(tx: std::sync::mpsc::Sender<Vec<Keyword>>) {
    std::thread::spawn(move || {
        let mut last: Option<Vec<Keyword>> = None;
        loop {
            let list = apps::installed();
            if last.as_ref() != Some(&list) {
                if tx.send(list.clone()).is_err() { break; }
                last = Some(list);
            }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}

/// Picks up app list updates on the GTK thread and logs new or removed apps.
fn receive_apps(a: &mut App) -> bool {
    let mut updated = false;
    while let Ok(list) = a.apps_rx.try_recv() {
        let labels = |apps: &[Keyword]| apps.iter().map(|k| k.label.clone()).collect::<std::collections::BTreeSet<_>>();
        if !a.apps_ready {
            config::log(&format!("detected {} installed app{}", list.len(), if list.len() == 1 { "" } else { "s" }));
            a.apps_ready = true;
        } else {
            let old = labels(&a.discovered);
            let new = labels(&list);
            for name in new.difference(&old) { config::log(&format!("new app detected: {name}")); }
            for name in old.difference(&new) { config::log(&format!("app removed: {name}")); }
        }
        a.discovered = list;
        refresh_suggestion(a);
        updated = true;
    }
    updated
}

fn housekeeping() {
    let changed = with_app(|a| {
        let config_updated = reload_config(a);
        let apps_updated = receive_apps(a);
        let now = Instant::now();
        // Only a real idle pause ends the typing session. While keys keep
        // coming, the suggestion and typed name stay on screen.
        let idle = Duration::from_secs_f32(a.settings.text_stay.max(autocomplete::IDLE_SECONDS));
        let expired = !a.matcher.is_empty() && a.matcher.expired(now, idle);
        if expired { end_session(a); }
        expired || config_updated || apps_updated
    });
    if changed == Some(true) { request_frame(); }
}

fn start_tray() {
    use ksni::blocking::TrayMethods;
    let t = tray::Tray {
        paused: false, autostart: config::autostart_enabled(), installed: config::running_installed(),
        icon: draw::icon(32, false).1, send: post_action,
    };
    match t.spawn() {
        Ok(h) => { with_app(|a| a.tray = Some(h)); }
        Err(e) => config::log(&format!("no tray icon ({e}) - on GNOME install the AppIndicator extension; \
                                         settings are in {}", config::dir().display())),
    }
}

fn update_tray() {
    let (paused, autostart) = (with_app(|a| a.paused).unwrap_or(false), config::autostart_enabled());
    with_app(|a| if let Some(t) = &a.tray { t.update(|t| { t.paused = paused; t.autostart = autostart; }); });
}

fn on_action(act: Action) {
    match act {
        Action::Pause => {
            with_app(|a| {
                a.paused = !a.paused;
                for w in &a.wins { if a.paused { w.window.hide(); } else { w.window.show_all(); } }
                config::log(if a.paused { "paused" } else { "resumed" });
            });
            request_frame();
        }
        Action::Settings => open_in_editor(&config::settings_path()),
        Action::Keywords => open_in_editor(&config::keywords_path()),
        Action::Folder => { let _ = gio::AppInfo::launch_default_for_uri(&gio::File::for_path(config::dir()).uri(), None::<&gio::AppLaunchContext>); }
        Action::Autostart => {
            let me = config::current_exe();
            config::set_autostart(if config::autostart_enabled() { None } else { Some(&me) });
        }
        Action::Install => match config::install(&draw::icon(64, true).0) {
            Ok(()) => { start_installed(); gtk::main_quit(); }
            Err(e) => tell(&format!("Could not install: {e}")),
        },
        Action::Uninstall => {
            if ask("Remove Keyboard Wallpaper from this computer?\n\nYour settings and keywords in ~/.config/keyboard-wallpaper are kept.") {
                config::uninstall();
                gtk::main_quit();
            }
        }
        Action::Quit => gtk::main_quit(),
    }
    update_tray();
}

/// Starts the installed copy; it waits until this one is gone and removes the
/// downloaded file.
fn start_installed() {
    let _ = std::process::Command::new(config::installed_exe())
        .arg("--wait").arg("--installed-from").arg(config::current_exe()).spawn();
}

fn open_in_editor(path: &std::path::Path) {
    let file = gio::File::for_path(path);
    let ok = gio::AppInfo::default_for_type("text/plain", false)
        .is_some_and(|app| app.launch(&[file.clone()], None::<&gio::AppLaunchContext>).is_ok());
    if !ok { let _ = std::process::Command::new("xdg-open").arg(path).spawn(); }
}

fn ask(text: &str) -> bool {
    let d = gtk::MessageDialog::new(None::<&gtk::Window>, gtk::DialogFlags::MODAL, gtk::MessageType::Question, gtk::ButtonsType::YesNo, text);
    d.set_title("Keyboard Wallpaper");
    let r = d.run();
    unsafe { d.destroy(); }
    r == gtk::ResponseType::Yes
}

fn tell(text: &str) {
    let d = gtk::MessageDialog::new(None::<&gtk::Window>, gtk::DialogFlags::MODAL, gtk::MessageType::Info, gtk::ButtonsType::Ok, text);
    d.set_title("Keyboard Wallpaper");
    d.run();
    unsafe { d.destroy(); }
}

// ------------------------------------------------------------------ screenshots, self-test

/// keyboard-wallpaper --screenshot out.png idle|typing|keyword [iso|ansi] [width height]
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
    let idx = |sc: u32| keys.iter().position(|k| k.sc == sc);
    match scene {
        "typing" => {
            line.push("hello", 5.0);
            if let Some(i) = idx(0x20) { vis[i].held = true; }
            if let Some(i) = idx(0x18) { vis[i].last_up = Some(now - Duration::from_millis(120)); }
        }
        "keyword" => {
            line.push("chrome", 5.0);
            line.mark_keyword(6);
            for sc in [0x2E, 0x23, 0x13, 0x18, 0x32, 0x12] { if let Some(i) = idx(sc) { vis[i].kw_at = Some(now - Duration::from_millis(150)); } }
        }
        _ => {}
    }
    match draw::render_png(&path, width, height, &s, &keys, &vis, &mut line, None, now) {
        Ok(()) => println!("saved {path}"),
        Err(e) => { eprintln!("screenshot failed: {e}"); std::process::exit(1); }
    }
}

fn selftest() -> i32 {
    let mut ok = true;
    let mut check = |cond: bool, what: &str| { println!("{} {what}", if cond { "ok  " } else { "FAIL" }); ok &= cond; };
    for kind in [layout::Kind::Iso, layout::Kind::Ansi] {
        let keys = layout::keys(kind);
        let mut codes: Vec<u32> = keys.iter().map(|k| k.sc).collect();
        codes.sort();
        codes.dedup();
        check(codes.len() == keys.len(), &format!("{kind:?}: every key once"));
        check(keys.iter().all(|k| k.x >= 0.0 && k.x + k.w <= layout::BOARD_W + 0.001), &format!("{kind:?}: inside the board"));
        // every key in the drawing can be reached from an evdev code
        let reachable = |sc: u32| (1u16..200).any(|ev| keys::layout_code(ev) == sc);
        check(keys.iter().all(|k| reachable(k.sc)), &format!("{kind:?}: every key has an evdev code"));
    }
    check((text::ease_in(0.5) - 0.3153).abs() < 0.01, "ease-in(0.5)");
    let kw = config::parse_keywords(config::DEFAULT_KEYWORDS);
    check(kw.as_ref().is_ok_and(|k| k.len() == 3), "default keywords parse");
    check(config::parse_settings(config::DEFAULT_SETTINGS).is_ok_and(|s| s.font == "OCR A Extended"), "default settings parse");
    check(config::parse_settings("\u{feff}{}").is_ok(), "settings with BOM parse");
    let custom_font = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";
    if std::path::Path::new(custom_font).exists() {
        check(draw::custom_font_family(std::path::Path::new(custom_font)).is_some(), "custom font loads");
    }
    let mut m = Matcher::default();
    let kws = kw.unwrap_or_default();
    let mut hit = None;
    for c in "xxfiles".chars() { if let Some(h) = m.feed(&Typed::Text(c.to_string()), 0, &kws) { hit = Some(h.keyword.label); } }
    check(hit.as_deref() == Some("Files"), "keyword found in typed text");
    check(expand("~/x").ends_with("/x") && !expand("~/x").starts_with('~'), "~ expands");

    let apps = vec![
        config::Keyword { word: "visualstudiocode".chars().collect(), label: "Visual Studio Code".into(), open: "code.desktop".into() },
        config::Keyword { word: "googlechrome".chars().collect(), label: "Google Chrome".into(), open: "google-chrome.desktop".into() },
    ];
    let top = |typed: &str| autocomplete::top_suggestion(typed, &[], &apps).map(|k| k.label);
    check(top("visual st").as_deref() == Some("Visual Studio Code"), "autocomplete with spaces");
    check(top("visual studio code").as_deref() == Some("Visual Studio Code"), "autocomplete full long name");
    check(top("chr").as_deref() == Some("Google Chrome"), "autocomplete later word");
    check(top("open visual st").as_deref() == Some("Visual Studio Code"), "autocomplete ignores text before the app");
    let mut typing = Matcher::default();
    for c in "visual studio code".chars() { typing.feed(&Typed::Text(c.to_string()), 0, &[]); }
    check(typing.count() == 18 && top(&typing.text()).as_deref() == Some("Visual Studio Code"), "autocomplete suggestion stays while typing");
    check(!typing.expired(Instant::now(), Duration::from_secs_f32(autocomplete::IDLE_SECONDS)), "typing session alive while typing");
    check(typing.expired(Instant::now() + Duration::from_secs(6), Duration::from_secs_f32(autocomplete::IDLE_SECONDS)), "typing session expires after idle");
    let mut held_line = text::Line::default();
    held_line.push("long app name", 0.01);
    held_line.hold();
    check(!held_line.tick(Instant::now() + Duration::from_secs(100)) && held_line.letters.len() == 13, "typed line held while typing");
    held_line.release(0.01);
    check(!held_line.tick(Instant::now() + Duration::from_secs(100)) && held_line.letters.is_empty(), "held line fades after release");
    check(apps::parse_desktop_entry("[Desktop Entry]\nType=Application\nName=Test\nExec=test", "test.desktop").is_some(), "desktop entry parses");
    let (png, argb) = draw::icon(32, false);
    check(png.starts_with(b"\x89PNG") && argb.len() == 32 * 32 * 4, "icon renders");
    if ok { 0 } else { 1 }
}
