// The app: wallpaper windows on every screen (keyboard on the main one), the
// keyboard event tap, the menu bar item and the settings file watcher.

import AppKit
import ServiceManagement

/// A borderless window between the desktop picture and the desktop icons.
final class WallpaperWindow: NSWindow {
    init(screen: NSScreen, view: NSView) {
        super.init(contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopWindow)) + 1)
        collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle, .fullScreenNone]
        ignoresMouseEvents = true
        isOpaque = true
        hasShadow = false
        isReleasedWhenClosed = false
        backgroundColor = .black
        contentView = view
        setFrame(screen.frame, display: false)
    }
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

final class WallpaperView: NSView {
    weak var app: AppDelegate?
    let showsKeyboard: Bool

    init(app: AppDelegate, showsKeyboard: Bool) {
        self.app = app
        self.showsKeyboard = showsKeyboard
        super.init(frame: .zero)
    }
    required init?(coder: NSCoder) { nil }

    override var isFlipped: Bool { true }
    override var isOpaque: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let app, let cg = NSGraphicsContext.current?.cgContext else { return }
        let busy = app.painter.draw(cg, s: app.settings, keys: app.keys, vis: app.vis, line: app.line,
                                    full: bounds, area: showsKeyboard ? bounds : .zero, now: now())
        if showsKeyboard { app.busy = busy }
    }
}

