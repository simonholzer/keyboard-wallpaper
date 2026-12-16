//! Drawing with Direct2D / DirectWrite. Same proportions and timings as the
//! Wallpaper Engine version (index.html), so both look the same.

use crate::config::{self, Color, Settings};
use crate::layout::{Key, BOARD_H, BOARD_W};
use crate::text::Line;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Instant, UNIX_EPOCH};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::Vector2;

pub const KW_TIME: f32 = 1.1; // seconds the keyword colour stays on the keys

#[derive(Clone, Copy, Default)]
pub struct KeyVis {
    pub held: bool,
    pub last_up: Option<Instant>,
    pub kw_at: Option<Instant>,
}

#[derive(Clone, Copy)]
pub struct Area { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

pub struct Renderer {
    pub d2d: ID2D1Factory1,
    dw: IDWriteFactory,
    format: Option<(String, f32, IDWriteTextFormat)>,
    custom: Option<(String, IDWriteFontCollection, String)>,
    glyphs: HashMap<char, (IDWriteTextLayout, f32)>,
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

unsafe fn localized_family_name(names: &IDWriteLocalizedStrings) -> Option<String> {
    if names.GetCount() == 0 { return None; }
    let mut index = 0u32;
    let mut exists = windows::core::BOOL(0);
    let _ = names.FindLocaleName(windows::core::w!("en-us"), &mut index, &mut exists);
    if !exists.as_bool() {
        let mut idx = 0u32;
        let mut ex = windows::core::BOOL(0);
        let _ = names.FindLocaleName(windows::core::w!("en"), &mut idx, &mut ex);
        index = if ex.as_bool() { idx } else { 0 };
    }
    let len = names.GetStringLength(index).ok()? as usize;
    let mut buf = vec![0u16; len + 1];
    names.GetString(index, &mut buf).ok()?;
    Some(String::from_utf16_lossy(&buf[..len]))
}

impl Renderer {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            Ok(Renderer {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                format: None,
                custom: None,
                glyphs: HashMap::new(),
            })
        }
    }

    fn font_exists(&self, name: &str) -> bool {
        unsafe {
            let mut coll = None;
            if self.dw.GetSystemFontCollection(&mut coll, false).is_err() { return false; }
            let Some(coll) = coll else { return false };
            let (mut idx, mut exists) = (0u32, windows::core::BOOL(0));
            coll.FindFamilyName(&HSTRING::from(name), &mut idx, &mut exists).is_ok() && exists.as_bool()
        }
    }

    /// Loads a font file into a private DirectWrite collection and returns the
    /// collection plus its family name. The collection stays cached so the
    /// text format can keep using it.
    fn custom_collection(&mut self, path: &Path) -> Option<(IDWriteFontCollection, String)> {
        let key = file_font_key(path);
        if let Some((k, coll, name)) = &self.custom {
            if k == &key { return Some((coll.clone(), name.clone())); }
        }
        unsafe {
            let factory5: IDWriteFactory5 = self.dw.cast().ok()?;
            let file = self.dw.CreateFontFileReference(
                &HSTRING::from(path.as_os_str().to_string_lossy().as_ref()), None).ok()?;
            let builder = factory5.CreateFontSetBuilder().ok()?;
            builder.AddFontFile(&file).ok()?;
            let set = builder.CreateFontSet().ok()?;
            let factory3: IDWriteFactory3 = self.dw.cast().ok()?;
            let coll: IDWriteFontCollection = factory3.CreateFontCollectionFromFontSet(&set).ok()?.into();
            if coll.GetFontFamilyCount() == 0 { return None; }
            let family = coll.GetFontFamily(0).ok()?;
            let names = family.GetFamilyNames().ok()?;
            let name = localized_family_name(&names)?;
            self.custom = Some((key, coll.clone(), name.clone()));
            Some((coll, name))
        }
    }

