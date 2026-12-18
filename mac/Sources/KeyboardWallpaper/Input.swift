// What a key press types, whether the desktop has the focus, keyword matching
// and opening keyword targets.

import AppKit
import Carbon.HIToolbox

enum Typed {
    case text(String)
    case backspace
    case clear
}

/// Characters from key codes with the active input source, including Option
/// characters and dead keys (^ then e = ê). Keeps its own dead-key state, so the
/// app you type in is not disturbed.
final class Translator {
    private var deadState: UInt32 = 0

    func translate(_ code: UInt16, _ flags: CGEventFlags) -> Typed? {
        if modifierCodes.contains(code) { return nil }
        switch code {
        case 0x33: deadState = 0; return .backspace          // delete
        case 0x24, 0x4C, 0x35: deadState = 0; return .clear   // return, enter, escape
        default: break
        }
        // Command / Control shortcuts type nothing
        if flags.contains(.maskCommand) || flags.contains(.maskControl) { deadState = 0; return nil }
        if code == 0x30 { return .text(" ") }                // tab

        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
              let ptr = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(ptr).takeUnretainedValue()
        guard let bytes = CFDataGetBytePtr(data) else { return nil }
        let layout = UnsafeRawPointer(bytes).assumingMemoryBound(to: UCKeyboardLayout.self)

        var mods: UInt32 = 0
        if flags.contains(.maskShift) { mods |= UInt32(shiftKey >> 8) }
        if flags.contains(.maskAlternate) { mods |= UInt32(optionKey >> 8) }
        if flags.contains(.maskAlphaShift) { mods |= UInt32(alphaLock >> 8) }

        var chars = [UniChar](repeating: 0, count: 8)
        var length = 0
        let status = UCKeyTranslate(layout, code, UInt16(kUCKeyActionDown), mods & 0xFF,
                                    UInt32(LMGetKbdType()), 0, &deadState, chars.count, &length, &chars)
        guard status == noErr, length > 0 else { return nil }   // nothing yet: a dead key is waiting
        let text = String(utf16CodeUnits: chars, count: length)
        let printable = String(String.UnicodeScalarView(text.unicodeScalars.filter { $0.value >= 32 && $0.value != 127 }))
        return printable.isEmpty ? nil : .text(printable)
    }
}

/// Remembers what was typed on the desktop and finds keywords in it.
final class Matcher {
    private var typed: [(Character, UInt16)] = []
    private var last: Double?

    func reset() { typed.removeAll() }

    func feed(_ t: Typed, code: UInt16, keywords: [Keyword], now: Double) -> (Keyword, [UInt16])? {
        if let l = last, now - l > 5 { typed.removeAll() }
        last = now
        switch t {
        case .text(let s): for c in s.lowercased() { typed.append((c, code)) }
        case .backspace: if !typed.isEmpty { typed.removeLast() }
        case .clear: typed.removeAll()
        }
        if typed.count > 40 { typed.removeFirst(typed.count - 40) }
        for kw in keywords {
            let n = kw.word.count
            guard typed.count >= n else { continue }
            let tail = typed.suffix(n)
            if tail.map({ $0.0 }) == kw.word {
                let codes = tail.map { $0.1 }
                typed.removeAll()
                return (kw, codes)
            }
        }
        return nil
    }
}

/// macOS has no "desktop window has the focus" flag. The desktop counts as
/// focused
/// - when no app window is on screen at all (everything closed or minimized,
///   Show Desktop, an empty Space) - whatever app is in front, or
/// - when Finder is in front and tells (Accessibility) that its desktop has
///   the focus - however you got there (click, Space swipe, Command-Tab), or
/// - without Accessibility: after a click on an empty desktop spot (until
///   another app comes to the front, a Finder window is clicked or a Command
///   shortcut is used), or when Finder is in front with none of its windows shown.
/// Never while Spotlight is open.
final class DesktopFocus {
    var clicked = false

    var active: Bool {
        let shown = DesktopFocus.shownWindows()
        // the Spotlight search panel (not its small menu bar icon)
        if shown.contains(where: { $0.owner == "Spotlight" && $0.layer > 0 && $0.width > 200 && $0.height > 40 }) { return false }
        let front = NSWorkspace.shared.frontmostApplication
        let anyAppWindow = shown.contains { $0.layer == 0 }
        // nothing but the desktop is visible (Show Desktop, empty Space, all
        // minimized): whichever app is in front - even Finder, whose focus may
        // still be on a window pushed off screen - typing belongs to the desktop
        if !anyAppWindow && !shown.contains(where: { $0.pid == front?.processIdentifier && $0.layer < 20 }) { return true }
        if let front, front.bundleIdentifier == "com.apple.finder" {
            // Finder knows best: its focused "window" is the desktop itself
            if let onDesktop = DesktopFocus.finderFocusesDesktop(front.processIdentifier) { return onDesktop }
            return clicked || !shown.contains { $0.layer == 0 && $0.pid == front.processIdentifier }
        }
        guard let front else { return !anyAppWindow }
        // its panels (layer 1-19) could take typing; menu bar items and the like (20+) can't
        return !anyAppWindow && !shown.contains { $0.pid == front.processIdentifier && $0.layer < 20 }
    }

