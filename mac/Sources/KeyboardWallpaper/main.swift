// Keyboard Wallpaper for macOS - a live desktop wallpaper that shows a keyboard
// outline, lights up the keys you press and shows what you type on the desktop.
// Typing a keyword on the desktop opens an app.

import AppKit

let args = CommandLine.arguments

// KeyboardWallpaper --screenshot out.png idle|typing|keyword [iso|ansi] [width height]
if args.count > 1 && args[1] == "--screenshot" {
    _ = NSApplication.shared
    let path = args.count > 2 ? args[2] : "screenshot.png"
    let scene = args.count > 3 ? args[3] : "idle"
    let kind: LayoutKind = (args.count > 4 && args[4] == "ansi") ? .ansi : .iso
    let w = args.count > 5 ? Int(args[5]) ?? 1600 : 1600
    let h = args.count > 6 ? Int(args[6]) ?? 1000 : 1000
    exit(renderPNG(path: path, scene: scene, kind: kind, width: w, height: h) ? 0 : 1)
}

// KeyboardWallpaper --selftest : checks layout and timing maths (used by CI)
if args.count > 1 && args[1] == "--selftest" {
    var ok = true
    func check(_ cond: Bool, _ what: String) {
        print((cond ? "ok   " : "FAIL ") + what)
        if !cond { ok = false }
    }
    for kind in [LayoutKind.iso, .ansi] {
        let keys = makeKeys(kind)
        check(Set(keys.map { $0.code }).count == keys.count, "\(kind): every key code once")
        for y in 0..<5 {
            let rowKeys = keys.filter { Int($0.y) == y && !(($0.y == 4.5)) }
            let right = rowKeys.map { $0.x + $0.w }.max() ?? 0
            check(abs(right - boardW) < 0.001 || (kind == .iso && (y == 1 || y == 2)), "\(kind): row \(y) ends at 15 (\(right))")
        }
        check(keys.allSatisfy { $0.x >= 0 && $0.x + $0.w <= boardW + 0.001 && $0.y + $0.h <= boardH + 0.001 }, "\(kind): inside the board")
    }
    check(abs(easeIn(0.5) - 0.3153) < 0.01, "ease-in(0.5) = \(easeIn(0.5))")
    check(abs(easeIn(0)) < 1e-4 && abs(easeIn(1) - 1) < 1e-4, "ease-in ends")
    let kw = try? Keyword.parse(defaultKeywords.data(using: .utf8)!)
    check(kw?.count == 4, "default keywords parse")
    let st = try? Settings.parse(defaultSettings.data(using: .utf8)!)
    check(st?.font == "OCR A Extended" && st?.scale == 0.6, "default settings parse")
    let tmpFont = FileManager.default.temporaryDirectory.appendingPathComponent("kw-font-test.ttf").path
    _ = FileManager.default.createFile(atPath: tmpFont, contents: Data())
    check(Paths.fontPath(tmpFont) == tmpFont, "custom font path resolves")
    check(Paths.fontPath("Menlo") == nil, "font name is not a path")
    try? FileManager.default.removeItem(atPath: tmpFont)
    let shown = DesktopFocus.shownWindows()
    for w in shown { print("info   window: \(w.owner) layer \(w.layer) \(Int(w.width))x\(Int(w.height))") }
    print("info front app: \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "none"); desktop focus: \(DesktopFocus().active), \(shown.count) windows on screen (\(shown.filter { $0.layer == 0 }.count) app windows)")
    let m = Matcher()
    var hit: String?
    for c in "xxclaude" {
        if let r = m.feed(.text(String(c)), code: 0, keywords: kw ?? [], now: 0) { hit = String(r.0.word) }
    }
    check(hit == "claude", "keyword matching")

    let apps = [
        Keyword(word: Array("visualstudiocode"), label: "Visual Studio Code", open: "/Applications/Visual Studio Code.app"),
        Keyword(word: Array("googlechrome"), label: "Google Chrome", open: "/Applications/Google Chrome.app")
    ]
    check(topSuggestion(typed: "visual st", keywords: [], apps: apps)?.label == "Visual Studio Code", "autocomplete with spaces")
    check(topSuggestion(typed: "visual studio code", keywords: [], apps: apps)?.label == "Visual Studio Code", "full long name still matches")
    check(topSuggestion(typed: "chr", keywords: [], apps: apps)?.label == "Google Chrome", "autocomplete later word")
    check(topSuggestion(typed: "open visual st", keywords: [], apps: apps)?.label == "Visual Studio Code", "autocomplete ignores text before the app")
    let typing = Matcher()
    for c in "visual studio code" { typing.feed(.text(String(c)), code: 0, keywords: [], now: 100) }
    check(topSuggestion(typed: typing.text, keywords: [], apps: apps)?.label == "Visual Studio Code", "typing session keeps the suggestion")
    check(!typing.expired(now: 104, idle: typingIdleSeconds), "typing session survives while typing")
    check(typing.expired(now: 110, idle: typingIdleSeconds), "typing session expires after idle")
    typing.feed(.backspace, code: 0, keywords: [], now: 111)
    check(typing.text == "visual studio cod", "backspace edits the typed text")
    let line = TextLine()
    line.push("long app name", stay: 0.01, now: 0)
    line.hold()
    check(!line.tick(100) && line.letters.count == 13, "typed line stays while held")
    exit(ok ? 0 : 1)
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
