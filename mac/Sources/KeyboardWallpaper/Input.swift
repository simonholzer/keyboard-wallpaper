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

/// Remembers what was typed on the desktop, finds manual keywords in it and
/// feeds autocomplete. The state ends only on launch, clear, focus loss or
/// after an idle pause.
final class Matcher {
    private var typed: [(Character, UInt16)] = []
    private var last: Double?
    private let maxInput = 80

    var isEmpty: Bool { typed.isEmpty }
    var count: Int { typed.count }
    var codes: [UInt16] { typed.map { $0.1 } }
    var text: String { String(typed.map { $0.0 }) }

    func reset() {
        typed.removeAll()
        last = nil
    }

    /// True after `idle` without a key press.
    func expired(now: Double, idle: Double) -> Bool {
        guard let last else { return false }
        return now - last > idle
    }

    func feed(_ t: Typed, code: UInt16, keywords: [Keyword], now: Double) -> (Keyword, [UInt16])? {
        switch t {
        case .text(let s): for c in s.lowercased() { typed.append((c, code)) }
        case .backspace: if !typed.isEmpty { typed.removeLast() }
        case .clear: typed.removeAll()
        }
        if typed.count > maxInput { typed.removeFirst(typed.count - maxInput) }
        last = typed.isEmpty ? nil : now
        for kw in keywords {
            let n = kw.word.count
            guard typed.count >= n else { continue }
            let tail = typed.suffix(n)
            if tail.map({ $0.0 }) == kw.word {
                let codes = tail.map { $0.1 }
                reset()
                return (kw, codes)
            }
        }
        return nil
    }
}

/// macOS has no "desktop window has the focus" flag. The desktop counts as
/// focused
/// - after a click on an empty desktop spot (until another app comes to the
///   front, a Finder window is clicked or a Command shortcut is used), or
/// - when Finder is in front and none of its windows is on screen, or
/// - when no app window is on screen at all (everything closed or minimized) -
///   whatever app is in front then has nothing to type into.
/// Never while Spotlight is open.
final class DesktopFocus {
    var clicked = false

    var active: Bool {
        let shown = DesktopFocus.shownWindows()
        // the Spotlight search panel (not its small menu bar icon)
        if shown.contains(where: { $0.owner == "Spotlight" && $0.layer > 0 && $0.width > 200 && $0.height > 40 }) { return false }
        let front = NSWorkspace.shared.frontmostApplication
        let anyAppWindow = shown.contains { $0.layer == 0 }
        if front?.bundleIdentifier == "com.apple.finder" {
            return clicked || !shown.contains { $0.layer == 0 && $0.pid == front?.processIdentifier }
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
            return Shown(pid: pid, layer: layer, owner: w[kCGWindowOwnerName as String] as? String ?? "", width: r.width, height: r.height)
        }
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
