//! Drawing with cairo / Pango. Same proportions and timings as the Windows
//! version (render.rs), so all versions look the same.

use crate::config::{self, Color, Settings};
use crate::layout::{Key, BOARD_H, BOARD_W};
use crate::text::Line;
use gtk::cairo;
use gtk::pango;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Instant, UNIX_EPOCH};

pub const KW_TIME: f32 = 1.1; // seconds the keyword colour stays on the keys

#[derive(Clone, Copy, Default)]
pub struct KeyVis {
    pub held: bool,
    pub last_up: Option<Instant>,
    pub kw_at: Option<Instant>,
}

#[derive(Clone, Copy)]
pub struct Area { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

#[derive(Default)]
pub struct Renderer {
    family: Option<(String, String)>,         // (setting, font found)
    widths: HashMap<char, f64>,               // advance per character at `width_size`
    width_size: f64,
}

fn src(cr: &cairo::Context, c: Color, a: f64) { cr.set_source_rgba(c.r, c.g, c.b, a); }

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcConfigAppFontAddFile(config: *mut std::ffi::c_void, file: *const std::ffi::c_char) -> i32;
    fn FcFreeTypeQuery(file: *const std::ffi::c_char, id: u32, blanks: *mut std::ffi::c_void, count: *mut u32) -> *mut std::ffi::c_void;
    fn FcPatternGetString(pattern: *mut std::ffi::c_void, object: *const std::ffi::c_char, n: i32, s: *mut *mut std::ffi::c_char) -> i32;
    fn FcPatternDestroy(pattern: *mut std::ffi::c_void);
}

fn file_font_key(path: &Path) -> String {
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos()).unwrap_or(0);
    format!("file:{}:{mtime}", path.display())
}

fn font_key(setting: &str) -> String {
    config::font_path(setting).map(|p| file_font_key(&p)).unwrap_or_else(|| format!("name:{setting}"))
}

/// Loads a font file into fontconfig and returns its family name.
pub fn custom_font_family(path: &Path) -> Option<String> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    let cpath = CString::new(path.as_os_str().as_bytes()).ok()?;
    unsafe {
        let mut count = 0u32;
        let pat = FcFreeTypeQuery(cpath.as_ptr(), 0, std::ptr::null_mut(), &mut count);
        if pat.is_null() { return None; }
        let mut family_ptr: *mut std::ffi::c_char = std::ptr::null_mut();
        let res = FcPatternGetString(pat, c"family".as_ptr(), 0, &mut family_ptr);
        let family = if res == 0 && !family_ptr.is_null() {
            Some(CStr::from_ptr(family_ptr).to_string_lossy().into_owned())
        } else { None };
        FcPatternDestroy(pat);
        let family = family?;
        if FcConfigAppFontAddFile(std::ptr::null_mut(), cpath.as_ptr()) == 0 { return None; }
        Some(family)
    }
}

impl Renderer {
    /// The font to use: a font file path, the setting, then the setting without
    /// its last words ("OCR A Extended" -> "OCR A"), then common monospace fonts.
    fn family(&mut self, wanted: &str) -> String {
        let key = font_key(wanted);
        if let Some((w, f)) = &self.family { if w == &key { return f.clone(); } }
        let map = pangocairo::FontMap::default();
        let custom = config::font_path(wanted).and_then(|p| custom_font_family(&p));
        let found = if let Some(f) = custom {
            pango::prelude::FontMapExt::changed(&map);
            f
        } else {
            let have: Vec<String> = pango::prelude::FontMapExt::list_families(&map).iter()
                .map(|f| pango::prelude::FontFamilyExt::name(f).to_string()).collect();
            let exists = |n: &str| have.iter().any(|h| h.eq_ignore_ascii_case(n));
            let words: Vec<&str> = wanted.split_whitespace().collect();
            (1..=words.len()).rev().map(|n| words[..n].join(" "))
                .chain(["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono", "Ubuntu Mono"].map(String::from))
                .find(|n| exists(n))
                .unwrap_or_else(|| "Monospace".into())
        };
        self.family = Some((key, found.clone()));
        self.widths.clear();
        found
    }

    fn layout(cr: &cairo::Context, family: &str, size: f64, ch: char) -> pango::Layout {
        let l = pangocairo::functions::create_layout(cr);
        let mut fd = pango::FontDescription::new();
        fd.set_family(family);
        fd.set_absolute_size(size * pango::SCALE as f64);
        l.set_font_description(Some(&fd));
        l.set_text(&ch.to_string());
        l
    }

    fn advance(&mut self, cr: &cairo::Context, family: &str, size: f64, ch: char, spacing: f64) -> f64 {
        if (self.width_size - size).abs() > 0.01 { self.widths.clear(); self.width_size = size; }
        let w = *self.widths.entry(ch).or_insert_with(|| {
            let (_, logical) = Self::layout(cr, family, size, ch).extents();
            logical.width() as f64 / pango::SCALE as f64
        });
        w + spacing
    }

