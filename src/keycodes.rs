//! Key code tables: USB HID keyboard usages, consumer usages, and the
//! vendor-specific code lists for mouse / keypad-function / system keys.

/// Modifier bits (C1 of a 0x20 entry).
pub const MOD_LCTRL: u8 = 0x01;
pub const MOD_LSHIFT: u8 = 0x02;
pub const MOD_LALT: u8 = 0x04;
pub const MOD_LWIN: u8 = 0x08;
pub const MOD_RCTRL: u8 = 0x10;
pub const MOD_RSHIFT: u8 = 0x20;
pub const MOD_RALT: u8 = 0x40;
pub const MOD_RWIN: u8 = 0x80;

pub const MODIFIERS: &[(u8, &str)] = &[
    (MOD_LCTRL, "LCtrl"),
    (MOD_LSHIFT, "LShift"),
    (MOD_LALT, "LAlt"),
    (MOD_LWIN, "LWin"),
    (MOD_RCTRL, "RCtrl"),
    (MOD_RSHIFT, "RShift"),
    (MOD_RALT, "RAlt"),
    (MOD_RWIN, "RWin"),
];

pub fn modifiers_name(mask: u8) -> String {
    MODIFIERS.iter().filter(|(m, _)| mask & m != 0).map(|(_, n)| *n).collect::<Vec<_>>().join("+")
}

/// USB HID Usage Table, Keyboard/Keypad page (0x07).
pub const HID_KEYS: &[(u8, &str)] = &[
    (0x04, "A"),
    (0x05, "B"),
    (0x06, "C"),
    (0x07, "D"),
    (0x08, "E"),
    (0x09, "F"),
    (0x0A, "G"),
    (0x0B, "H"),
    (0x0C, "I"),
    (0x0D, "J"),
    (0x0E, "K"),
    (0x0F, "L"),
    (0x10, "M"),
    (0x11, "N"),
    (0x12, "O"),
    (0x13, "P"),
    (0x14, "Q"),
    (0x15, "R"),
    (0x16, "S"),
    (0x17, "T"),
    (0x18, "U"),
    (0x19, "V"),
    (0x1A, "W"),
    (0x1B, "X"),
    (0x1C, "Y"),
    (0x1D, "Z"),
    (0x1E, "1"),
    (0x1F, "2"),
    (0x20, "3"),
    (0x21, "4"),
    (0x22, "5"),
    (0x23, "6"),
    (0x24, "7"),
    (0x25, "8"),
    (0x26, "9"),
    (0x27, "0"),
    (0x28, "Enter"),
    (0x29, "Esc"),
    (0x2A, "Backspace"),
    (0x2B, "Tab"),
    (0x2C, "Space"),
    (0x2D, "-"),
    (0x2E, "="),
    (0x2F, "["),
    (0x30, "]"),
    (0x31, "\\"),
    (0x32, "#~ (ISO)"),
    (0x33, ";"),
    (0x34, "'"),
    (0x35, "`"),
    (0x36, ","),
    (0x37, "."),
    (0x38, "/"),
    (0x39, "CapsLock"),
    (0x3A, "F1"),
    (0x3B, "F2"),
    (0x3C, "F3"),
    (0x3D, "F4"),
    (0x3E, "F5"),
    (0x3F, "F6"),
    (0x40, "F7"),
    (0x41, "F8"),
    (0x42, "F9"),
    (0x43, "F10"),
    (0x44, "F11"),
    (0x45, "F12"),
    (0x46, "PrintScreen"),
    (0x47, "ScrollLock"),
    (0x48, "Pause"),
    (0x49, "Insert"),
    (0x4A, "Home"),
    (0x4B, "PageUp"),
    (0x4C, "Delete"),
    (0x4D, "End"),
    (0x4E, "PageDown"),
    (0x4F, "Right"),
    (0x50, "Left"),
    (0x51, "Down"),
    (0x52, "Up"),
    (0x53, "NumLock"),
    (0x54, "Num /"),
    (0x55, "Num *"),
    (0x56, "Num -"),
    (0x57, "Num +"),
    (0x58, "Num Enter"),
    (0x59, "Num 1"),
    (0x5A, "Num 2"),
    (0x5B, "Num 3"),
    (0x5C, "Num 4"),
    (0x5D, "Num 5"),
    (0x5E, "Num 6"),
    (0x5F, "Num 7"),
    (0x60, "Num 8"),
    (0x61, "Num 9"),
    (0x62, "Num 0"),
    (0x63, "Num ."),
    (0x64, "\\| (ISO)"),
    (0x65, "Menu"),
    (0x68, "F13"),
    (0x69, "F14"),
    (0x6A, "F15"),
    (0x6B, "F16"),
    (0x6C, "F17"),
    (0x6D, "F18"),
    (0x6E, "F19"),
    (0x6F, "F20"),
    (0x70, "F21"),
    (0x71, "F22"),
    (0x72, "F23"),
    (0x73, "F24"),
    (0x87, "Intl Ro"),
    (0x88, "Kana"),
    (0x89, "Yen"),
    (0xE0, "LCtrl"),
    (0xE1, "LShift"),
    (0xE2, "LAlt"),
    (0xE3, "LWin"),
    (0xE4, "RCtrl"),
    (0xE5, "RShift"),
    (0xE6, "RAlt"),
    (0xE7, "RWin"),
];

