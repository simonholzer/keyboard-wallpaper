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
/// focused after a click on an empty desktop spot, until another app comes to
/// the front, a Finder window is clicked or a Command shortcut is used.
final class DesktopFocus {
    var clicked = false

    var active: Bool {
        clicked && NSWorkspace.shared.frontmostApplication?.bundleIdentifier == "com.apple.finder"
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
