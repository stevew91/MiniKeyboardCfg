//! Wire protocol for the 6D83:DCFA keypad (see SPEC.md).
//!
//! Every frame is 64 bytes, sent as an HID *output* report with report ID 0.
//! Byte 0 is the command (always 0x06 here), byte 1 the sub-command.
//! The device answers each frame with an input report starting with 0xAA.
//!
//! This module only *builds* and *inspects* byte arrays. It never touches
//! hardware. Every frame that leaves the app goes through [`classify`], which
//! rejects anything not on the allow-list (notably the firmware-update and
//! bootloader commands 0x55 / 0x5A).

use std::fmt;

pub const VID: u16 = 0x6D83;
pub const PID: u16 = 0xDCFA;
pub const CONFIG_USAGE_PAGE: u16 = 0xFF00;
pub const CONFIG_USAGE: u16 = 0x0002;

pub const REPORT_LEN: usize = 64;
pub const CMD_DEVICE: u8 = 0x06;
pub const REPLY_MARKER: u8 = 0xAA;
/// Unsolicited light-status report the device pushes (AA FA ...).
pub const PUSH_LIGHT_STATUS: u8 = 0xFA;

/// Bytes of table data carried by one block read reply (starting at reply[8]).
pub const BLOCK_DATA: usize = 56;
/// Max payload bytes in one macro / URL write chunk (starting at frame[5]).
pub const CHUNK_DATA: usize = 59;

pub mod sub {
    pub const DEVICE_INFO: u8 = 0x05;
    pub const READ_KEYS: u8 = 0x08;
    pub const READ_KEYS_REPLY: u8 = 0x07;
    pub const READ_LIGHT: u8 = 0x0A;
    pub const WRITE_LIGHT: u8 = 0x0B;
    pub const READ_MACRO: u8 = 0x0C;
    pub const WRITE_MACRO: u8 = 0x0D;
    pub const RESET: u8 = 0x0F;
    pub const WRITE_KEY: u8 = 0x10;
    pub const READ_RGB: u8 = 0x13;
    pub const WRITE_RGB_KEY: u8 = 0x14;
    pub const WRITE_URL: u8 = 0x40;
    pub const READ_URL: u8 = 0x41;
}

/// Arguments of sub-command 0x0F.
pub const RESET_MACROS: u8 = 0x04;
pub const RESET_FACTORY: u8 = 0xFF;

/// Commands that exist in the vendor tool but are never sent by this app.
/// Listed so that the error message can say what was blocked.
pub const FORBIDDEN_COMMANDS: &[(u8, &str)] =
    &[(0x55, "firmware update / ROM write"), (0x5A, "jump to bootloader (IAP)")];

/// A complete 64-byte frame (no report-ID prefix).
#[derive(Clone, PartialEq, Eq)]
pub struct Frame(pub [u8; REPORT_LEN]);

impl Frame {
    /// Build a frame from leading bytes; the rest is zero.
    pub fn from_prefix(bytes: &[u8]) -> Frame {
        assert!(bytes.len() <= REPORT_LEN, "frame payload too long");
        let mut f = [0u8; REPORT_LEN];
        f[..bytes.len()].copy_from_slice(bytes);
        Frame(f)
    }

    pub fn cmd(&self) -> u8 {
        self.0[0]
    }
    pub fn sub(&self) -> u8 {
        self.0[1]
    }

    /// Bytes as hidapi wants them: report ID 0 followed by the 64 bytes.
    pub fn to_hid_output(&self) -> [u8; REPORT_LEN + 1] {
        let mut out = [0u8; REPORT_LEN + 1];
        out[1..].copy_from_slice(&self.0);
        out
    }

    /// Hex dump with trailing zeros trimmed (always shows at least 8 bytes).
    pub fn hex_trimmed(&self) -> String {
        hex_trimmed(&self.0)
    }

    pub fn hex_full(&self) -> String {
        hex(&self.0)
    }
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Frame[{}]", self.hex_trimmed())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

pub fn hex_trimmed(bytes: &[u8]) -> String {
    let mut end = bytes.len();
    while end > 8 && bytes[end - 1] == 0 {
        end -= 1;
    }
    let mut s = hex(&bytes[..end]);
    if end < bytes.len() {
        s.push_str(&format!(" ...(+{} zero)", bytes.len() - end));
    }
    s
}

/// What a frame does to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Only reads state.
    Read,
    /// Changes configuration (persisted to flash by the firmware).
    Write,
    /// Erases data (macro clear / factory reset). Needs explicit confirmation.
    Destructive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forbidden(pub String);

impl fmt::Display for Forbidden {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "blocked by allow-list: {}", self.0)
    }
}