    struct Shown { let pid: pid_t; let layer: Int; let owner: String; let width: CGFloat; let height: CGFloat }

    /// Windows on screen (not minimized, not hidden), without the desktop
    /// picture/icons and without our own.
    static func shownWindows() -> [Shown] {
        guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
            return []
        }
        let me = ProcessInfo.processInfo.processIdentifier
        return list.compactMap { w in
            let pid = (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value ?? 0
            let layer = (w[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
            guard pid != me, layer >= 0 else { return nil }
            if let a = (w[kCGWindowAlpha as String] as? NSNumber)?.doubleValue, a == 0 { return nil }
            guard let b = w[kCGWindowBounds as String] as? NSDictionary,
                  let r = CGRect(dictionaryRepresentation: b), r.width > 2, r.height > 2 else { return nil }
            // Show Desktop pushes windows to the screen edge instead of hiding them
            guard isVisible(r) else { return nil }
            return Shown(pid: pid, layer: layer, owner: w[kCGWindowOwnerName as String] as? String ?? "", width: r.width, height: r.height)
        }
    }

    /// Whether Finder's focus is on the desktop (subrole AXDesktop) rather than
    /// one of its windows. nil without the Accessibility permission.
    static func finderFocusesDesktop(_ pid: pid_t) -> Bool? {
        guard AXIsProcessTrusted() else { return nil }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.1)
        func subrole(_ attribute: String) -> String? {
            var value: CFTypeRef?
            guard AXUIElementCopyAttributeValue(app, attribute as CFString, &value) == .success,
                  let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
            var sub: CFTypeRef?
            AXUIElementCopyAttributeValue(value as! AXUIElement, kAXSubroleAttribute as CFString, &sub)
            return (sub as? String) ?? ""
        }
        if let window = subrole(kAXFocusedWindowAttribute) { return window == "AXDesktop" }
        if let element = subrole(kAXFocusedUIElementAttribute) { return element == "AXDesktop" }
        return nil
    }

    /// At least 40 x 40 points of the rectangle are on a display.
    static func isVisible(_ r: CGRect) -> Bool {
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(0, nil, &count) == .success, count > 0 else { return true }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetActiveDisplayList(count, &ids, &count) == .success else { return true }
        return ids.prefix(Int(count)).contains { id in
            let v = r.intersection(CGDisplayBounds(id))
            return !v.isNull && v.width >= 40 && v.height >= 40
        }
    }

    private static func isScreenSized(_ r: CGRect) -> Bool {
        NSScreen.screens.contains { r.width >= $0.frame.width - 1 && r.height >= $0.frame.height - 1 }
    }

    /// Whether the UI element under the point belongs to the process. Without
    /// the Accessibility permission this can't be checked: assume it doesn't.
    private static func hitsProcess(_ pid: pid_t, at p: CGPoint) -> Bool {
        guard AXIsProcessTrusted() else { return false }
        let system = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(system, 0.1)
        var element: AXUIElement?
        guard AXUIElementCopyElementAtPosition(system, Float(p.x), Float(p.y), &element) == .success,
              let element else { return false }
        var owner: pid_t = 0
        return AXUIElementGetPid(element, &owner) == .success && owner == pid
    }

    func appActivated(_ app: NSRunningApplication?) {
        if app?.bundleIdentifier != "com.apple.finder" { clicked = false }
    }

    /// true: the click hit the desktop, false: a window, nil: menu bar, Dock or
    /// another overlay (no change).
    static func isDesktop(at p: CGPoint) -> Bool? {
        guard let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] else {
            return nil
        }
        let me = ProcessInfo.processInfo.processIdentifier
        for w in list {   // front to back
            guard let b = w[kCGWindowBounds as String] as? NSDictionary,
                  let rect = CGRect(dictionaryRepresentation: b), rect.contains(p) else { continue }
            if let a = (w[kCGWindowAlpha as String] as? NSNumber)?.doubleValue, a == 0 { continue }
            let layer = (w[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
            let pid = (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value ?? 0
            if pid == me || layer < 0 { return true }   // our wallpaper or the desktop layers
            if layer == 0 { return false }              // a normal window
            // the Dock (and other overlays) report a transparent window as big
            // as the whole screen: only count it when the click really hits it
            if isScreenSized(rect) && !hitsProcess(pid, at: p) { continue }
            return nil                                   // menu bar, Dock, panels
        }
        return true
    }
}

/// Opens a keyword target with /usr/bin/open: links, paths, bundle IDs or app names.
func launch(_ target: String) throws {
    var t = target.trimmingCharacters(in: .whitespaces)
    if t.hasPrefix("~") { t = (t as NSString).expandingTildeInPath }
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/bin/open")
    if t.contains("://") || t.hasPrefix("/") {
        p.arguments = [t]
    } else if t.range(of: #"^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+){2,}$"#, options: .regularExpression) != nil {
        p.arguments = ["-b", t]
    } else {
        p.arguments = ["-a", t]
    }
    try p.run()
}