func now() -> Double { ProcessInfo.processInfo.systemUptime }

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    let painter = Painter()
    var settings = Settings()
    var keys: [Key] = []
    var vis: [KeyVis] = []
    let line = TextLine()
    var busy = false

    private var layoutKind: LayoutKind?
    private var index: [UInt16: Int] = [:]
    private var held = Set<UInt16>()
    private var keywords: [Keyword] = []
    private let settingsFile = Watched(Paths.settings)
    private let keywordsFile = Watched(Paths.keywords)
    private let translator = Translator()
    private let matcher = Matcher()
    private let desktop = DesktopFocus()

    private var windows: [WallpaperWindow] = []
    private var mainView: WallpaperView?
    private var statusItem: NSStatusItem!
    private var animation: Timer?
    private var paused = false
    fileprivate var tap: CFMachPort?
    private var tapSource: CFRunLoopSource?
    /// the tap can swallow keys (Accessibility allowed), else it only listens
    private var tapCanBlock = false
    private var askedAccessibility = false
    /// keys whose keyDown was swallowed: their keyUp is swallowed too
    private var swallowed = Set<UInt16>()
    private var sawFirstKey = false
    private var hadAppWindows = false
    private var needsPermission = false
    private var askedPermission = false
    private var housekeepingTicks = 0

    func applicationDidFinishLaunching(_ notification: Notification) {
        Paths.ensureFiles()
        Log.reset()
        Log.write("Keyboard Wallpaper \(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev") started")
        reloadConfig()
        makeStatusItem()
        buildWindows()
        startTap()

        NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification,
                                               object: nil, queue: .main) { [weak self] _ in self?.buildWindows() }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification,
                                                          object: nil, queue: .main) { [weak self] n in
            self?.desktop.appActivated(n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)
        }
        Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in self?.housekeeping() }
    }

    // MARK: windows and frames

    private func buildWindows() {
        windows.forEach { $0.orderOut(nil) }
        windows.removeAll()
        mainView = nil
        if paused { return }
        for (i, screen) in NSScreen.screens.enumerated() {
            // screens[0] is the one with the menu bar: the keyboard goes there
            let view = WallpaperView(app: self, showsKeyboard: i == 0)
            let w = WallpaperWindow(screen: screen, view: view)
            w.orderFrontRegardless()
            windows.append(w)
            if i == 0 { mainView = view }
        }
        requestFrame()
    }

    /// Draws at ~60 fps only while something changes or moves.
    func requestFrame() {
        mainView?.needsDisplay = true
        if animation != nil || paused { return }
        let t = Timer(timeInterval: 1.0 / 60.0, repeats: true) { [weak self] timer in
            guard let self else { timer.invalidate(); return }
            if self.busy && !self.paused {
                self.mainView?.needsDisplay = true
            } else {
                timer.invalidate()
                self.animation = nil
            }
        }
        RunLoop.main.add(t, forMode: .common)
        animation = t
    }

    // MARK: keyboard

    private func startTap() {
        if tap != nil { return }
        // without the permission a tap may be created but never receives keys:
        // ask once, then wait (housekeeping retries) until it is granted
        if !CGPreflightListenEventAccess() {
            if !needsPermission { Log.write("waiting for the Input Monitoring permission") }
            needsPermission = true
            if !askedPermission {
                askedPermission = true
                CGRequestListenEventAccess()   // shows the system prompt once
            }
            return
        }
        var mask: CGEventMask = 0
        for t in [CGEventType.keyDown, .keyUp, .flagsChanged, .leftMouseDown, .rightMouseDown] {
            mask |= CGEventMask(1) << CGEventMask(t.rawValue)
        }
        let callback: CGEventTapCallBack = { _, type, event, refcon in
            if let refcon,
               Unmanaged<AppDelegate>.fromOpaque(refcon).takeUnretainedValue().handle(type, event) {
                return nil   // typed on the desktop: Finder must not see it (type-to-select)
            }
            return Unmanaged.passUnretained(event)
        }
        // with Accessibility the tap may swallow keys typed on the desktop;
        // without it, it only listens (text and keywords still work)
        let canBlock = AXIsProcessTrusted()
        if !canBlock && !askedAccessibility {
            askedAccessibility = true
            let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
            _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)   // system prompt, once
        }
        guard let t = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap,
                                        options: canBlock ? .defaultTap : .listenOnly,
                                        eventsOfInterest: mask, callback: callback,
                                        userInfo: Unmanaged.passUnretained(self).toOpaque()) else {
            if !needsPermission { Log.write("waiting for the Input Monitoring permission") }
            needsPermission = true
            if !askedPermission {
                askedPermission = true
                CGRequestListenEventAccess()   // shows the system prompt once
            }
            return
        }
        let source = CFMachPortCreateRunLoopSource(nil, t, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: t, enable: true)
        tap = t
        tapSource = source
        tapCanBlock = canBlock
        swallowed.removeAll()
        Log.write(canBlock ? "keyboard tap: keys typed on the desktop are kept from Finder"
                           : "keyboard tap: listening only (allow Accessibility so Finder stops selecting files while you type)")
        if needsPermission { Log.write("Input Monitoring allowed") }
        needsPermission = false
    }

    /// Recreates the tap, e.g. as a blocking one once Accessibility is allowed.
    private func restartTap() {
        if let tap { CGEvent.tapEnable(tap: tap, enable: false); CFMachPortInvalidate(tap) }
        if let tapSource { CFRunLoopRemoveSource(CFRunLoopGetMain(), tapSource, .commonModes) }
        tap = nil
        tapSource = nil
        startTap()
    }

    /// true: swallow the event (a key typed on the desktop).
    fileprivate func handle(_ type: CGEventType, _ e: CGEvent) -> Bool {
        switch type {
        case .tapDisabledByTimeout, .tapDisabledByUserInput:
            if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
        case .leftMouseDown, .rightMouseDown:
            if let d = DesktopFocus.isDesktop(at: e.location) { desktop.clicked = d }
        case .keyDown, .keyUp:
            let code = UInt16(truncatingIfNeeded: e.getIntegerValueField(.keyboardEventKeycode))
            if !sawFirstKey { sawFirstKey = true; Log.write("first key received") }
            let typedOnDesktop = key(code, down: type == .keyDown, flags: e.flags)
            guard tapCanBlock else { return false }
            if type == .keyDown {
                if typedOnDesktop { swallowed.insert(code) }
                return typedOnDesktop
            }
            return swallowed.remove(code) != nil
        case .flagsChanged:
            let code = UInt16(truncatingIfNeeded: e.getIntegerValueField(.keyboardEventKeycode))
            if code == 0x39 {   // caps lock only reports its toggles: flash it
                key(code, down: true, flags: e.flags)
                key(code, down: false, flags: e.flags)
            } else if held.contains(code) {
                key(code, down: false, flags: e.flags)
            } else if !e.flags.intersection([.maskShift, .maskControl, .maskAlternate, .maskCommand, .maskSecondaryFn]).isEmpty {
                key(code, down: true, flags: e.flags)
            }
        default:
            break
        }
        return false
    }

    /// Keys that keep working normally even on the desktop: arrows, Home/End,
    /// Page Up/Down, forward delete, Help, F1-F20.
    private static let passThrough: Set<UInt16> = [
        0x7B, 0x7C, 0x7D, 0x7E, 0x73, 0x77, 0x74, 0x79, 0x75, 0x72,
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F,
        0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F, 0x50, 0x5A,
    ]

    /// Lights the key and handles typing; true if the key was typed on the
    /// desktop (then Finder must not get it).
    @discardableResult
    private func key(_ code: UInt16, down: Bool, flags: CGEventFlags) -> Bool {
        let t = now()
        let i = index[code]
        defer { requestFrame() }
        if !down {
            held.remove(code)
            if let i { vis[i].held = false; vis[i].lastUp = t }
            return false
        }
        held.insert(code)
        if let i { vis[i].held = true }
        if modifierCodes.contains(code) { return false }
        // ⌘N, ⌘F, ... move the focus from the desktop into a Finder window
        if flags.contains(.maskCommand) { desktop.clicked = false }

        // text and keywords only while the desktop itself has the focus
        guard desktop.active else { matcher.reset(); return false }
        let onDesktop = !flags.contains(.maskCommand) && !flags.contains(.maskControl)
            && !AppDelegate.passThrough.contains(code)
        guard let typed = translator.translate(code, flags) else { return onDesktop }   // e.g. a dead key waiting
        switch typed {
        case .text(let s): line.push(s, stay: settings.textStay, now: t)
        case .backspace: line.backspace()
        case .clear: line.clear()
        }
        if let (kw, codes) = matcher.feed(typed, code: code, keywords: keywords, now: t) {
            for c in codes { if let k = index[c] { vis[k].kwAt = t } }
            line.markKeyword(kw.word.count)
            desktop.clicked = false   // the opened app takes the focus
            DispatchQueue.main.async {
                do {
                    try launch(kw.open)
                    Log.write("keyword '\(String(kw.word))' -> \(kw.label)")
                } catch {
                    Log.write("could not open \(kw.open): \(error.localizedDescription)")
                }
            }
        }
        return onDesktop
    }

    // MARK: settings, watchdog

    private func reloadConfig() {
        if let data = settingsFile.changed() {
            do {
                settings = try Settings.parse(data)
                Log.write("settings loaded")
            } catch {
                Log.write("settings.json has an error, keeping the old settings: \(error)")
            }
            let kind: LayoutKind = settings.layout == "iso" ? .iso : settings.layout == "ansi" ? .ansi : detectLayout()
            if kind != layoutKind {
                layoutKind = kind
                keys = makeKeys(kind)
                vis = [KeyVis](repeating: KeyVis(), count: keys.count)
                index = Dictionary(keys.enumerated().map { ($0.element.code, $0.offset) }, uniquingKeysWith: { a, _ in a })
            }
            requestFrame()
        }
        if let data = keywordsFile.changed() {
            do {
                keywords = try Keyword.parse(data)
                Log.write("keywords loaded: " + keywords.map { String($0.word) }.sorted().joined(separator: ", "))
            } catch {
                Log.write("keywords.json has an error, keeping the old keywords: \(error)")
            }
        }
    }

    private func housekeeping() {
        reloadConfig()
        // key-ups can get lost (secure input, sleep): release what macOS no longer reports
        let t = now()
        for code in held where !CGEventSource.keyState(.combinedSessionState, key: CGKeyCode(code)) {
            held.remove(code)
            if let i = index[code] { vis[i].held = false; vis[i].lastUp = t }
            requestFrame()
        }
        housekeepingTicks += 1
        if tap == nil && housekeepingTicks % 2 == 0 { startTap() }
        // Accessibility allowed after the start: make the tap a blocking one
        if tap != nil && !tapCanBlock && housekeepingTicks % 2 == 0 && AXIsProcessTrusted() {
            Log.write("Accessibility allowed")
            restartTap()
        }
        // windows are back (Show Desktop ended, other Space): an old desktop click no longer counts
        let appWindows = DesktopFocus.shownWindows().contains { $0.layer == 0 }
        if appWindows && !hadAppWindows { desktop.clicked = false }
        hadAppWindows = appWindows
    }

    // MARK: menu bar

    private func makeStatusItem() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let image = NSImage(systemSymbolName: "keyboard", accessibilityDescription: "Keyboard Wallpaper") {
            image.isTemplate = true
            statusItem.button?.image = image
        } else {
            statusItem.button?.title = "⌨"
        }
        let menu = NSMenu()
        menu.delegate = self
        statusItem.menu = menu
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        func add(_ title: String, _ action: Selector, on: Bool = false) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            item.state = on ? .on : .off
            menu.addItem(item)
        }
        if needsPermission {
            add("⚠︎ Allow Input Monitoring… (then quit and reopen if keys stay dark)", #selector(openPermission))
            menu.addItem(.separator())
        } else if tap != nil && !tapCanBlock {
            add("⚠︎ Allow Accessibility… (so Finder doesn't select files while you type)", #selector(openAccessibility))
            menu.addItem(.separator())
        }
        add("Pause", #selector(togglePause), on: paused)
        menu.addItem(.separator())
        add("Settings…", #selector(openSettings))
        add("Keywords…", #selector(openKeywords))
        add("Open Settings Folder", #selector(openFolder))
        menu.addItem(.separator())
        add("Start at Login", #selector(toggleLogin), on: SMAppService.mainApp.status == .enabled)
        menu.addItem(.separator())
        add("Quit Keyboard Wallpaper", #selector(quit))
    }

    @objc private func togglePause() {
        paused.toggle()
        buildWindows()
        Log.write(paused ? "paused" : "resumed")
    }

    @objc private func openSettings() { openText(Paths.settings) }
    @objc private func openKeywords() { openText(Paths.keywords) }
    @objc private func openFolder() { NSWorkspace.shared.open(Paths.dir) }

    private func openText(_ url: URL) {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        p.arguments = ["-t", url.path]   // the default text editor
        try? p.run()
    }

    @objc private func openAccessibility() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }

    @objc private func openPermission() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") {
            NSWorkspace.shared.open(url)
        }
    }

    @objc private func toggleLogin() {
        do {
            if SMAppService.mainApp.status == .enabled {
                try SMAppService.mainApp.unregister()
            } else {
                try SMAppService.mainApp.register()
            }
        } catch {
            Log.write("start at login: \(error.localizedDescription)")
            let alert = NSAlert()
            alert.messageText = "Could not change \"Start at Login\""
            alert.informativeText = "Move Keyboard Wallpaper to the Applications folder and try again.\n\n\(error.localizedDescription)"
            alert.runModal()
        }
    }

    @objc private func quit() {
        Log.write("stopped")
        NSApp.terminate(nil)
    }
}
