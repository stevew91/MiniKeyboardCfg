//! Device configuration model: key actions, lighting, macros, URL, per-key colours.
//! Pure data + byte encoding/decoding. Serializable to the profile JSON.

use crate::keycodes::*;
use serde::{Deserialize, Serialize};

/// Entries in the key table (vendor `key_index_max`).
pub const KEY_TABLE_LEN: usize = 22;
pub const KEY_TABLE_BYTES: usize = KEY_TABLE_LEN * 4;
pub const RGB_TABLE_BYTES: usize = KEY_TABLE_LEN * 3;
pub const MACRO_SLOTS: usize = 16;
pub const MACRO_TABLE_BYTES: usize = 4096;
pub const MACRO_HEADER_BYTES: usize = 64;
pub const URL_TABLE_BYTES: usize = 128;
pub const URL_MAX_CHARS: usize = URL_TABLE_BYTES - 1;
/// This app treats the device as single-profile, single-layer.
pub const LAYER: u8 = 0;
pub const DEFAULT_KEY_COLOR: [u8; 3] = [255, 255, 255];

// ---------------------------------------------------------------------------
// Physical controls
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    Key,
    KnobPress,
    KnobRotate,
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub index: u8,
    pub name: &'static str,
    pub kind: ControlKind,
}

/// The 12 configurable controls of the 6D83:DCFA (2×3 keys + 2 knobs).
///
/// Rotation slots: +1 is clockwise and +2 counter-clockwise according to
/// hardware-verified notes on the sibling 6D7B:DCFA. Run `mkcfg probe` and
/// turn a knob to confirm on your unit (see SPEC.md §9 step 4); the GUI
/// can swap the labels if it turns out reversed.
pub const CONTROLS: [Control; 12] = [
    Control { index: 0, name: "Key 1", kind: ControlKind::Key },
    Control { index: 1, name: "Key 2", kind: ControlKind::Key },
    Control { index: 2, name: "Key 3", kind: ControlKind::Key },
    Control { index: 3, name: "Key 4", kind: ControlKind::Key },
    Control { index: 4, name: "Key 5", kind: ControlKind::Key },
    Control { index: 5, name: "Key 6", kind: ControlKind::Key },
    Control { index: 16, name: "Knob 1 press", kind: ControlKind::KnobPress },
    Control { index: 17, name: "Knob 1 clockwise", kind: ControlKind::KnobRotate },
    Control { index: 18, name: "Knob 1 counter-clockwise", kind: ControlKind::KnobRotate },
    Control { index: 19, name: "Knob 2 press", kind: ControlKind::KnobPress },
    Control { index: 20, name: "Knob 2 clockwise", kind: ControlKind::KnobRotate },
    Control { index: 21, name: "Knob 2 counter-clockwise", kind: ControlKind::KnobRotate },
];

pub fn control_name(index: u8) -> &'static str {
    CONTROLS.iter().find(|c| c.index == index).map(|c| c.name).unwrap_or("unused slot")
}

pub fn is_key_index(index: u8) -> bool {
    index < 6
}

// ---------------------------------------------------------------------------
// Key actions (4-byte entries)
// ---------------------------------------------------------------------------