    /// Width of a row of characters, including letter spacing.
    fn row_width(&mut self, cr: &cairo::Context, family: &str, size: f64, chars: &[char]) -> f64 {
        let spacing = 0.06 * size;
        chars.iter().map(|&ch| self.advance(cr, family, size, ch, spacing)).sum()
    }

    /// Draws one frame onto `cr`; the keyboard sits in `area`. Returns true
    /// while something is still animating.
    pub fn draw(&mut self, cr: &cairo::Context, s: &Settings, keys: &[Key], vis: &[KeyVis],
                line: &mut Line, suggestion: Option<&str>, area: Area, now: Instant) -> bool {
        let mut busy = false;
        src(cr, s.bg, 1.0);
        let _ = cr.paint();

        let line_h = 1.1 * s.text_size;
        let gap = 0.5;
        // two rows: the suggested app on top, the typed text below it
        let extra = if s.text_bar { 2.0 * (line_h + gap) } else { 0.0 };
        let (bw, bh) = (BOARD_W as f64, BOARD_H as f64);
        let u = (area.w * s.scale / bw).min(area.h * 0.85 / (bh + extra));
        let ox = area.x + (area.w - bw * u) / 2.0;
        let oy = area.y + area.h * s.pos_y - (bh + extra) * u / 2.0 + extra * u;
        let stroke = (0.018 * u).max(1.0);
        cr.set_line_width(stroke);

        src(cr, s.outline, s.outline_alpha);
        for k in keys { key_path(cr, k, u, ox, oy); let _ = cr.stroke(); }

        for (k, v) in keys.iter().zip(vis) {
            let mut a: f64 = 0.0;
            if v.held { a = 1.0; } else if let Some(up) = v.last_up {
                let t = now.duration_since(up).as_secs_f64() * 1000.0 / s.fade_ms;
                if t < 1.0 { a = (1.0 - t) * (1.0 - t); }
            }
            let kw = v.kw_at.map_or(0.0, |at| {
                let t = (now.saturating_duration_since(at).as_secs_f32() / KW_TIME).max(0.0) as f64;
                if t < 1.0 { 1.0 - t * t } else { 0.0 }
            });
            if a <= 0.0 && kw <= 0.0 { continue; }
            busy = true;
            let c = if kw > 0.0 { s.kw_color } else { s.accent };
            let a = a.max(kw);
            key_path(cr, k, u, ox, oy);
            src(cr, c, 0.85 * a);
            let _ = cr.fill_preserve();
            src(cr, c, a);
            let _ = cr.stroke();
        }

        // suggested app name (top row) and typed text (bottom row)
        busy |= line.tick(now);
        if s.text_bar && !line.letters.is_empty() {
            let suggestion = suggestion.filter(|s| !s.is_empty());
            let base_size = 0.8 * s.text_size * u;
            let max_w = bw * u * 0.95;
            let typed_top = oy - (line_h + gap) * u;
            let height = line_h * u;
            let family = self.family(&s.font);
            let typed_chars: Vec<char> = line.letters.iter().map(|l| l.ch).collect();
            let sugg_chars: Vec<char> = suggestion.unwrap_or("").chars().collect();

            // Shrink both rows together until a long app name fits completely.
            let mut size = base_size;
            let widest = self.row_width(cr, &family, size, &typed_chars)
                .max(self.row_width(cr, &family, size, &sugg_chars));
            if widest > max_w && widest > 0.0 {
                size = (size * max_w / widest * 0.99).max(0.5);
            }
            let spacing = 0.06 * size;

            let parts: Vec<(char, f32, f32, bool)> = line.letters.iter()
                .filter_map(|l| { let (op, wf) = l.state(now, line.held)?; Some((l.ch, op, wf, l.keyword)) }).collect();
            let widths: Vec<f64> = parts.iter().map(|p| self.advance(cr, &family, size, p.0, spacing) * p.2 as f64).collect();
            let mut x = ox + (bw * u - widths.iter().sum::<f64>()) / 2.0;
            for (p, w) in parts.iter().zip(&widths) {
                if p.1 > 0.0 && *w > 0.0 {
                    let l = Self::layout(cr, &family, size, p.0);
                    let (_, logical) = l.extents();
                    let th = logical.height() as f64 / pango::SCALE as f64;
                    let (c, a) = if p.3 { (s.kw_color, 0.95) } else { (s.accent, 0.9) };
                    let _ = cr.save();
                    cr.rectangle(x, typed_top, *w, height);
                    cr.clip();
                    src(cr, c, a * p.1 as f64);
                    cr.move_to(x, typed_top + (height - th) / 2.0);
                    pangocairo::functions::show_layout(cr, &l);
                    let _ = cr.restore();
                }
                x += w;
            }

            // The proposed app stays above the typed text for the whole
            // typing session, even when the name is long.
            if !sugg_chars.is_empty() {
                let sugg_top = typed_top - (line_h + gap) * u;
                let sw: Vec<f64> = sugg_chars.iter().map(|&ch| self.advance(cr, &family, size, ch, spacing)).collect();
                let mut x = ox + (bw * u - sw.iter().sum::<f64>()) / 2.0;
                src(cr, s.kw_color, 0.92);
                for (&ch, w) in sugg_chars.iter().zip(&sw) {
                    if *w > 0.0 {
                        let l = Self::layout(cr, &family, size, ch);
                        let (_, logical) = l.extents();
                        let th = logical.height() as f64 / pango::SCALE as f64;
                        let _ = cr.save();
                        cr.rectangle(x, sugg_top, *w, height);
                        cr.clip();
                        cr.move_to(x, sugg_top + (height - th) / 2.0);
                        pangocairo::functions::show_layout(cr, &l);
                        let _ = cr.restore();
                    }
                    x += w;
                }
            }
        }
        busy
    }
}

