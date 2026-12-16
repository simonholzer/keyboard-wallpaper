// The keyboard: main block of a Mac keyboard (no function row), 15 x 5 units.
// Keys are identified by macOS virtual key codes (kVK_*), which are bound to the
// physical position, not to the printed letter.

import CoreGraphics
import Carbon.HIToolbox

let boardW: CGFloat = 15
let boardH: CGFloat = 5

struct Key {
    let code: UInt16
    let x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat
    var isoEnter = false
}

enum LayoutKind { case iso, ansi }

/// ISO (European, tall Enter) or ANSI (US) from the connected keyboard.
func detectLayout() -> LayoutKind {
    KBGetLayoutType(Int16(LMGetKbdType())) == PhysicalKeyboardLayoutType(kKeyboardISO) ? .iso : .ansi
}

func makeKeys(_ kind: LayoutKind) -> [Key] {
    var keys: [Key] = []
    func row(_ y: CGFloat, _ items: [(UInt16, CGFloat)]) {
        var x: CGFloat = 0
        for (code, w) in items {
            keys.append(Key(code: code, x: x, y: y, w: w, h: 1))
            x += w
        }
    }
    func ones(_ codes: [UInt16]) -> [(UInt16, CGFloat)] { codes.map { ($0, 1) } }

    // 1 2 3 4 5 6 7 8 9 0 - =
    let digits: [UInt16] = [0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19, 0x1D, 0x1B, 0x18]
    // Q W E R T Y U I O P [ ]
    let top: [UInt16] = [0x0C, 0x0D, 0x0E, 0x0F, 0x11, 0x10, 0x20, 0x22, 0x1F, 0x23, 0x21, 0x1E]
    // A S D F G H J K L ; '
    let home: [UInt16] = [0x00, 0x01, 0x02, 0x03, 0x05, 0x04, 0x26, 0x28, 0x25, 0x29, 0x27]
    // Z X C V B N M , . /
    let bottom: [UInt16] = [0x06, 0x07, 0x08, 0x09, 0x0B, 0x2D, 0x2E, 0x2B, 0x2F, 0x2C]

    // on ISO keyboards the key left of 1 is "section" (0x0A) and the extra key
    // next to left Shift reports 0x32; on ANSI 0x32 is the key left of 1
    row(0, [(kind == .iso ? 0x0A : 0x32, 1)] + ones(digits) + [(0x33, 2)])        // delete
    if kind == .iso {
        row(1, [(0x30, 1.5)] + ones(top))                                          // tab
        keys.append(Key(code: 0x24, x: 13.5, y: 1, w: 1.5, h: 2, isoEnter: true))  // return
        row(2, [(0x39, 1.75)] + ones(home + [0x2A]))                               // caps lock, #
        row(3, [(0x38, 1.25), (0x32, 1)] + ones(bottom) + [(0x3C, 2.75)])          // shifts
    } else {
        row(1, [(0x30, 1.5)] + ones(top) + [(0x2A, 1.5)])                          // tab, backslash
        row(2, [(0x39, 1.75)] + ones(home) + [(0x24, 2.25)])                       // caps lock, return
        row(3, [(0x38, 2.25)] + ones(bottom) + [(0x3C, 2.75)])                     // shifts
    }
    // fn control option command [space] command option, then the arrow keys
    row(4, [(0x3F, 1), (0x3B, 1), (0x3A, 1), (0x37, 1.25), (0x31, 5.5), (0x36, 1.25), (0x3D, 1)])
    keys.append(Key(code: 0x7B, x: 12, y: 4, w: 1, h: 1))     // left
    keys.append(Key(code: 0x7E, x: 13, y: 4, w: 1, h: 0.5))   // up
    keys.append(Key(code: 0x7D, x: 13, y: 4.5, w: 1, h: 0.5)) // down
    keys.append(Key(code: 0x7C, x: 14, y: 4, w: 1, h: 1))     // right
    return keys
}

/// Modifier keys type nothing.
let modifierCodes: Set<UInt16> = [0x37, 0x36, 0x38, 0x3C, 0x3A, 0x3D, 0x3B, 0x3E, 0x39, 0x3F]
