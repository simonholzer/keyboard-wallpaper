// Drawing with Core Graphics. Same proportions and timings as the Windows
// version (render.rs) and the Wallpaper Engine version (index.html).
// Coordinates are top-left based (the views are flipped).

import AppKit

let keywordTime = 1.1   // seconds the keyword colour stays on the keys

struct KeyVis {
    var held = false
    var lastUp: Double?
    var kwAt: Double?
}

final class Painter {
    private var fontCache: (String, CGFloat, NSFont)?
    private var widths: [Character: CGFloat] = [:]

    /// The font by name or family; "OCR A Extended" also as "OCR A"; Menlo if missing.
    private func font(_ family: String, _ size: CGFloat) -> NSFont {
        if let c = fontCache, c.0 == family, c.1 == size { return c.2 }
        let words = family.split(separator: " ").map(String.init)
        var found: NSFont?
        var n = words.count
        while found == nil && n > 0 {
            let name = words[..<n].joined(separator: " ")
            found = NSFont(name: name, size: size)
                ?? NSFontManager.shared.font(withFamily: name, traits: [], weight: 5, size: size)
            n -= 1
        }
        let f = found ?? NSFont(name: "Menlo", size: size) ?? NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
        fontCache = (family, size, f)
        widths = [:]
        return f
    }

    /// Draws one frame into the current (flipped) graphics context. `area` is the
    /// part the keyboard is centred in. Returns true while something animates.
    func draw(_ cg: CGContext, s: Settings, keys: [Key], vis: [KeyVis], line: TextLine,
              full: CGRect, area: CGRect, now: Double) -> Bool {
        var busy = false
        cg.setFillColor(s.bg.cg(1))
        cg.fill(full)
        if area.isEmpty { return false }

        // geometry - same formulas as the other versions
        let lineH = 1.1 * s.textSize
        let gap: CGFloat = 0.5
        let extra = s.textBar ? lineH + gap : 0
        let u = min(area.width * s.scale / boardW, area.height * 0.85 / (boardH + extra))
        let ox = area.minX + (area.width - boardW * u) / 2
        let oy = area.minY + area.height * s.posY - (boardH + extra) * u / 2 + extra * u
        cg.setLineWidth(max(0.018 * u, 1))

        // outlines
        cg.setStrokeColor(s.outline.cg(s.outlineAlpha))
        for k in keys {
            cg.addPath(shape(k, u, ox, oy))
            cg.strokePath()
        }

        // pressed keys and keyword flash
        for (k, v) in zip(keys, vis) {
            var a: Double = 0
            if v.held {
                a = 1
            } else if let up = v.lastUp {
                let t = (now - up) * 1000 / s.fadeMs
                if t < 1 { a = (1 - t) * (1 - t) }
            }
            var kw: Double = 0
            if let at = v.kwAt {
                let t = max((now - at) / keywordTime, 0)
                if t < 1 { kw = 1 - t * t }
            }
            if a <= 0 && kw <= 0 { continue }
            busy = true
            let c = kw > 0 ? s.kwColor : s.accent
            let alpha = CGFloat(max(a, kw))
            let path = shape(k, u, ox, oy)
            cg.setFillColor(c.cg(0.85 * alpha))
            cg.addPath(path)
            cg.fillPath()
            cg.setStrokeColor(c.cg(alpha))
            cg.addPath(path)
            cg.strokePath()
        }

        // typed text, centred above the keyboard
        if s.textBar && !line.letters.isEmpty {
            if line.tick(now) { busy = true }
            let fontSize = 0.8 * s.textSize * u
            let top = oy - (lineH + gap) * u
            let height = lineH * u
            let f = font(s.font, fontSize)
            let spacing = 0.06 * fontSize
            func advance(_ c: Character) -> CGFloat {
                if let w = widths[c] { return w }
                let w = (String(c) as NSString).size(withAttributes: [.font: f]).width + spacing
                widths[c] = w
                return w
            }
            // longer than the keyboard: drop the oldest letters
            while !line.letters.isEmpty && line.letters.reduce(0, { $0 + advance($1.ch) }) > boardW * u * 0.95 {
                line.letters.removeFirst()
            }
            let parts = line.letters.compactMap { l -> (Character, CGFloat, CGFloat, Bool)? in
                guard let (op, wf) = l.state(now) else { return nil }
                return (l.ch, CGFloat(op), CGFloat(wf), l.keyword)
            }
            let ws = parts.map { advance($0.0) * $0.2 }
            var x = ox + (boardW * u - ws.reduce(0, +)) / 2
            let textH = f.ascender - f.descender + f.leading
            let y = top + (height - textH) / 2
            for (p, w) in zip(parts, ws) {
                if p.1 > 0 && w > 0 {
                    let (c, a): (RGB, CGFloat) = p.3 ? (s.kwColor, 0.95) : (s.accent, 0.9)
                    cg.saveGState()
                    cg.clip(to: CGRect(x: x, y: top, width: w, height: height))
                    (String(p.0) as NSString).draw(at: NSPoint(x: x, y: y),
                                                   withAttributes: [.font: f, .foregroundColor: c.ns(a * p.1)])
                    cg.restoreGState()
                }
                x += w
            }
        }
        return busy
    }