pub fn key_name(usage: u8) -> String {
    HID_KEYS
        .iter()
        .find(|(u, _)| *u == usage)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Key 0x{usage:02X}"))
}

/// Visual keyboard for the "Basic" tab: rows of (label, usage, width in key units).
/// width 0.0 = spacer.
pub const BASIC_ROWS: &[&[(&str, u8, f32)]] = &[
    &[
        ("Esc", 0x29, 1.0),
        ("", 0, 0.5),
        ("F1", 0x3A, 1.0),
        ("F2", 0x3B, 1.0),
        ("F3", 0x3C, 1.0),
        ("F4", 0x3D, 1.0),
        ("", 0, 0.3),
        ("F5", 0x3E, 1.0),
        ("F6", 0x3F, 1.0),
        ("F7", 0x40, 1.0),
        ("F8", 0x41, 1.0),
        ("", 0, 0.3),
        ("F9", 0x42, 1.0),
        ("F10", 0x43, 1.0),
        ("F11", 0x44, 1.0),
        ("F12", 0x45, 1.0),
        ("", 0, 0.3),
        ("PrtSc", 0x46, 1.0),
        ("ScrLk", 0x47, 1.0),
        ("Pause", 0x48, 1.0),
    ],
    &[
        ("`", 0x35, 1.0),
        ("1", 0x1E, 1.0),
        ("2", 0x1F, 1.0),
        ("3", 0x20, 1.0),
        ("4", 0x21, 1.0),
        ("5", 0x22, 1.0),
        ("6", 0x23, 1.0),
        ("7", 0x24, 1.0),
        ("8", 0x25, 1.0),
        ("9", 0x26, 1.0),
        ("0", 0x27, 1.0),
        ("-", 0x2D, 1.0),
        ("=", 0x2E, 1.0),
        ("Bksp", 0x2A, 2.0),
        ("", 0, 0.3),
        ("Ins", 0x49, 1.0),
        ("Home", 0x4A, 1.0),
        ("PgUp", 0x4B, 1.0),
        ("", 0, 0.3),
        ("NumLk", 0x53, 1.0),
        ("/", 0x54, 1.0),
        ("*", 0x55, 1.0),
        ("-", 0x56, 1.0),
    ],
    &[
        ("Tab", 0x2B, 1.5),
        ("Q", 0x14, 1.0),
        ("W", 0x1A, 1.0),
        ("E", 0x08, 1.0),
        ("R", 0x15, 1.0),
        ("T", 0x17, 1.0),
        ("Y", 0x1C, 1.0),
        ("U", 0x18, 1.0),
        ("I", 0x0C, 1.0),
        ("O", 0x12, 1.0),
        ("P", 0x13, 1.0),
        ("[", 0x2F, 1.0),
        ("]", 0x30, 1.0),
        ("\\", 0x31, 1.5),
        ("", 0, 0.3),
        ("Del", 0x4C, 1.0),
        ("End", 0x4D, 1.0),
        ("PgDn", 0x4E, 1.0),
        ("", 0, 0.3),
        ("N7", 0x5F, 1.0),
        ("N8", 0x60, 1.0),
        ("N9", 0x61, 1.0),
        ("N+", 0x57, 1.0),
    ],
    &[
        ("Caps", 0x39, 1.75),
        ("A", 0x04, 1.0),
        ("S", 0x16, 1.0),
        ("D", 0x07, 1.0),
        ("F", 0x09, 1.0),
        ("G", 0x0A, 1.0),
        ("H", 0x0B, 1.0),
        ("J", 0x0D, 1.0),
        ("K", 0x0E, 1.0),
        ("L", 0x0F, 1.0),
        (";", 0x33, 1.0),
        ("'", 0x34, 1.0),
        ("Enter", 0x28, 2.25),
        ("", 0, 3.6),
        ("N4", 0x5C, 1.0),
        ("N5", 0x5D, 1.0),
        ("N6", 0x5E, 1.0),
        ("NEnt", 0x58, 1.0),
    ],
    &[
        ("LShift", 0xE1, 2.25),
        ("Z", 0x1D, 1.0),
        ("X", 0x1B, 1.0),
        ("C", 0x06, 1.0),
        ("V", 0x19, 1.0),
        ("B", 0x05, 1.0),
        ("N", 0x11, 1.0),
        ("M", 0x10, 1.0),
        (",", 0x36, 1.0),
        (".", 0x37, 1.0),
        ("/", 0x38, 1.0),
        ("RShift", 0xE5, 2.75),
        ("", 0, 1.3),
        ("Up", 0x52, 1.0),
        ("", 0, 1.3),
        ("N1", 0x59, 1.0),
        ("N2", 0x5A, 1.0),
        ("N3", 0x5B, 1.0),
        ("N.", 0x63, 1.0),
    ],
    &[
        ("LCtrl", 0xE0, 1.25),
        ("LWin", 0xE3, 1.25),
        ("LAlt", 0xE2, 1.25),
        ("Space", 0x2C, 6.25),
        ("RAlt", 0xE6, 1.25),
        ("RWin", 0xE7, 1.25),
        ("Menu", 0x65, 1.25),
        ("RCtrl", 0xE4, 1.25),
        ("", 0, 0.3),
        ("Left", 0x50, 1.0),
        ("Down", 0x51, 1.0),
        ("Right", 0x4F, 1.0),
        ("", 0, 0.3),
        ("N0", 0x62, 2.0),
        ("ISO\\", 0x64, 1.0),
    ],
];