pub mod entry_type {
    pub const MOUSE: u8 = 0x10;
    pub const CURSOR_MOVE: u8 = 0x11;
    pub const DISABLED: u8 = 0x13;
    pub const KEYPAD_FUNCTION: u8 = 0x1F;
    pub const KEY: u8 = 0x20;
    pub const MEDIA: u8 = 0x30;
    pub const SYSTEM: u8 = 0x40;
    pub const MACRO: u8 = 0x60;
    pub const WEBSITE: u8 = 0x80;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MacroMode {
    /// Run `count` times.
    #[default]
    Count,
    UntilReleased,
    UntilAnyKey,
    Toggle,
}

impl MacroMode {
    pub const ALL: [MacroMode; 4] =
        [MacroMode::Count, MacroMode::UntilReleased, MacroMode::UntilAnyKey, MacroMode::Toggle];
    pub fn code(self) -> u8 {
        match self {
            MacroMode::Count => 0,
            MacroMode::UntilReleased => 1,
            MacroMode::UntilAnyKey => 2,
            MacroMode::Toggle => 3,
        }
    }
    pub fn from_code(c: u8) -> Option<MacroMode> {
        Some(match c {
            0 => MacroMode::Count,
            1 => MacroMode::UntilReleased,
            2 => MacroMode::UntilAnyKey,
            3 => MacroMode::Toggle,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            MacroMode::Count => "Number of loops",
            MacroMode::UntilReleased => "Loop until key is released",
            MacroMode::UntilAnyKey => "Loop until any key is pressed",
            MacroMode::Toggle => "Loop until trigger key is pressed again",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum KeyAction {
    #[default]
    Disabled,
    /// Keyboard key with optional modifiers (modifier-only is allowed: usage 0).
    Key {
        modifiers: u8,
        usage: u8,
    },
    /// Consumer-page usage (media keys).
    Media {
        usage: u16,
    },
    /// Mouse buttons and/or wheel (+1 up, -1 down).
    Mouse {
        buttons: u8,
        wheel: i8,
    },
    /// Cursor movement; each axis −255..=255 (negative = left / up).
    CursorMove {
        dx: i16,
        dy: i16,
    },
    /// Keypad function (lighting / profile / lock), see keycodes::KEYPAD_FUNCTIONS.
    KeypadFunction {
        id: u8,
    },
    /// Power / Sleep / Wakeup.
    System {
        code: u8,
    },
    Macro {
        slot: u8,
        mode: MacroMode,
        count: u8,
    },
    /// Opens the URL stored in the device's URL table.
    Website,
    /// Anything this app does not decode; written back unchanged.
    Raw {
        bytes: [u8; 4],
    },
}

impl KeyAction {
    pub fn to_entry(&self) -> [u8; 4] {
        use entry_type::*;
        match *self {
            KeyAction::Disabled => [DISABLED, 0, 0, 0],
            KeyAction::Key { modifiers, usage } => [KEY, modifiers, usage, 0],
            KeyAction::Media { usage } => [MEDIA, (usage & 0xFF) as u8, (usage >> 8) as u8, 0],
            KeyAction::Mouse { buttons, wheel } => [MOUSE, buttons, 0, wheel as u8],
            KeyAction::CursorMove { dx, dy } => {
                let mut c1 = 0u8;
                if dy < 0 {
                    c1 |= 0x08;
                }
                if dx < 0 {
                    c1 |= 0x80;
                }
                let ax = dx.unsigned_abs().min(255) as u8;
                let ay = dy.unsigned_abs().min(255) as u8;
                [CURSOR_MOVE, c1, ax, ay]
            }
            KeyAction::KeypadFunction { id } => [KEYPAD_FUNCTION, id, 0, 0],
            KeyAction::System { code } => [SYSTEM, code, 0, 0],
            KeyAction::Macro { slot, mode, count } => [MACRO, slot.min(15), count, mode.code()],
            KeyAction::Website => [WEBSITE, 0, 0, 0],
            KeyAction::Raw { bytes } => bytes,
        }
    }

    pub fn from_entry(e: [u8; 4]) -> KeyAction {
        use entry_type::*;
        let decoded = match e[0] {
            DISABLED if e[1..] == [0, 0, 0] => Some(KeyAction::Disabled),
            KEY if e[3] == 0 => Some(KeyAction::Key { modifiers: e[1], usage: e[2] }),
            MEDIA if e[3] == 0 => Some(KeyAction::Media { usage: e[1] as u16 | (e[2] as u16) << 8 }),
            MOUSE if e[2] == 0 => Some(KeyAction::Mouse { buttons: e[1], wheel: e[3] as i8 }),
            CURSOR_MOVE if e[1] & 0x77 == 0 => {
                let dx = if e[1] & 0x80 != 0 { -(e[2] as i16) } else { e[2] as i16 };
                let dy = if e[1] & 0x08 != 0 { -(e[3] as i16) } else { e[3] as i16 };
                Some(KeyAction::CursorMove { dx, dy })
            }
            KEYPAD_FUNCTION if e[2..] == [0, 0] => Some(KeyAction::KeypadFunction { id: e[1] }),
            SYSTEM if e[2..] == [0, 0] => Some(KeyAction::System { code: e[1] }),
            MACRO if e[1] < 16 => {
                MacroMode::from_code(e[3]).map(|mode| KeyAction::Macro { slot: e[1], mode, count: e[2] })
            }
            WEBSITE if e[1..] == [0, 0, 0] => Some(KeyAction::Website),
            _ => None,
        };
        // Only accept a decoding that re-encodes to the same bytes, so a
        // read → write cycle never changes anything we do not understand.
        match decoded {
            Some(a) if a.to_entry() == e => a,
            _ => KeyAction::Raw { bytes: e },
        }
    }

    pub fn describe(&self) -> String {
        match *self {
            KeyAction::Disabled => "Disabled".into(),
            KeyAction::Key { modifiers, usage } => {
                let m = modifiers_name(modifiers);
                match (m.is_empty(), usage) {
                    (true, 0) => "Nothing".into(),
                    (true, u) => key_name(u),
                    (false, 0) => m,
                    (false, u) => format!("{m}+{}", key_name(u)),
                }
            }
            KeyAction::Media { usage } => media_name(usage),
            KeyAction::Mouse { buttons, wheel } => {
                let mut parts: Vec<String> = MOUSE_ACTIONS
                    .iter()
                    .filter(|(_, b, w)| *w == 0 && *b != 0 && buttons & b != 0)
                    .map(|(n, _, _)| n.to_string())
                    .collect();
                if wheel > 0 {
                    parts.push(format!("Wheel up ×{wheel}"));
                } else if wheel < 0 {
                    parts.push(format!("Wheel down ×{}", -(wheel as i16)));
                }
                if parts.is_empty() {
                    "Mouse (nothing)".into()
                } else {
                    parts.join("+")
                }
            }
            KeyAction::CursorMove { dx, dy } => format!("Cursor move x={dx} y={dy}"),
            KeyAction::KeypadFunction { id } => keypad_function_name(id),
            KeyAction::System { code } => system_name(code),
            KeyAction::Macro { slot, mode, count } => match mode {
                MacroMode::Count => format!("M{slot} ×{count}"),
                m => format!("M{slot} ({})", m.label()),
            },
            KeyAction::Website => "Open website".into(),
            KeyAction::Raw { bytes } => format!("Raw [{}]", crate::protocol::hex(&bytes)),
        }
    }

    /// Short label for drawing on a keycap.
    pub fn short_label(&self) -> String {
        match self {
            KeyAction::Disabled => "—".into(),
            KeyAction::Website => "URL".into(),
            KeyAction::Macro { slot, .. } => format!("M{slot}"),
            other => other.describe(),
        }
    }
}

// ---------------------------------------------------------------------------
// Lighting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightMode {
    pub value: u8,
    pub name: &'static str,
    pub brightness: bool,
    pub speed: bool,
    pub color: bool,
}

/// From the vendor's 6d83_dcfa.json.
pub const LIGHT_MODES: [LightMode; 6] = [
    LightMode { value: 0, name: "Light Off", brightness: false, speed: false, color: false },
    LightMode { value: 1, name: "Static", brightness: true, speed: false, color: true },
    LightMode { value: 2, name: "Breath", brightness: true, speed: true, color: true },
    LightMode { value: 3, name: "TrigSingle", brightness: true, speed: true, color: true },
    LightMode { value: 4, name: "Spectrum", brightness: true, speed: true, color: true },
    LightMode { value: 5, name: "UserLight", brightness: true, speed: false, color: false },
];

pub const LIGHT_USER_MODE: u8 = 5;

pub fn light_mode(value: u8) -> Option<&'static LightMode> {
    LIGHT_MODES.iter().find(|m| m.value == value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lighting {
    pub mode: u8,
    /// 0..=4
    pub brightness: u8,
    /// 0..=4
    pub speed: u8,
    pub direction: u8,
    /// Single colour (true) or palette/rainbow (false). The UI's "Monochrome".
    pub monochrome: bool,
    /// HSV, each 0..=255, *before* brightness scaling.
    pub hue: u8,
    pub saturation: u8,
    pub value: u8,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            mode: 1,
            brightness: 4,
            speed: 2,
            direction: 0,
            monochrome: false,
            hue: 0,
            saturation: 255,
            value: 255,
        }
    }
}

impl Lighting {
    /// Encode the 11-byte block exactly like the vendor tool:
    /// `[type=1, 0, mode, brightness, speed, direction, color, 0, h, s, v]`,
    /// with v scaled by brightness/4 and color forced to 0 when off.
    pub fn to_block(&self) -> [u8; 11] {
        let b = self.brightness.min(4);
        let v = if b == 0 { 0 } else { (self.value as u16 * b as u16 / 4) as u8 };
        let color = if self.mode == 0 { 0 } else { self.monochrome as u8 };
        [1, 0, self.mode, b, self.speed.min(4), self.direction, color, 0, self.hue, self.saturation, v]
    }

    pub fn from_block(b: [u8; 11]) -> Lighting {
        let brightness = b[3].min(4);
        // Undo the brightness scaling; exact when brightness is 4 (the default).
        let value = if brightness == 0 { 255 } else { (b[10] as u16 * 4).div_ceil(brightness as u16).min(255) as u8 };
        Lighting {
            mode: b[2],
            brightness,
            speed: b[4],
            direction: b[5],
            monochrome: b[6] != 0,
            hue: b[8],
            saturation: b[9],
            value,
        }
    }

    pub fn describe(&self) -> String {
        let name = light_mode(self.mode).map(|m| m.name).unwrap_or("unknown mode");
        format!(
            "mode={} ({name}) brightness={} speed={} {} hsv=({},{},{})",
            self.mode,
            self.brightness,
            self.speed,
            if self.monochrome { "single-colour" } else { "palette" },
            self.hue,
            self.saturation,
            self.value
        )
    }
}

// ---------------------------------------------------------------------------
// Macros
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepKind {
    /// Keyboard usage (modifiers are their own usages 0xE0..0xE7).
    Key,
    /// Mouse button (1 L, 2 R, 4 M, 8, 16 side buttons).
    MouseButton,
    /// Vertical scroll: code 0x01 up, 0xFF down.
    ScrollV,
    /// Horizontal scroll: code 0x01 / 0xFF.
    ScrollH,
}

impl StepKind {
    fn flag_code(self) -> u8 {
        match self {
            StepKind::Key => 2,
            StepKind::MouseButton => 3,
            StepKind::ScrollV => 4,
            StepKind::ScrollH => 5,
        }
    }
    fn from_flag_code(c: u8) -> StepKind {
        // Mirrors the vendor decoder: 2/4/5 are explicit, anything else is a mouse button.
        match c {
            2 => StepKind::Key,
            4 => StepKind::ScrollV,
            5 => StepKind::ScrollH,
            _ => StepKind::MouseButton,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            StepKind::Key => "Key",
            StepKind::MouseButton => "Mouse",
            StepKind::ScrollV => "Scroll V",
            StepKind::ScrollH => "Scroll H",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroStep {
    pub kind: StepKind,
    pub press: bool,
    pub code: u8,
    /// Milliseconds to wait after this step (vendor "Delay(ms)" column).
    pub delay_ms: u16,
}

impl MacroStep {
    pub fn describe_code(&self) -> String {
        match self.kind {
            StepKind::Key => key_name(self.code),
            StepKind::MouseButton => MACRO_MOUSE_BUTTONS
                .iter()
                .find(|(_, c)| *c == self.code)
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| format!("Mouse 0x{:02X}", self.code)),
            StepKind::ScrollV => if self.code == 0xFF { "Scroll Down" } else { "Scroll Up" }.into(),
            StepKind::ScrollH => if self.code == 0xFF { "Scroll Left" } else { "Scroll Right" }.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub steps: Vec<MacroStep>,
}

impl Macro {
    /// Press-and-release of one key combo, modifiers wrapped around the key.
    pub fn keystroke_steps(modifiers: u8, usage: u8, delay_ms: u16) -> Vec<MacroStep> {
        let mods: Vec<u8> = (0..8).filter(|i| modifiers & (1 << i) != 0).map(|i| 0xE0 + i).collect();
        let mut out = Vec::new();
        let mut push = |code, press| out.push(MacroStep { kind: StepKind::Key, press, code, delay_ms });
        for &m in &mods {
            push(m, true);
        }
        if usage != 0 {
            push(usage, true);
            push(usage, false);
        }
        for &m in mods.iter().rev() {
            push(m, false);
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroTableFull {
    pub needed_steps: usize,
}

/// Encode 16 macros into the 4096-byte table, following the vendor encoder:
/// 64-byte header filled with 0xFF (empty slot = 0xFFFF), u16-LE pointers,
/// 4-byte steps `delayLo delayHi flags code` packed from offset 64.
pub fn encode_macro_table(macros: &[Macro]) -> Result<Vec<u8>, MacroTableFull> {
    let mut blob = vec![0u8; MACRO_TABLE_BYTES];
    blob[..MACRO_HEADER_BYTES].fill(0xFF);
    let mut cursor = MACRO_HEADER_BYTES;
    for (slot, m) in macros.iter().take(MACRO_SLOTS).enumerate() {
        if m.steps.is_empty() {
            continue;
        }
        // A pointer with low byte 0 reads back as "no macro" in the vendor
        // decoder, so never place a macro on a 256-byte boundary.
        if cursor & 0xFF == 0 {
            cursor += 4;
        }
        if cursor + 4 * m.steps.len() > MACRO_TABLE_BYTES {
            let needed: usize = macros.iter().map(|m| m.steps.len()).sum();
            return Err(MacroTableFull { needed_steps: needed });
        }
        blob[2 * slot] = (cursor & 0xFF) as u8;
        blob[2 * slot + 1] = (cursor >> 8) as u8;
        for (i, s) in m.steps.iter().enumerate() {
            let mut flags = s.kind.flag_code();
            if s.press {
                flags |= 0x40;
            }
            if i == m.steps.len() - 1 {
                flags |= 0x80;
            }
            let p = cursor + 4 * i;
            blob[p] = (s.delay_ms & 0xFF) as u8;
            blob[p + 1] = (s.delay_ms >> 8) as u8;
            blob[p + 2] = flags;
            blob[p + 3] = s.code;
        }
        cursor += 4 * m.steps.len();
    }
    Ok(blob)
}

pub fn decode_macro_table(blob: &[u8]) -> Vec<Macro> {
    let mut out = vec![Macro::default(); MACRO_SLOTS];
    if blob.len() < MACRO_HEADER_BYTES {
        return out;
    }
    for (slot, m) in out.iter_mut().enumerate() {
        let lo = blob[2 * slot];
        let hi = blob[2 * slot + 1];
        if (lo == 0xFF && hi == 0xFF) || lo == 0 {
            continue;
        }
        let mut p = lo as usize | (hi as usize) << 8;
        if p < MACRO_HEADER_BYTES || p + 4 > blob.len() {
            continue;
        }
        while p + 4 <= blob.len() && m.steps.len() < 1008 {
            let flags = blob[p + 2];
            m.steps.push(MacroStep {
                kind: StepKind::from_flag_code(flags & 0x3F),
                press: flags & 0x40 != 0,
                code: blob[p + 3],
                delay_ms: blob[p] as u16 | (blob[p + 1] as u16) << 8,
            });
            p += 4;
            if flags & 0x80 != 0 || flags == 0 {
                break;
            }
        }
    }
    out
}

pub fn macro_capacity_steps() -> usize {
    (MACRO_TABLE_BYTES - MACRO_HEADER_BYTES) / 4 - MACRO_SLOTS // minus worst-case boundary skips
}

// ---------------------------------------------------------------------------
// URL table
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    TooLong(usize),
    BadChar(char),
}

impl std::fmt::Display for UrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UrlError::TooLong(n) => write!(f, "URL is {n} characters; maximum is {URL_MAX_CHARS}"),
            UrlError::BadChar(c) => {
                write!(f, "character {c:?} cannot be stored by the keypad (allowed: {})", URL_ALLOWED_DESCRIPTION)
            }
        }
    }
}

/// Encode a URL as the vendor does: HID usages followed by 0xFF.
pub fn encode_url(url: &str) -> Result<Vec<u8>, UrlError> {
    let chars: Vec<char> = url.chars().collect();
    if chars.len() > URL_MAX_CHARS {
        return Err(UrlError::TooLong(chars.len()));
    }
    let mut out = Vec::with_capacity(chars.len() + 1);
    for c in chars {
        out.push(url_char_to_usage(c).ok_or(UrlError::BadChar(c))?);
    }
    out.push(0xFF);
    Ok(out)
}

pub fn decode_url(table: &[u8]) -> String {
    table.iter().take_while(|&&b| b != 0xFF).filter_map(|&b| url_usage_to_char(b)).collect()
}

// ---------------------------------------------------------------------------
// Whole configuration (= profile JSON)
// ---------------------------------------------------------------------------

pub const PROFILE_FORMAT: &str = "minikeyboardcfg/1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBinding {
    pub index: u8,
    /// Informational only; ignored when loading.
    #[serde(default)]
    pub control: String,
    pub action: KeyAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub format: String,
    pub keys: Vec<KeyBinding>,
    pub lighting: Lighting,
    /// Per-key colours for UserLight mode, `[r,g,b]` for keys 1..6.
    pub key_colors: Vec<[u8; 3]>,
    pub macros: Vec<Macro>,
    #[serde(default)]
    pub website_url: String,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        DeviceConfig {
            format: PROFILE_FORMAT.into(),
            keys: CONTROLS
                .iter()
                .map(|c| KeyBinding { index: c.index, control: c.name.into(), action: KeyAction::Disabled })
                .collect(),
            lighting: Lighting::default(),
            key_colors: vec![DEFAULT_KEY_COLOR; 6],
            macros: vec![Macro::default(); MACRO_SLOTS],
            website_url: String::new(),
        }
    }
}

impl DeviceConfig {
    pub fn action(&self, index: u8) -> &KeyAction {
        static DISABLED: KeyAction = KeyAction::Disabled;
        self.keys.iter().find(|k| k.index == index).map(|k| &k.action).unwrap_or(&DISABLED)
    }

    pub fn set_action(&mut self, index: u8, action: KeyAction) {
        if let Some(k) = self.keys.iter_mut().find(|k| k.index == index) {
            k.action = action;
        } else {
            self.keys.push(KeyBinding { index, control: control_name(index).into(), action });
        }
    }

    /// Bring a loaded/edited config into canonical shape (12 controls, 16 macros, 6 colours).
    pub fn normalize(&mut self) {
        let mut keys = Vec::with_capacity(CONTROLS.len());
        for c in CONTROLS.iter() {
            keys.push(KeyBinding { index: c.index, control: c.name.into(), action: self.action(c.index).clone() });
        }
        self.keys = keys;
        self.macros.resize(MACRO_SLOTS, Macro::default());
        self.key_colors.resize(6, DEFAULT_KEY_COLOR);
        self.format = PROFILE_FORMAT.into();
    }

    /// Problems that would stop the config from being written.
    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if let Err(e) = encode_macro_table(&self.macros) {
            errs.push(format!(
                "Macros need {} steps; the keypad holds at most about {}",
                e.needed_steps,
                macro_capacity_steps()
            ));
        }
        if let Err(e) = encode_url(&self.website_url) {
            errs.push(e.to_string());
        }
        let uses_website = self.keys.iter().any(|k| k.action == KeyAction::Website);
        if uses_website && self.website_url.is_empty() {
            errs.push("A key is set to \"Open website\" but no URL is set".into());
        }
        for k in &self.keys {
            if let KeyAction::Macro { slot, mode: MacroMode::Count, count } = k.action {
                if count == 0 {
                    errs.push(format!("{}: macro M{slot} has loop count 0", control_name(k.index)));
                }
            }
        }
        errs
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("config serializes")
    }

    pub fn from_json(s: &str) -> Result<DeviceConfig, String> {
        let mut c: DeviceConfig = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if !c.format.starts_with("minikeyboardcfg/") {
            return Err(format!("not a MiniKeyboardCfg profile (format {:?})", c.format));
        }
        c.normalize();
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_action_roundtrip() {
        let cases = [
            KeyAction::Disabled,
            KeyAction::Key { modifiers: MOD_LWIN, usage: 0x07 },
            KeyAction::Media { usage: 0x0227 },
            KeyAction::Mouse { buttons: MOUSE_MIDDLE, wheel: 0 },
            KeyAction::Mouse { buttons: 0, wheel: -1 },
            KeyAction::CursorMove { dx: -10, dy: 20 },
            KeyAction::KeypadFunction { id: 3 },
            KeyAction::System { code: 2 },
            KeyAction::Macro { slot: 5, mode: MacroMode::Toggle, count: 1 },
            KeyAction::Website,
        ];
        for a in cases {
            assert_eq!(KeyAction::from_entry(a.to_entry()), a, "{a:?}");
        }
        assert_eq!(KeyAction::Key { modifiers: MOD_LWIN, usage: 0x07 }.to_entry(), [0x20, 0x08, 0x07, 0]);
        assert_eq!(KeyAction::Media { usage: 0x00E9 }.to_entry(), [0x30, 0xE9, 0, 0]);
        assert_eq!(KeyAction::Mouse { buttons: 0, wheel: -1 }.to_entry(), [0x10, 0, 0, 0xFF]);
        // Vendor placeholder type 0x21 stays raw.
        assert_eq!(KeyAction::from_entry([0x21, 0, 4, 1]), KeyAction::Raw { bytes: [0x21, 0, 4, 1] });
    }

    #[test]
    fn lighting_block() {
        let l = Lighting {
            mode: 2,
            brightness: 2,
            speed: 3,
            direction: 0,
            monochrome: true,
            hue: 170,
            saturation: 255,
            value: 200,
        };
        let b = l.to_block();
        assert_eq!(b, [1, 0, 2, 2, 3, 0, 1, 0, 170, 255, 100]);
        let back = Lighting::from_block(b);
        assert_eq!(back.to_block(), b);
        let off = Lighting { mode: 0, ..l }.to_block();
        assert_eq!(off[6], 0);
    }

    #[test]
    fn macro_table_roundtrip() {
        let mut macros = vec![Macro::default(); 16];
        macros[0].steps = Macro::keystroke_steps(MOD_LWIN, 0x15, 10); // Win+R
        macros[3].steps = vec![
            MacroStep { kind: StepKind::MouseButton, press: true, code: 1, delay_ms: 50 },
            MacroStep { kind: StepKind::MouseButton, press: false, code: 1, delay_ms: 300 },
            MacroStep { kind: StepKind::ScrollV, press: false, code: 0xFF, delay_ms: 10 },
        ];
        let blob = encode_macro_table(&macros).unwrap();
        assert_eq!(blob.len(), 4096);
        assert_eq!(&blob[0..2], &[64, 0]);
        assert_eq!(&blob[2..4], &[0xFF, 0xFF]);
        // first step: LWin down, delay 10
        assert_eq!(&blob[64..68], &[10, 0, 0x42, 0xE3]);
        // last step of macro 0 has bit 7
        assert_eq!(blob[64 + 4 * 3 + 2], 0x02 | 0x80);
        assert_eq!(decode_macro_table(&blob), macros);
    }

    #[test]
    fn macro_pointer_skips_256_boundary() {
        let mut macros = vec![Macro::default(); 16];
        // 48 steps * 4 = 192 bytes: macro 0 at 64..256, macro 1 would start at 256
        macros[0].steps = vec![MacroStep { kind: StepKind::Key, press: true, code: 4, delay_ms: 1 }; 48];
        macros[1].steps = Macro::keystroke_steps(0, 5, 1);
        let blob = encode_macro_table(&macros).unwrap();
        assert_eq!(&blob[2..4], &[0x04, 0x01]);
        assert_eq!(decode_macro_table(&blob), macros);
    }

    #[test]
    fn url_roundtrip() {
        let t = encode_url("https://example.com/a-b").unwrap();
        assert_eq!(*t.last().unwrap(), 0xFF);
        assert_eq!(decode_url(&t), "https://example.com/a-b");
        assert!(encode_url("a?b").is_err());
        assert_eq!(decode_url(&encode_url("HTTP://X").unwrap()), "http://x");
    }

    #[test]
    fn profile_json_roundtrip() {
        let mut c = DeviceConfig::default();
        c.set_action(0, KeyAction::Key { modifiers: MOD_LWIN, usage: 0x07 });
        c.set_action(20, KeyAction::Media { usage: 0xE9 });
        c.macros[2].steps = Macro::keystroke_steps(MOD_LCTRL, 0x06, 10);
        let back = DeviceConfig::from_json(&c.to_json()).unwrap();
        assert_eq!(back, c);
    }
}
