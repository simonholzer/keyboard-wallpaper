//! Physical key positions of the main block of a keyboard (number row to the
//! space bar, ending at Enter - no F-keys, no navigation block, no numpad).
//! Units: 1.0 = one normal key. Keys are identified by their scan code
//! (+0xE000 for "extended" keys), so the drawing follows the physical key
//! no matter which language the keyboard is set to.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Iso,  // European: tall Enter, extra key next to left Shift
    Ansi, // US: wide Enter, wide left Shift, backslash above Enter
}

#[derive(Clone, Debug)]
pub struct Key {
    pub sc: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub iso_enter: bool,
}

pub const BOARD_W: f32 = 15.0;
pub const BOARD_H: f32 = 5.0;

fn k(sc: u32, x: f32, y: f32, w: f32) -> Key {
    Key { sc, x, y, w, h: 1.0, iso_enter: false }
}

fn row(out: &mut Vec<Key>, codes: &[u32], x0: f32, y: f32) {
    for (i, &sc) in codes.iter().enumerate() {
        out.push(k(sc, x0 + i as f32, y, 1.0));
    }
}

pub fn keys(kind: Kind) -> Vec<Key> {
    let mut v = Vec::with_capacity(64);
    // row 0: ^/` 1 2 3 4 5 6 7 8 9 0 ß/- ´/= Backspace
    row(&mut v, &[0x29, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D], 0.0, 0.0);
    v.push(k(0x0E, 13.0, 0.0, 2.0));
    // row 1: Tab Q..]
    v.push(k(0x0F, 0.0, 1.0, 1.5));
    row(&mut v, &[0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B], 1.5, 1.0);
    // row 2: Caps A..'
    v.push(k(0x3A, 0.0, 2.0, 1.75));
    row(&mut v, &[0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28], 1.75, 2.0);
    match kind {
        Kind::Iso => {
            v.push(Key { sc: 0x1C, x: 13.5, y: 1.0, w: 1.5, h: 2.0, iso_enter: true });
            v.push(k(0x2B, 12.75, 2.0, 1.0)); // # (next to Enter)
            v.push(k(0x2A, 0.0, 3.0, 1.25)); // left Shift
            v.push(k(0x56, 1.25, 3.0, 1.0)); // < >
            row(&mut v, &[0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35], 2.25, 3.0);
        }
        Kind::Ansi => {
            v.push(k(0x2B, 13.5, 1.0, 1.5)); // backslash
            v.push(k(0x1C, 12.75, 2.0, 2.25)); // Enter
            v.push(k(0x2A, 0.0, 3.0, 2.25)); // left Shift
            row(&mut v, &[0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35], 2.25, 3.0);
        }
    }
    v.push(k(0x36, 12.25, 3.0, 2.75)); // right Shift
    // row 4: Ctrl Win Alt Space AltGr Win Menu Ctrl
    v.push(k(0x1D, 0.0, 4.0, 1.25));
    v.push(k(0xE05B, 1.25, 4.0, 1.25));
    v.push(k(0x38, 2.5, 4.0, 1.25));
    v.push(k(0x39, 3.75, 4.0, 6.25));
    v.push(k(0xE038, 10.0, 4.0, 1.25));
    v.push(k(0xE05C, 11.25, 4.0, 1.25));
    v.push(k(0xE05D, 12.5, 4.0, 1.25));
    v.push(k(0xE01D, 13.75, 4.0, 1.25));
    v
}

/// "auto": US English keyboard layout -> ANSI drawing, everything else -> ISO.
#[cfg(windows)]
pub fn detect() -> Kind {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    let hkl = unsafe { GetKeyboardLayout(0) };
    let lang = (hkl.0 as usize & 0xFFFF) as u16;
    if lang == 0x0409 { Kind::Ansi } else { Kind::Iso }
}