/// Consumer-page usages offered on the "Media" tab (vendor catalog, type 0x30).
pub const MEDIA_KEYS: &[(&str, u16)] = &[
    ("Vol+", 0x00E9),
    ("Vol-", 0x00EA),
    ("Mute", 0x00E2),
    ("Play/Pause", 0x00CD),
    ("Stop", 0x00B7),
    ("Prev Track", 0x00B6),
    ("Next Track", 0x00B5),
    ("Multimedia", 0x0183),
    ("Home", 0x0223),
    ("Web-Refresh", 0x0227),
    ("Web-Stop", 0x0226),
    ("Web-Forward", 0x0225),
    ("Web-Backward", 0x0224),
    ("Web-Favorites", 0x022A),
    ("Web-Search", 0x0221),
    ("Calculator", 0x0192),
    ("MyPC", 0x0194),
    ("Mail", 0x018A),
    ("Brightness-", 0x0070),
    ("Brightness+", 0x006F),
];

pub fn media_name(usage: u16) -> String {
    MEDIA_KEYS
        .iter()
        .find(|(_, u)| *u == usage)
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| format!("Consumer 0x{usage:04X}"))
}

/// Mouse buttons (C1 of a 0x10 entry). Forward/Backward follow the vendor key palette.
pub const MOUSE_LEFT: u8 = 0x01;
pub const MOUSE_RIGHT: u8 = 0x02;
pub const MOUSE_MIDDLE: u8 = 0x04;
pub const MOUSE_BACKWARD: u8 = 0x08;
pub const MOUSE_FORWARD: u8 = 0x10;