/// The allow-list. Every outgoing frame is checked here, in live *and* dry-run mode.
pub fn classify(frame: &Frame) -> Result<Access, Forbidden> {
    let cmd = frame.cmd();
    if cmd != CMD_DEVICE {
        let why = FORBIDDEN_COMMANDS.iter().find(|(c, _)| *c == cmd).map(|(_, w)| *w).unwrap_or("unknown command");
        return Err(Forbidden(format!("command 0x{cmd:02X} ({why})")));
    }
    use sub::*;
    match frame.sub() {
        DEVICE_INFO | READ_KEYS | READ_LIGHT | READ_MACRO | READ_RGB | READ_URL => Ok(Access::Read),
        WRITE_KEY | WRITE_LIGHT | WRITE_MACRO | WRITE_RGB_KEY | WRITE_URL => Ok(Access::Write),
        RESET => match frame.0[2] {
            RESET_MACROS | RESET_FACTORY => Ok(Access::Destructive),
            other => Err(Forbidden(format!("reset with unknown argument 0x{other:02X}"))),
        },
        other => Err(Forbidden(format!("sub-command 0x{other:02X} is not on the allow-list"))),
    }
}

fn le(v: u16) -> (u8, u8) {
    ((v & 0xFF) as u8, (v >> 8) as u8)
}

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

pub fn device_info() -> Frame {
    Frame::from_prefix(&[CMD_DEVICE, sub::DEVICE_INFO])
}

/// Read 56 bytes of the key table starting at byte `offset`.
pub fn read_keys_block(offset: u16, layer: u8) -> Frame {
    let (lo, hi) = le(offset);
    Frame::from_prefix(&[CMD_DEVICE, sub::READ_KEYS, 0x3A, lo, hi, 0, layer])
}

/// Write one 4-byte key entry at table index `index`.
pub fn write_key(index: u8, layer: u8, entry: [u8; 4]) -> Frame {
    let (lo, hi) = le(4 * index as u16);
    Frame::from_prefix(&[CMD_DEVICE, sub::WRITE_KEY, 0x07, lo, hi, 0, layer, 0, entry[0], entry[1], entry[2], entry[3]])
}

pub fn read_light() -> Frame {
    Frame::from_prefix(&[CMD_DEVICE, sub::READ_LIGHT])
}

pub fn write_light(block: [u8; 11]) -> Frame {
    let mut v = vec![CMD_DEVICE, sub::WRITE_LIGHT, 11, 0, 0];
    v.extend_from_slice(&block);
    Frame::from_prefix(&v)
}

pub fn read_macro(offset: u16, len: u8) -> Frame {
    let (lo, hi) = le(offset);
    Frame::from_prefix(&[CMD_DEVICE, sub::READ_MACRO, len, lo, hi])
}

pub fn write_macro_chunk(offset: u16, data: &[u8]) -> Frame {
    chunk_frame(sub::WRITE_MACRO, offset, data)
}

/// Read 56 bytes of the per-key RGB table (3 bytes per key index).
pub fn read_rgb_block(offset: u16) -> Frame {
    let (lo, hi) = le(offset);
    Frame::from_prefix(&[CMD_DEVICE, sub::READ_RGB, 0x3A, lo, hi])
}

pub fn write_rgb_key(index: u8, rgb: [u8; 3]) -> Frame {
    let (lo, hi) = le(3 * index as u16);
    Frame::from_prefix(&[CMD_DEVICE, sub::WRITE_RGB_KEY, 0x03, lo, hi, 0, 0, 0, rgb[0], rgb[1], rgb[2]])
}

pub fn read_url(offset: u16, len: u8) -> Frame {
    let (lo, hi) = le(offset);
    Frame::from_prefix(&[CMD_DEVICE, sub::READ_URL, len, lo, hi])
}

pub fn write_url_chunk(offset: u16, data: &[u8]) -> Frame {
    chunk_frame(sub::WRITE_URL, offset, data)
}