fn key_path(cr: &cairo::Context, k: &Key, u: f64, ox: f64, oy: f64) {
    let g = 0.06 * u;
    let r = 0.12 * u;
    let (x, y) = (ox + k.x as f64 * u + g, oy + k.y as f64 * u + g);
    let (w, h) = (k.w as f64 * u - 2.0 * g, k.h as f64 * u - 2.0 * g);
    let pts: Vec<(f64, f64)> = if k.iso_enter {
        let st = 0.25 * u;
        let mid = y + u - 2.0 * g;
        vec![(x, y), (x + w, y), (x + w, y + h), (x + st, y + h), (x + st, mid), (x, mid)]
    } else {
        vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
    };
    round_poly(cr, &pts, r);
}

/// A polygon with right-angled, rounded corners (like canvas arcTo()).
fn round_poly(cr: &cairo::Context, pts: &[(f64, f64)], r: f64) {
    cr.new_path();
    let n = pts.len();
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let d1 = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
        let d2 = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
        let rr = r.min(d1 / 2.0).min(d2 / 2.0);
        let a = (p1.0 + (p0.0 - p1.0) * rr / d1, p1.1 + (p0.1 - p1.1) * rr / d1);
        let b = (p1.0 + (p2.0 - p1.0) * rr / d2, p1.1 + (p2.1 - p1.1) * rr / d2);
        let c = (a.0 + b.0 - p1.0, a.1 + b.1 - p1.1); // centre of the corner arc
        let (a1, a2) = ((a.1 - c.1).atan2(a.0 - c.0), (b.1 - c.1).atan2(b.0 - c.0));
        if i == 0 { cr.move_to(a.0, a.1); } else { cr.line_to(a.0, a.1); }
        let cross = (p1.0 - p0.0) * (p2.1 - p1.1) - (p1.1 - p0.1) * (p2.0 - p1.0);
        if cross > 0.0 { cr.arc(c.0, c.1, rr, a1, a2); } else { cr.arc_negative(c.0, c.1, rr, a1, a2); }
    }
    cr.close_path();
}

/// One still image as PNG (README screenshots, CI).
pub fn render_png(path: &str, width: i32, height: i32, s: &Settings, keys: &[Key], vis: &[KeyVis],
                  line: &mut Line, suggestion: Option<&str>, now: Instant) -> Result<(), String> {
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).map_err(|e| e.to_string())?;
    {
        let cr = cairo::Context::new(&surface).map_err(|e| e.to_string())?;
        let mut r = Renderer::default();
        r.draw(&cr, s, keys, vis, line, suggestion, Area { x: 0.0, y: 0.0, w: width as f64, h: height as f64 }, now);
    }
    let mut f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    surface.write_to_png(&mut f).map_err(|e| e.to_string())
}

/// The app icon: a small keyboard on a dark tile, as PNG bytes and as ARGB32
/// (network byte order) pixels for the tray.
pub fn icon(size: i32, tile: bool) -> (Vec<u8>, Vec<u8>) {
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).unwrap();
    {
        let cr = cairo::Context::new(&surface).unwrap();
        let s = size as f64 / 32.0;
        cr.scale(s, s);
        if tile {
            round_poly(&cr, &[(1.0, 1.0), (31.0, 1.0), (31.0, 31.0), (1.0, 31.0)], 5.0);
            cr.set_source_rgb(0.11, 0.11, 0.13);
            let _ = cr.fill();
        }
        cr.set_source_rgb(0.93, 0.93, 0.95);
        cr.set_line_width(1.6);
        round_poly(&cr, &[(3.0, 9.0), (29.0, 9.0), (29.0, 24.0), (3.0, 24.0)], 2.0);
        let _ = cr.stroke();
        for row in [12.0, 16.0] { for col in 0..6 { cr.rectangle(6.0 + col as f64 * 4.0, row, 2.0, 2.0); } }
        cr.rectangle(9.0, 20.0, 14.0, 2.0);
        let _ = cr.fill();
    }
    let mut png = Vec::new();
    let _ = surface.write_to_png(&mut png);
    let stride = surface.stride() as usize;
    let data = surface.take_data().map(|d| d.to_vec()).unwrap_or_default();
    let mut argb = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size as usize {
        for x in 0..size as usize {
            let i = y * stride + x * 4; // cairo: native-endian 0xAARRGGBB (little endian: B G R A)
            let (b, g, r, a) = (data[i], data[i + 1], data[i + 2], data[i + 3]);
            argb.extend_from_slice(&[a, r, g, b]);
        }
    }
    (png, argb)
}
