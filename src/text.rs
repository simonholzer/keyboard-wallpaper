//! The line of typed text above the keyboard. Every letter stays for a moment,
//! fades out, then its width closes so the rest re-centres smoothly - the same
//! timing as the CSS animation of the Wallpaper Engine version:
//!   0%..70%  opacity 1 -> 0 (ease-in)    70%..100% width 1 -> 0 (ease-in)

use std::time::Instant;

pub const FADE_TIME: f32 = 0.55; // seconds
const CLEAR_TIME: f32 = 0.3; // Enter / Esc: everything goes quickly

#[derive(Clone, Debug)]
pub struct Letter {
    pub ch: char,
    pub born: Instant,
    pub delay: f32,
    pub dur: f32,
    pub keyword: bool,
}

impl Letter {
    /// (opacity, width factor), or None once it is gone.
    pub fn state(&self, now: Instant) -> Option<(f32, f32)> {
        let t = (now.duration_since(self.born).as_secs_f32() - self.delay) / self.dur;
        if t <= 0.0 { return Some((1.0, 1.0)); }
        if t >= 1.0 { return None; }
        if t < 0.7 {
            Some((1.0 - ease_in(t / 0.7), 1.0))
        } else {
            Some((0.0, 1.0 - ease_in((t - 0.7) / 0.3)))
        }
    }
}

#[derive(Default)]
pub struct Line {
    pub letters: Vec<Letter>,
}

impl Line {
    pub fn push(&mut self, s: &str, stay: f32) {
        let now = Instant::now();
        for ch in s.chars() {
            self.letters.push(Letter { ch, born: now, delay: stay, dur: FADE_TIME, keyword: false });
        }
    }
    pub fn backspace(&mut self) { self.letters.pop(); }
    pub fn clear(&mut self) {
        for l in &mut self.letters { l.delay = 0.0; l.dur = CLEAR_TIME; }
    }
    /// Colours the last `n` letters (a recognised keyword).
    pub fn mark_keyword(&mut self, n: usize) {
        let len = self.letters.len();
        for l in &mut self.letters[len.saturating_sub(n)..] { l.keyword = true; }
    }
    /// Drops finished letters; true while something is still animating.
    pub fn tick(&mut self, now: Instant) -> bool {
        self.letters.retain(|l| l.state(now).is_some());
        !self.letters.is_empty()
    }
}

/// CSS "ease-in" = cubic-bezier(0.42, 0, 1, 1)
pub fn ease_in(x: f32) -> f32 {
    bezier(0.42, 0.0, 1.0, 1.0, x.clamp(0.0, 1.0))
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let sample_x = |t: f32| ((ax * t + bx) * t + cx) * t;
    let slope_x = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
    // Newton, then bisection as a fallback
    let mut t = x;
    for _ in 0..8 {
        let err = sample_x(t) - x;
        if err.abs() < 1e-5 { break; }
        let d = slope_x(t);
        if d.abs() < 1e-6 { break; }
        t -= err / d;
    }
    if !(0.0..=1.0).contains(&t) || (sample_x(t) - x).abs() > 1e-3 {
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        t = x;
        for _ in 0..30 {
            let v = sample_x(t);
            if (v - x).abs() < 1e-5 { break; }
            if v < x { lo = t } else { hi = t }
            t = (lo + hi) / 2.0;
        }
    }
    ((ay * t + by) * t + cy) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ease_in_shape() {
        assert!(ease_in(0.0).abs() < 1e-4);
        assert!((ease_in(1.0) - 1.0).abs() < 1e-4);
        // known value of cubic-bezier(.42,0,1,1) at x=0.5
        assert!((ease_in(0.5) - 0.3153).abs() < 0.01, "{}", ease_in(0.5));
    }
}