/// "Mouse" tab entries: (label, buttons, wheel).
pub const MOUSE_ACTIONS: &[(&str, u8, i8)] = &[
    ("LButton", MOUSE_LEFT, 0),
    ("MButton", MOUSE_MIDDLE, 0),
    ("RButton", MOUSE_RIGHT, 0),
    ("Forward", MOUSE_FORWARD, 0),
    ("Backward", MOUSE_BACKWARD, 0),
    ("Uwheel", 0, 1),
    ("Dwheel", 0, -1),
];

/// "Custom" tab: keypad functions (type 0x1F, C1 = id). Only ids meaningful on a wired pad.
pub const KEYPAD_FUNCTIONS: &[(&str, u8)] = &[
    ("Light switch", 0),
    ("Switch lighting effect", 3),
    ("Speed+", 5),
    ("Speed-", 6),
    ("Color switching", 4),
    ("Brightness+", 1),
    ("Brightness-", 2),
    ("ProfileSwitch", 19),
    ("Light direction", 20),
    ("KB Lock", 25),
];

pub fn keypad_function_name(id: u8) -> String {
    KEYPAD_FUNCTIONS
        .iter()
        .find(|(_, i)| *i == id)
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| format!("Keypad function {id}"))
}

/// "Shortcut" tab system keys (type 0x40, C1 = code).
pub const SYSTEM_KEYS: &[(&str, u8)] = &[("Power", 1), ("Sleep", 2), ("Wakeup", 4)];

pub fn system_name(code: u8) -> String {
    SYSTEM_KEYS.iter().find(|(_, c)| *c == code).map(|(n, _)| n.to_string()).unwrap_or_else(|| format!("System {code}"))
}

/// "Shortcut" tab ready-made combos: (label, modifiers, usage).
pub const SHORTCUTS: &[(&str, u8, u8)] = &[
    ("CTRL_A", MOD_LCTRL, 0x04),
    ("CTRL_C", MOD_LCTRL, 0x06),
    ("CTRL_V", MOD_LCTRL, 0x19),
    ("CTRL_S", MOD_LCTRL, 0x16),
    ("CTRL_G", MOD_LCTRL, 0x0A),
    ("CTRL_Z", MOD_LCTRL, 0x1D),
    ("F13", 0, 0x68),
    ("F14", 0, 0x69),
    ("F15", 0, 0x6A),
    ("F16", 0, 0x6B),
    ("F17", 0, 0x6C),
    ("F18", 0, 0x6D),
    ("F19", 0, 0x6E),
    ("F20", 0, 0x6F),
    ("F21", 0, 0x70),
    ("F22", 0, 0x71),
    ("F23", 0, 0x72),
    ("F24", 0, 0x73),
];

/// Macro step mouse button codes (vendor macro recorder).
pub const MACRO_MOUSE_BUTTONS: &[(&str, u8)] = &[
    ("Mouse L-Button", 1),
    ("Mouse R-Button", 2),
    ("Mouse M-Button", 4),
    ("Mouse Forward", 8),
    ("Mouse Backward", 16),
];

// ---------------------------------------------------------------------------
// URL table character set (vendor stores HID usages, terminated by 0xFF).
// Only characters that round-trip unambiguously are allowed.
// ---------------------------------------------------------------------------

pub fn url_char_to_usage(c: char) -> Option<u8> {
    let c = c.to_ascii_lowercase();
    Some(match c {
        'a'..='z' => 0x04 + (c as u8 - b'a'),
        '1'..='9' => 0x1E + (c as u8 - b'1'),
        '0' => 0x27,
        '.' => 0x37,
        '/' => 0x38,
        ':' => 0x33,
        '-' => 0x2D,
        '=' => 0x2E,
        _ => return None,
    })
}

pub fn url_usage_to_char(u: u8) -> Option<char> {
    Some(match u {
        0x04..=0x1D => (b'a' + (u - 0x04)) as char,
        0x1E..=0x26 => (b'1' + (u - 0x1E)) as char,
        0x27 => '0',
        0x37 => '.',
        0x38 => '/',
        0x33 => ':',
        0x2D => '-',
        0x2E => '=',
        _ => return None,
    })
}

pub const URL_ALLOWED_DESCRIPTION: &str = "a–z, 0–9, and . / : - =";