    private func shape(_ k: Key, _ u: CGFloat, _ ox: CGFloat, _ oy: CGFloat) -> CGPath {
        let g = 0.06 * u
        let r = 0.12 * u
        let x = ox + k.x * u + g, y = oy + k.y * u + g
        let w = k.w * u - 2 * g, h = k.h * u - 2 * g
        if k.isoEnter {
            // 1.5 wide on top, 1.25 wide below
            let st = 0.25 * u
            let mid = y + u - 2 * g
            return roundPoly([CGPoint(x: x, y: y), CGPoint(x: x + w, y: y), CGPoint(x: x + w, y: y + h),
                              CGPoint(x: x + st, y: y + h), CGPoint(x: x + st, y: mid), CGPoint(x: x, y: mid)], r)
        }
        let rr = min(r, w / 2, h / 2)
        return CGPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerWidth: rr, cornerHeight: rr, transform: nil)
    }

    /// Polygon with rounded corners (like canvas arcTo).
    private func roundPoly(_ p: [CGPoint], _ r: CGFloat) -> CGPath {
        let path = CGMutablePath()
        let n = p.count
        path.move(to: CGPoint(x: (p[n - 1].x + p[0].x) / 2, y: (p[n - 1].y + p[0].y) / 2))
        for i in 0..<n { path.addArc(tangent1End: p[i], tangent2End: p[(i + 1) % n], radius: r) }
        path.closeSubpath()
        return path
    }
}

/// Renders a still image (README screenshots, CI checks).
func renderPNG(path: String, scene: String, kind: LayoutKind, width: Int, height: Int) -> Bool {
    let s = Settings()
    let keys = makeKeys(kind)
    var vis = [KeyVis](repeating: KeyVis(), count: keys.count)
    let line = TextLine()
    let now = ProcessInfo.processInfo.systemUptime
    func light(_ codes: [UInt16], keyword: Bool) {
        for c in codes {
            guard let i = keys.firstIndex(where: { $0.code == c }) else { continue }
            if keyword { vis[i].kwAt = now + 3600 } else { vis[i].held = true }
        }
    }
    switch scene {
    case "typing":
        line.push("hello world", stay: 3600, now: now)
        light([0x02], keyword: false)                                   // D
    case "keyword":
        line.push("claude", stay: 3600, now: now)
        line.markKeyword(6)
        light([0x08, 0x25, 0x00, 0x20, 0x02, 0x0E], keyword: true)      // C L A U D E
    default: break
    }
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height,
                                     bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                     colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
          let ctx = NSGraphicsContext(bitmapImageRep: rep) else { return false }
    let cg = ctx.cgContext
    cg.translateBy(x: 0, y: CGFloat(height))
    cg.scaleBy(x: 1, y: -1)
    let flipped = NSGraphicsContext(cgContext: cg, flipped: true)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = flipped
    let full = CGRect(x: 0, y: 0, width: width, height: height)
    _ = Painter().draw(cg, s: s, keys: keys, vis: vis, line: line, full: full, area: full, now: now)
    NSGraphicsContext.restoreGraphicsState()
    guard let png = rep.representation(using: .png, properties: [:]) else { return false }
    return (try? png.write(to: URL(fileURLWithPath: path))) != nil
}
