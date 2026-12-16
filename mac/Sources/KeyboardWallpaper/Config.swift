// settings.json and keywords.json in ~/Library/Application Support/Keyboard Wallpaper.
// Same names and defaults as the Windows version.

import AppKit

struct RGB {
    var r: CGFloat, g: CGFloat, b: CGFloat

    static func hex(_ text: String) -> RGB? {
        var t = text.trimmingCharacters(in: .whitespaces)
        if t.hasPrefix("#") { t.removeFirst() }
        guard t.count == 6, let v = UInt32(t, radix: 16) else { return nil }
        return RGB(r: CGFloat((v >> 16) & 0xFF) / 255, g: CGFloat((v >> 8) & 0xFF) / 255, b: CGFloat(v & 0xFF) / 255)
    }
    func cg(_ a: CGFloat) -> CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
    func ns(_ a: CGFloat) -> NSColor { NSColor(srgbRed: r, green: g, blue: b, alpha: a) }
}

struct Settings {
    var accent = RGB.hex("#EDEDF2")!
    var kwColor = RGB.hex("#66D999")!
    var outline = RGB.hex("#FFFFFF")!
    var outlineAlpha: CGFloat = 0.22
    var bg = RGB.hex("#101012")!
    var fadeMs: Double = 300
    var textBar = true
    var textStay: Double = 1.2
    var textSize: CGFloat = 1.0
    var font = "OCR A Extended"
    var scale: CGFloat = 0.6
    var posY: CGFloat = 0.5
    var layout = "auto"

    static func parse(_ data: Data) throws -> Settings {
        guard let o = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw ConfigError.message("the file must contain { ... }")
        }
        func num(_ k: String) -> Double? { (o[k] as? NSNumber)?.doubleValue }
        func col(_ k: String) -> RGB? { (o[k] as? String).flatMap(RGB.hex) }
        func clamp(_ v: Double, _ lo: Double, _ hi: Double) -> Double { min(max(v, lo), hi) }
        var s = Settings()
        if let c = col("keyColor") { s.accent = c }
        if let c = col("keywordColor") { s.kwColor = c }
        if let c = col("outlineColor") { s.outline = c }
        if let c = col("background") { s.bg = c }
        if let v = num("outlineOpacity") { s.outlineAlpha = CGFloat(clamp(v / 100, 0, 1)) }
        if let v = num("keyFadeMs") { s.fadeMs = clamp(v, 16, 5000) }
        if let v = o["showText"] as? Bool { s.textBar = v }
        if let v = num("textSeconds") { s.textStay = clamp(v, 0.1, 30) }
        if let v = num("textSize") { s.textSize = CGFloat(clamp(v / 100, 0.2, 4)) }
        if let v = o["font"] as? String, !v.trimmingCharacters(in: .whitespaces).isEmpty { s.font = v }
        if let v = num("size") { s.scale = CGFloat(clamp(v / 100, 0.1, 1)) }
        if let v = num("verticalPosition") { s.posY = CGFloat(clamp(v / 100, 0, 1)) }
        if let v = o["layout"] as? String { s.layout = v.lowercased() }
        return s
    }
}

struct Keyword {
    let word: [Character]
    let label: String
    let open: String

    /// Longest first, so "notes2" wins over "notes".
    static func parse(_ data: Data) throws -> [Keyword] {
        guard let o = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw ConfigError.message("the file must contain { ... }")
        }
        var out: [Keyword] = []
        for (word, value) in o where !word.hasPrefix("_") {
            guard let d = value as? [String: Any],
                  let open = d["open"] as? String, !open.trimmingCharacters(in: .whitespaces).isEmpty else { continue }
            let w = Array(word.lowercased())
            if w.isEmpty { continue }
            out.append(Keyword(word: w, label: d["label"] as? String ?? word, open: open))
        }
        return out.sorted { $0.word.count > $1.word.count }
    }
}

enum ConfigError: Error, CustomStringConvertible {
    case message(String)
    var description: String { if case .message(let m) = self { return m }; return "" }
}

enum Paths {
    static let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("Keyboard Wallpaper", isDirectory: true)
    static var settings: URL { dir.appendingPathComponent("settings.json") }
    static var keywords: URL { dir.appendingPathComponent("keywords.json") }
    static var log: URL { dir.appendingPathComponent("log.txt") }

    /// Resolves the `font` setting to a font file. Absolute paths are used as-is;
    /// relative paths are relative to the settings folder.
    static func fontPath(_ value: String) -> String? {
        let trimmed = value.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty { return nil }
        let expanded = (trimmed as NSString).expandingTildeInPath
        let url = expanded.hasPrefix("/") ? URL(fileURLWithPath: expanded) : dir.appendingPathComponent(expanded)
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDir), !isDir.boolValue else { return nil }
        return url.path
    }

    static func ensureFiles() {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        if !FileManager.default.fileExists(atPath: settings.path) {
            try? defaultSettings.write(to: settings, atomically: true, encoding: .utf8)
        }
        if !FileManager.default.fileExists(atPath: keywords.path) {
            try? defaultKeywords.write(to: keywords, atomically: true, encoding: .utf8)
        }
    }
}

let defaultSettings = """
{
  "_help": "Changes apply as soon as you save. Colours are #RRGGBB. layout: auto, iso (European) or ansi (US). font: an installed font name or a path to a .ttf/.otf/.ttc file (relative paths use this folder).",
  "keyColor": "#EDEDF2",
  "keywordColor": "#66D999",
  "outlineColor": "#FFFFFF",
  "outlineOpacity": 22,
  "background": "#101012",
  "keyFadeMs": 300,
  "showText": true,
  "textSeconds": 1.2,
  "textSize": 100,
  "font": "OCR A Extended",
  "size": 60,
  "verticalPosition": 50,
  "layout": "auto"
}

"""

let defaultKeywords = """
{
  "_help": "Click an empty spot of the desktop, then type a keyword to open it. 'open' can be an app name (Google Chrome), a bundle ID (com.google.Chrome), a file or folder (~/Downloads) or a link (https://...). Changes apply as soon as you save.",
  "claude": { "label": "Claude", "open": "Claude" },
  "chrome": { "label": "Chrome", "open": "Google Chrome" },
  "notes": { "label": "Obsidian", "open": "Obsidian" },
  "files": { "label": "Finder", "open": "~" }
}

"""

/// Re-reads a file only when its modification date changed.
final class Watched {
    let url: URL
    private var stamp: Date?
    init(_ url: URL) { self.url = url }

    func changed() -> Data? {
        let m = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.modificationDate] as? Date
        if m != nil && m == stamp { return nil }
        stamp = m
        return try? Data(contentsOf: url)
    }
}

enum Log {
    private static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm:ss"
        return f
    }()

    static func reset() { try? "".write(to: Paths.log, atomically: true, encoding: .utf8) }

    static func write(_ message: String) {
        let line = "\(formatter.string(from: Date()))  \(message)\n"
        guard let data = line.data(using: .utf8) else { return }
        if let h = try? FileHandle(forWritingTo: Paths.log) {
            h.seekToEndOfFile()
            h.write(data)
            try? h.close()
        } else {
            try? data.write(to: Paths.log)
        }
    }
}
