//! The line of typed text above the keyboard. Every letter stays for a moment,
//! fades out, then its width closes so the rest re-centres smoothly - the same
//! timing as the CSS animation of the Wallpaper Engine version:
//!   0%..70%  opacity 1 -> 0 (ease-in)    70%..100% width 1 -> 0 (ease-in)

use std::time::Instant;

pub const FADE_TIME: f32 = 0.55; // seconds
const CLEAR_TIME: f32 = 0.3; // Enter / Esc: everything goes quickly
/// Most letters kept on screen (the same limit as the keyword matcher).
const MAX_LETTERS: usize = 80;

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
    /// `held` keeps the whole line solid while the user is still typing.
    pub fn state(&self, now: Instant, held: bool) -> Option<(f32, f32)> {
        if held { return Some((1.0, 1.0)); }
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
    /// While held, nothing fades or disappears: the user is still typing.
    pub held: bool,
}

impl Line {
    pub fn push(&mut self, s: &str, stay: f32) {
        let now = Instant::now();
        for ch in s.chars() {
            self.letters.push(Letter { ch, born: now, delay: stay, dur: FADE_TIME, keyword: false });
        }
        // a long paragraph typed without a pause would otherwise shrink the
        // text more and more (the renderer fits the whole line on screen)
        if self.letters.len() > MAX_LETTERS { self.letters.drain(..self.letters.len() - MAX_LETTERS); }
    }
    pub fn hold(&mut self) { self.held = true; }
    /// Starts the normal fade after the typing session ends.
    pub fn release(&mut self, stay: f32) {
        if !self.held { return; }
        self.held = false;
        let now = Instant::now();
        for l in &mut self.letters { l.born = now; l.delay = stay; l.dur = FADE_TIME; }
    }
    /// Throws away old fading letters when a fresh typing session starts.
    pub fn discard(&mut self) {
        self.letters.clear();
        self.held = false;
    }
    pub fn backspace(&mut self) { self.letters.pop(); }
    pub fn clear(&mut self) {
        self.held = false;
        let now = Instant::now();
        for l in &mut self.letters { l.born = now; l.delay = 0.0; l.dur = CLEAR_TIME; l.keyword = false; }
    }
    /// Colours the last `n` letters (a recognised keyword).
    pub fn mark_keyword(&mut self, n: usize) {
        let len = self.letters.len();
        for l in &mut self.letters[len.saturating_sub(n)..] { l.keyword = true; }
    }
    /// Drops finished letters; true while something is still animating.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.held { return false; }
        self.letters.retain(|l| l.state(now, false).is_some());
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

    #[test]
    fn held_line_stays_while_typing() {
        let mut line = Line::default();
        line.push("long app name", 0.01);
        line.hold();
        let later = Instant::now() + std::time::Duration::from_secs(100);
        assert!(!line.tick(later));
        assert_eq!(line.letters.len(), 13);
        assert_eq!(line.letters[0].state(later, true), Some((1.0, 1.0)));

        line.push(&"x".repeat(200), 0.01);
        assert_eq!(line.letters.len(), MAX_LETTERS);

        line.release(0.01);
        assert!(!line.tick(later + std::time::Duration::from_secs(2)));
        assert!(line.letters.is_empty());
    }
}