    fn text_format(&mut self, family: &str, size: f32) -> Option<IDWriteTextFormat> {
        let key = font_key(family);
        if let Some((f, s, fmt)) = &self.format {
            if f == &key && (*s - size).abs() < 0.01 { return Some(fmt.clone()); }
        }
        let mut collection = None;
        let mut custom_name = None;
        if let Some(path) = config::font_path(family) {
            if let Some((coll, name)) = self.custom_collection(&path) {
                collection = Some(coll);
                custom_name = Some(name);
            }
        }
        // "OCR A Extended" is "OCR A" + style "Extended" for DirectWrite: try the
        // full name first, then drop words from the end, then a safe fallback
        let name = custom_name.unwrap_or_else(|| {
            let words: Vec<&str> = family.split_whitespace().collect();
            (1..=words.len()).rev()
                .map(|n| words[..n].join(" "))
                .find(|n| self.font_exists(n))
                .unwrap_or_else(|| "Consolas".to_string())
        });
        let fmt = unsafe {
            self.dw.CreateTextFormat(&HSTRING::from(name), collection.as_ref(), DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, windows::core::w!("en-us")).ok()?
        };
        unsafe {
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        self.format = Some((key, size, fmt.clone()));
        self.glyphs.clear();
        Some(fmt)
    }

    /// Layout and advance width (incl. letter-spacing) of one character.
    fn glyph(&mut self, ch: char, fmt: &IDWriteTextFormat, line_h: f32, spacing: f32) -> Option<(IDWriteTextLayout, f32)> {
        if let Some(g) = self.glyphs.get(&ch) { return Some(g.clone()); }
        let s: Vec<u16> = ch.to_string().encode_utf16().collect();
        let layout = unsafe { self.dw.CreateTextLayout(&s, fmt, 10000.0, line_h).ok()? };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m).ok()?; }
        let g = (layout, m.widthIncludingTrailingWhitespace + spacing);
        self.glyphs.insert(ch, g.clone());
        Some(g)
    }

    /// Shrinks the font until `samples` fit into `max_w`, so a long app name
    /// stays complete and readable while the user is still typing it.
    fn fitted_format(&mut self, family: &str, base_size: f32, height: f32, max_w: f32,
                     samples: &[&[char]]) -> Option<(IDWriteTextFormat, f32)> {
        let mut size = base_size.max(1.0);
        let mut fmt = self.text_format(family, size)?;
        let widest = samples.iter().map(|chars| {
            chars.iter().map(|&ch| self.glyph(ch, &fmt, height, 0.06 * size).map_or(0.0, |g| g.1)).sum::<f32>()
        }).fold(0.0f32, f32::max);
        if widest > max_w && widest > 0.0 {
            size = (size * max_w / widest * 0.99).max(0.5);
            fmt = self.text_format(family, size)?;
        }
        Some((fmt, 0.06 * size))
    }

    /// Draws one frame. `full` is the whole target, `area` the monitor the
    /// keyboard sits on. Returns true while something is still animating.
    pub fn draw(&mut self, rt: &ID2D1RenderTarget, s: &Settings, keys: &[Key], vis: &[KeyVis],
                line: &mut Line, suggestion: Option<&str>, area: Area, now: Instant) -> bool {
        let mut busy = false;
        unsafe {
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&rgba(s.bg, 1.0)));
            let Ok(brush) = rt.CreateSolidColorBrush(&rgba(s.accent, 1.0), None) else { return false };

            // geometry - same formulas as rebuild() in index.html
            let line_h = 1.1 * s.text_size;
            let gap = 0.5;
            // two rows: the suggested app on top, the typed text below it
            let extra = if s.text_bar { 2.0 * (line_h + gap) } else { 0.0 };
            let u = (area.w * s.scale / BOARD_W).min(area.h * 0.85 / (BOARD_H + extra));
            let ox = area.x + (area.w - BOARD_W * u) / 2.0;
            let oy = area.y + area.h * s.pos_y - (BOARD_H + extra) * u / 2.0 + extra * u;
            let stroke = (0.018 * u).max(1.0);

            // outlines
            brush.SetColor(&rgba(s.outline, s.outline_alpha));
            for k in keys { self.key_shape(rt, k, u, ox, oy, &brush, stroke, false); }

            // pressed keys and keyword flash
            for (k, v) in keys.iter().zip(vis) {
                let mut a: f32 = 0.0;
                if v.held { a = 1.0; } else if let Some(up) = v.last_up {
                    let t = now.duration_since(up).as_secs_f32() * 1000.0 / s.fade_ms;
                    if t < 1.0 { a = (1.0 - t) * (1.0 - t); }
                }
                let kw = v.kw_at.map_or(0.0, |at| {
                    let t = (now.saturating_duration_since(at).as_secs_f32() / KW_TIME).max(0.0);
                    if t < 1.0 { 1.0 - t * t } else { 0.0 }
                });
                if a <= 0.0 && kw <= 0.0 { continue; }
                busy = true;
                let c = if kw > 0.0 { s.kw_color } else { s.accent };
                let a = a.max(kw);
                brush.SetColor(&rgba(c, 0.85 * a));
                self.key_shape(rt, k, u, ox, oy, &brush, stroke, true);
                brush.SetColor(&rgba(c, a));
                self.key_shape(rt, k, u, ox, oy, &brush, stroke, false);
            }

            // suggested app name (top row) and typed text (bottom row)
            busy |= line.tick(now);
            if s.text_bar && !line.letters.is_empty() {
                let suggestion = suggestion.filter(|s| !s.is_empty());
                let base_size = 0.8 * s.text_size * u;
                let max_w = BOARD_W * u * 0.95;
                let typed_top = oy - (line_h + gap) * u;
                let height = line_h * u;
                let typed_chars: Vec<char> = line.letters.iter().map(|l| l.ch).collect();
                let sugg_chars: Vec<char> = suggestion.unwrap_or("").chars().collect();
                let mut samples: Vec<&[char]> = vec![&typed_chars];
                if !sugg_chars.is_empty() { samples.push(&sugg_chars); }
                if let Some((fmt, spacing)) = self.fitted_format(&s.font, base_size, height, max_w, &samples) {
                    let parts: Vec<(char, f32, f32, bool)> = line.letters.iter().filter_map(|l| {
                        let (op, wf) = l.state(now, line.held)?;
                        Some((l.ch, op, wf, l.keyword))
                    }).collect();
                    let widths: Vec<f32> = parts.iter()
                        .map(|p| self.glyph(p.0, &fmt, height, spacing).map_or(0.0, |g| g.1) * p.2)
                        .collect();
                    let mut x = ox + (BOARD_W * u - widths.iter().sum::<f32>()) / 2.0;
                    for (p, w) in parts.iter().zip(&widths) {
                        if let Some((layout, _)) = self.glyph(p.0, &fmt, height, spacing) {
                            if p.1 > 0.0 && *w > 0.0 {
                                let (c, a) = if p.3 { (s.kw_color, 0.95) } else { (s.accent, 0.9) };
                                brush.SetColor(&rgba(c, a * p.1));
                                rt.PushAxisAlignedClip(&D2D_RECT_F { left: x, top: typed_top, right: x + w, bottom: typed_top + height },
                                                       D2D1_ANTIALIAS_MODE_ALIASED);
                                rt.DrawTextLayout(Vector2 { x, y: typed_top }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                                rt.PopAxisAlignedClip();
                            }
                        }
                        x += w;
                    }
                    // The proposed app stays above the typed text for the
                    // whole typing session, even when the name is long.
                    if !sugg_chars.is_empty() {
                        let sugg_top = typed_top - (line_h + gap) * u;
                        let sw: Vec<f32> = sugg_chars.iter()
                            .map(|&ch| self.glyph(ch, &fmt, height, spacing).map_or(0.0, |g| g.1))
                            .collect();
                        let mut x = ox + (BOARD_W * u - sw.iter().sum::<f32>()) / 2.0;
                        brush.SetColor(&rgba(s.kw_color, 0.92));
                        for (&ch, w) in sugg_chars.iter().zip(&sw) {
                            if let Some((layout, _)) = self.glyph(ch, &fmt, height, spacing) {
                                if *w > 0.0 {
                                    rt.PushAxisAlignedClip(&D2D_RECT_F { left: x, top: sugg_top, right: x + w, bottom: sugg_top + height },
                                                           D2D1_ANTIALIAS_MODE_ALIASED);
                                    rt.DrawTextLayout(Vector2 { x, y: sugg_top }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                                    rt.PopAxisAlignedClip();
                                }
                            }
                            x += w;
                        }
                    }
                }
            }
        }
        busy
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn key_shape(&self, rt: &ID2D1RenderTarget, k: &Key, u: f32, ox: f32, oy: f32,
                        brush: &ID2D1SolidColorBrush, stroke: f32, fill: bool) {
        let g = 0.06 * u;
        let r = 0.12 * u;
        let (x, y) = (ox + k.x * u + g, oy + k.y * u + g);
        let (w, h) = (k.w * u - 2.0 * g, k.h * u - 2.0 * g);
        if k.iso_enter {
            // 1.5 wide on top, 1.25 wide below
            let st = 0.25 * u;
            let mid = y + u - 2.0 * g;
            let pts = [(x, y), (x + w, y), (x + w, y + h), (x + st, y + h), (x + st, mid), (x, mid)];
            if let Some(geo) = self.round_poly(&pts, r) {
                if fill { rt.FillGeometry(&geo, brush, None); } else { rt.DrawGeometry(&geo, brush, stroke, None); }
            }
        } else {
            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: r, radiusY: r };
            if fill { rt.FillRoundedRectangle(&rr, brush); } else { rt.DrawRoundedRectangle(&rr, brush, stroke, None); }
        }
    }

    /// Polygon with rounded corners, like canvas arcTo() in roundPoly().
    fn round_poly(&self, pts: &[(f32, f32)], r: f32) -> Option<ID2D1PathGeometry> {
        unsafe {
            let geo = self.d2d.CreatePathGeometry().ok()?;
            let sink = geo.Open().ok()?;
            let n = pts.len();
            for i in 0..n {
                let p0 = pts[(i + n - 1) % n];
                let p1 = pts[i];
                let p2 = pts[(i + 1) % n];
                let d1 = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
                let d2 = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
                let rr = r.min(d1 / 2.0).min(d2 / 2.0);
                let a = Vector2 { x: p1.0 + (p0.0 - p1.0) * rr / d1, y: p1.1 + (p0.1 - p1.1) * rr / d1 };
                let b = Vector2 { x: p1.0 + (p2.0 - p1.0) * rr / d2, y: p1.1 + (p2.1 - p1.1) * rr / d2 };
                if i == 0 { sink.BeginFigure(a, D2D1_FIGURE_BEGIN_FILLED); } else { sink.AddLine(a); }
                let cross = (p1.0 - p0.0) * (p2.1 - p1.1) - (p1.1 - p0.1) * (p2.0 - p1.0);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: b,
                    size: D2D_SIZE_F { width: rr, height: rr },
                    rotationAngle: 0.0,
                    sweepDirection: if cross > 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            geo.cast().ok()
        }
    }
}

pub fn rgba(c: Color, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a }
}

/// Renders one still image to a PNG (used for the README screenshots).
pub fn render_png(path: &str, width: u32, height: u32, s: &Settings, keys: &[Key], vis: &[KeyVis],
                  line: &mut Line, suggestion: Option<&str>, now: Instant) -> windows::core::Result<()> {
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmap(width, height, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let mut r = Renderer::new()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0, dpiY: 96.0, ..Default::default()
        };
        let rt = r.d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
        rt.BeginDraw();
        let area = Area { x: 0.0, y: 0.0, w: width as f32, h: height as f32 };
        r.draw(&rt, s, keys, vis, line, suggestion, area, now);
        rt.EndDraw(None, None)?;

        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), 0x40000000 /* GENERIC_WRITE */)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut bag = None;
        enc.CreateNewFrame(&mut frame, &mut bag)?;
        let frame = frame.unwrap();
        frame.Initialize(bag.as_ref())?;
        frame.SetSize(width, height)?;
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WriteSource(&bitmap.cast::<IWICBitmapSource>()?, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
    }
    let _ = PCWSTR::null();
    Ok(())
}
