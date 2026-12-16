// The line of typed text above the keyboard. Every letter stays for a moment,
// fades out, then its width closes so the rest re-centres smoothly - the same
// timing as the Windows and Wallpaper Engine versions:
//   0%..70%  opacity 1 -> 0 (ease-in)    70%..100% width 1 -> 0 (ease-in)

import Foundation

let fadeTime = 0.55   // seconds
let clearTime = 0.3   // Return / Esc: everything goes quickly

struct Letter {
    let ch: Character
    let born: Double
    var delay: Double
    var dur: Double
    var keyword = false

    /// (opacity, width factor), or nil once it is gone.
    func state(_ now: Double) -> (Double, Double)? {
        let t = (now - born - delay) / dur
        if t <= 0 { return (1, 1) }
        if t >= 1 { return nil }
        if t < 0.7 { return (1 - easeIn(t / 0.7), 1) }
        return (0, 1 - easeIn((t - 0.7) / 0.3))
    }
}

final class TextLine {
    var letters: [Letter] = []

    func push(_ s: String, stay: Double, now: Double) {
        for ch in s { letters.append(Letter(ch: ch, born: now, delay: stay, dur: fadeTime)) }
    }
    func backspace() { if !letters.isEmpty { letters.removeLast() } }
    func clear() {
        for i in letters.indices { letters[i].delay = 0; letters[i].dur = clearTime }
    }
    /// Colours the last `n` letters (a recognised keyword).
    func markKeyword(_ n: Int) {
        for i in letters.indices.suffix(n) { letters[i].keyword = true }
    }
    /// Drops finished letters; true while something is still animating.
    func tick(_ now: Double) -> Bool {
        letters.removeAll { $0.state(now) == nil }
        return !letters.isEmpty
    }
}

/// CSS "ease-in" = cubic-bezier(0.42, 0, 1, 1)
func easeIn(_ x: Double) -> Double { bezier(0.42, 0, 1, 1, min(max(x, 0), 1)) }

private func bezier(_ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double, _ x: Double) -> Double {
    let cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx
    let cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by
    func sampleX(_ t: Double) -> Double { ((ax * t + bx) * t + cx) * t }
    func slopeX(_ t: Double) -> Double { (3 * ax * t + 2 * bx) * t + cx }
    var t = x
    for _ in 0..<8 {
        let err = sampleX(t) - x
        if abs(err) < 1e-6 { break }
        let d = slopeX(t)
        if abs(d) < 1e-7 { break }
        t -= err / d
    }
    if t < 0 || t > 1 || abs(sampleX(t) - x) > 1e-3 {
        var lo = 0.0, hi = 1.0
        t = x
        for _ in 0..<40 {
            let v = sampleX(t)
            if abs(v - x) < 1e-6 { break }
            if v < x { lo = t } else { hi = t }
            t = (lo + hi) / 2
        }
    }
    return ((ay * t + by) * t + cy) * t
}
