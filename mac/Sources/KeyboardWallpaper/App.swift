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
                                    suggestion: app.suggestion?.label,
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
    var suggestion: Keyword?
    var busy = false

    private var layoutKind: LayoutKind?
    private var index: [UInt16: Int] = [:]
    private var held = Set<UInt16>()
    private var keywords: [Keyword] = []
    private let settingsFile = Watched(Paths.settings)
    private let keywordsFile = Watched(Paths.keywords)
    private let translator = Translator()
    private let matcher = Matcher()
    private var discovered: [Keyword] = []
    private var appsReady = false
    private var appsTicks = 0
    private let desktop = DesktopFocus()

    private var windows: [WallpaperWindow] = []
    private var mainView: WallpaperView?
    private var statusItem: NSStatusItem!
    private var animation: Timer?
    private var paused = false
    fileprivate var tap: CFMachPort?
    private var needsPermission = false
    private var askedPermission = false
    private var housekeepingTicks = 0

    func applicationDidFinishLaunching(_ notification: Notification) {
        Paths.ensureFiles()
        Log.reset()
        Log.write("Keyboard Wallpaper \(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev") started")
        reloadConfig()
        refreshApps()
        makeStatusItem()
        buildWindows()
        startTap()

        NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification,
                                               object: nil, queue: .main) { [weak self] _ in self?.buildWindows() }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification,
                                                          object: nil, queue: .main) { [weak self] n in
            guard let self else { return }
            self.desktop.appActivated(n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)
            if !self.desktop.active {
                self.endSession(now: now())
            }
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
            if let refcon {
                Unmanaged<AppDelegate>.fromOpaque(refcon).takeUnretainedValue().handle(type, event)
            }
            return Unmanaged.passUnretained(event)
        }
        guard let t = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .listenOnly,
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
        if needsPermission { Log.write("Input Monitoring allowed") }
        needsPermission = false
    }

    fileprivate func handle(_ type: CGEventType, _ e: CGEvent) {
        switch type {
        case .tapDisabledByTimeout, .tapDisabledByUserInput:
            if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
        case .leftMouseDown, .rightMouseDown:
            if let d = DesktopFocus.isDesktop(at: e.location) {
                desktop.clicked = d
                if !desktop.active { endSession(now: now()) }
            }
        case .keyDown, .keyUp:
            let code = UInt16(truncatingIfNeeded: e.getIntegerValueField(.keyboardEventKeycode))
            key(code, down: type == .keyDown, flags: e.flags)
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
    }

    private func key(_ code: UInt16, down: Bool, flags: CGEventFlags) {
        let t = now()
        let i = index[code]
        defer { requestFrame() }
        if !down {
            held.remove(code)
            if let i { vis[i].held = false; vis[i].lastUp = t }
            return
        }
        let repeated = held.contains(code)
        held.insert(code)
        if let i { vis[i].held = true }
        if modifierCodes.contains(code) { return }
        // ⌘N, ⌘F, ... move the focus from the desktop into a Finder window
        if flags.contains(.maskCommand) { desktop.clicked = false }

        // text and keywords only while the desktop itself has the focus
        guard desktop.active else {
            endSession(now: t)
            return
        }
        // Tab or Return opens the proposed app. Space keeps typing a long name.
        if !repeated && (code == 0x30 || code == 0x24 || code == 0x4C), let app = suggestion {
            acceptSuggestion(app, now: t)
            return
        }
        guard let typed = translator.translate(code, flags) else { return }
        switch typed {
        case .text(let s):
            // A new session must not revive letters that were fading out.
            if matcher.isEmpty && !line.held { line.discard() }
            line.push(s, stay: settings.textStay, now: t)
            line.hold()
        case .backspace:
            line.backspace()
            line.hold()
        case .clear:
            line.clear()
        }
        if let (kw, codes) = matcher.feed(typed, code: code, keywords: keywords, now: t) {
            for c in codes { if let k = index[c] { vis[k].kwAt = t } }
            line.markKeyword(kw.word.count)
            line.release(stay: settings.textStay, now: t)
            suggestion = nil
            DispatchQueue.main.async {
                do {
                    try launch(kw.open)
                    Log.write("opened '\(kw.label)' -> \(kw.open)")
                } catch {
                    Log.write("could not open \(kw.open): \(error.localizedDescription)")
                }
            }
            return
        }
        if case .backspace = typed, matcher.isEmpty {
            line.release(stay: settings.textStay, now: t)
        }
        refreshSuggestion()
    }

    // MARK: settings, watchdog

    private func reloadConfig() {
        var changed = false
        if let data = settingsFile.changed() {
            do {
                settings = try Settings.parse(data)
                changed = true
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
                changed = true
                Log.write("keywords loaded: " + keywords.map { String($0.word) }.sorted().joined(separator: ", "))
            } catch {
                Log.write("keywords.json has an error, keeping the old keywords: \(error)")
            }
        }
        if changed { refreshSuggestion() }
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
        // Only a real idle pause ends the typing session. While keys keep
        // coming, the suggestion and typed name stay on screen.
        if !matcher.isEmpty && matcher.expired(now: t, idle: max(typingIdleSeconds, settings.textStay)) {
            endSession(now: t)
        }
        housekeepingTicks += 1
        appsTicks += 1
        if appsTicks >= 8 { appsTicks = 0; refreshApps() }
        if tap == nil && housekeepingTicks % 2 == 0 { startTap() }
    }

    // MARK: autocomplete and app discovery

    private func refreshSuggestion() {
        // With the text bar hidden there is nothing to show, so do not accept a
        // suggestion that the user cannot see either.
        suggestion = settings.textBar && !matcher.isEmpty
            ? topSuggestion(typed: matcher.text, keywords: keywords, apps: discovered)
            : nil
    }

    private func endSession(now t: Double) {
        let active = !matcher.isEmpty || suggestion != nil || line.held
        matcher.reset()
        suggestion = nil
        line.release(stay: settings.textStay, now: t)
        if active { requestFrame() }
    }

    /// Scans the Applications folders. Runs at launch and every few seconds;
    /// new apps are logged and appear in autocomplete without a restart.
    private func refreshApps() {
        let apps = AppCatalog.installed()
        if !appsReady {
            appsReady = true
            Log.write("detected \(apps.count) installed apps")
        } else {
            let old = Set(discovered.map { $0.label })
            let next = Set(apps.map { $0.label })
            for name in next.subtracting(old).sorted() { Log.write("new app detected: \(name)") }
            for name in old.subtracting(next).sorted() { Log.write("app removed: \(name)") }
        }
        discovered = apps
        refreshSuggestion()
        if !matcher.isEmpty { requestFrame() }
    }

    /// Opens the proposed app: green flash, typed-word highlight, then launch.
    private func acceptSuggestion(_ app: Keyword, now t: Double) {
        for c in matcher.codes { if let k = index[c] { vis[k].kwAt = t } }
        let n = matcher.count
        line.markKeyword(n)
        line.release(stay: settings.textStay, now: t)
        endSession(now: t)
        DispatchQueue.main.async {
            do {
                try launch(app.open)
                Log.write("opened '\(app.label)' -> \(app.open)")
            } catch {
                Log.write("could not open \(app.open): \(error.localizedDescription)")
            }
        }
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