fn chunk_frame(subcmd: u8, offset: u16, data: &[u8]) -> Frame {
    assert!(data.len() <= CHUNK_DATA, "chunk too long");
    let (lo, hi) = le(offset);
    let mut v = vec![CMD_DEVICE, subcmd, data.len() as u8, lo, hi];
    v.extend_from_slice(data);
    Frame::from_prefix(&v)
}

pub fn reset_macros() -> Frame {
    Frame::from_prefix(&[CMD_DEVICE, sub::RESET, RESET_MACROS])
}

pub fn factory_reset() -> Frame {
    Frame::from_prefix(&[CMD_DEVICE, sub::RESET, RESET_FACTORY])
}

// ---------------------------------------------------------------------------
// Replies
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyMatch {
    /// The answer to this request.
    Yes,
    /// An 0xAA reply whose sub/offset echo does not match exactly. Accepted,
    /// because the device answers strictly in order, but flagged in the log.
    Loose,
    /// Something to skip (unsolicited push, or not a reply at all).
    Skip,
}

pub fn reply_matches(req: &Frame, rep: &[u8]) -> ReplyMatch {
    if rep.len() < 5 || rep[0] != REPLY_MARKER {
        return ReplyMatch::Skip;
    }
    if rep[1] == PUSH_LIGHT_STATUS {
        return ReplyMatch::Skip;
    }
    let s = req.sub();
    let sub_ok = rep[1] == s || (s == sub::READ_KEYS && rep[1] == sub::READ_KEYS_REPLY);
    let offset_checked = matches!(s, sub::READ_KEYS | sub::WRITE_KEY);
    let offset_ok = !offset_checked || (rep[3] == req.0[3] && rep[4] == req.0[4]);
    if sub_ok && offset_ok {
        ReplyMatch::Yes
    } else {
        ReplyMatch::Loose
    }
}

/// Table data inside a block-read reply.
pub fn block_data(rep: &[u8]) -> &[u8] {
    if rep.len() > 8 {
        &rep[8..]
    } else {
        &[]
    }
}

/// The 11-byte backlight block inside a READ_LIGHT reply.
pub fn light_block(rep: &[u8]) -> Option<[u8; 11]> {
    if rep.len() < 16 || rep[0] != REPLY_MARKER {
        return None;
    }
    let mut b = [0u8; 11];
    b.copy_from_slice(&rep[5..16]);
    Some(b)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeviceInfo {
    pub protocol_version: u16,
    pub pid: u16,
    pub firmware: u16,
    pub work_mode: u8,
    pub link_status: u8,
    pub profile_count: u8,
    pub profile: u8,
    pub layer_count: u8,
    pub layer: u8,
    pub serial: String,
    pub raw: String,
}

pub fn parse_device_info(rep: &[u8]) -> Option<DeviceInfo> {
    if rep.len() < 19 || rep[0] != REPLY_MARKER || rep[1] != sub::DEVICE_INFO {
        return None;
    }
    let len = rep[2] as usize;
    let l = &rep[5..];
    let u16le = |a: u8, b: u8| a as u16 | (b as u16) << 8;
    let serial = if len >= 40 && rep.len() >= 43 {
        rep[21..43].iter().filter(|&&c| c != 0).map(|&c| c as char).collect()
    } else {
        String::new()
    };
    Some(DeviceInfo {
        protocol_version: u16le(l[0], l[1]),
        pid: u16le(l[2], l[3]),
        firmware: u16le(l[4], l[5]),
        work_mode: l[6],
        link_status: l[7],
        profile_count: l[10],
        profile: l[11],
        layer_count: l[12],
        layer: l[13],
        serial,
        raw: hex_trimmed(rep),
    })
}

// ---------------------------------------------------------------------------
// Human-readable decoding (for the packet dump)
// ---------------------------------------------------------------------------

pub fn describe(frame: &Frame) -> String {
    let b = &frame.0;
    let off = b[3] as u16 | (b[4] as u16) << 8;
    let access = match classify(frame) {
        Ok(Access::Read) => "READ ",
        Ok(Access::Write) => "WRITE",
        Ok(Access::Destructive) => "ERASE",
        Err(e) => return format!("BLOCKED {e}"),
    };
    let what = match frame.sub() {
        sub::DEVICE_INFO => "device info".to_string(),
        sub::READ_KEYS => format!("key table bytes {off}..{} (layer {})", off + 56, b[6]),
        sub::WRITE_KEY => {
            let idx = off / 4;
            let entry = [b[8], b[9], b[10], b[11]];
            format!(
                "key idx={idx} ({}) layer={} entry={} => {}",
                crate::model::control_name(idx as u8),
                b[6],
                hex(&entry),
                crate::model::KeyAction::from_entry(entry).describe()
            )
        }
        sub::READ_LIGHT => "backlight".to_string(),
        sub::WRITE_LIGHT => {
            let mut blk = [0u8; 11];
            blk.copy_from_slice(&b[5..16]);
            format!("backlight {}", crate::model::Lighting::from_block(blk).describe())
        }
        sub::READ_MACRO => format!("macro table bytes {off}..{}", off + b[2] as u16),
        sub::WRITE_MACRO => format!("macro table bytes {off}..{} ({} bytes)", off + b[2] as u16, b[2]),
        sub::READ_RGB => format!("per-key RGB bytes {off}..{}", off + 56),
        sub::WRITE_RGB_KEY => format!(
            "per-key RGB idx={} ({}) = #{:02X}{:02X}{:02X}",
            off / 3,
            crate::model::control_name((off / 3) as u8),
            b[8],
            b[9],
            b[10]
        ),
        sub::READ_URL => format!("URL table bytes {off}..{}", off + b[2] as u16),
        sub::WRITE_URL => format!("URL table bytes {off}..{} ({} bytes)", off + b[2] as u16, b[2]),
        sub::RESET if b[2] == RESET_MACROS => "CLEAR ALL MACROS".to_string(),
        sub::RESET => "FACTORY RESET".to_string(),
        s => format!("sub 0x{s:02X}"),
    };
    format!("{access} {what}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_list_blocks_bootloader_and_update() {
        assert!(classify(&Frame::from_prefix(&[0x5A, 0xA0])).is_err());
        assert!(classify(&Frame::from_prefix(&[0x55, 0xFF, 0x00, 0x00])).is_err());
        assert!(classify(&Frame::from_prefix(&[0x06, 0xFB, 0x01])).is_err()); // profile switch: unused
        assert!(classify(&Frame::from_prefix(&[0x06, 0x16, 0, 0, 0, 1, 0, 2])).is_err());
        assert!(classify(&Frame::from_prefix(&[0x06, 0x0F, 0x01])).is_err());
        assert_eq!(classify(&device_info()), Ok(Access::Read));
        assert_eq!(classify(&factory_reset()), Ok(Access::Destructive));
    }

    #[test]
    fn write_key_layout_matches_vendor() {
        // Vendor: [06, 10, 07, offLo, offHi, 00, layer, 00, type, c1, c2, c3]
        let f = write_key(17, 0, [0x30, 0xE9, 0x00, 0x00]);
        assert_eq!(&f.0[..12], &[0x06, 0x10, 0x07, 68, 0, 0, 0, 0, 0x30, 0xE9, 0, 0]);
        assert!(f.0[12..].iter().all(|&b| b == 0));
    }

    #[test]
    fn read_keys_and_light_layout() {
        assert_eq!(&read_keys_block(56, 0).0[..7], &[6, 8, 0x3A, 56, 0, 0, 0]);
        let blk = [1, 0, 2, 4, 2, 0, 1, 0, 170, 255, 255];
        let f = write_light(blk);
        assert_eq!(&f.0[..5], &[6, 0x0B, 11, 0, 0]);
        assert_eq!(&f.0[5..16], &blk);
    }

    #[test]
    fn chunk_and_rgb_layout() {
        let f = write_macro_chunk(0x0100, &[1, 2, 3]);
        assert_eq!(&f.0[..8], &[6, 0x0D, 3, 0x00, 0x01, 1, 2, 3]);
        let f = write_rgb_key(2, [0x11, 0x22, 0x33]);
        assert_eq!(&f.0[..11], &[6, 0x14, 3, 6, 0, 0, 0, 0, 0x11, 0x22, 0x33]);
    }

    #[test]
    fn reply_matching() {
        let req = read_keys_block(56, 0);
        let mut rep = [0u8; 64];
        rep[..5].copy_from_slice(&[0xAA, 0x07, 0x3A, 56, 0]);
        assert_eq!(reply_matches(&req, &rep), ReplyMatch::Yes);
        rep[1] = 0xFA;
        assert_eq!(reply_matches(&req, &rep), ReplyMatch::Skip);
        rep[1] = 0x07;
        rep[3] = 0;
        assert_eq!(reply_matches(&req, &rep), ReplyMatch::Loose);
    }
}
