//! hidapi transport: find the keypad's vendor configuration interface and
//! exchange 64-byte frames with it.
//!
//! Safety properties:
//! * Only devices with VID 0x6D83 / PID 0xDCFA are opened, and only the
//!   interface with usage page 0xFF00 / usage 0x0002. The keyboard / mouse
//!   collections are never opened for writing.
//! * Every frame passes `protocol::classify` (allow-list) before it is sent.
//! * In dry-run mode, write frames are logged and *not* sent; reads still go
//!   to the device if one is connected (they change nothing).
//! * Destructive frames need `allow_destructive` to be set for that call.

use crate::protocol::{self, Access, Frame, ReplyMatch, REPORT_LEN};
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use std::fmt;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum Error {
    Hid(String),
    NotFound(String),
    Blocked(String),
    Timeout(String),
    Protocol(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Hid(s) => write!(f, "HID error: {s}"),
            Error::NotFound(s) => write!(f, "{s}"),
            Error::Blocked(s) => write!(f, "{s}"),
            Error::Timeout(s) => write!(f, "timeout: {s}"),
            Error::Protocol(s) => write!(f, "protocol error: {s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug)]
pub struct InterfaceInfo {
    pub path: CString,
    pub interface_number: i32,
    pub usage_page: u16,
    pub usage: u16,
    pub product: String,
    pub manufacturer: String,
    pub serial: String,
    pub release: u16,
}

impl InterfaceInfo {
    pub fn is_config(&self) -> bool {
        self.usage_page == protocol::CONFIG_USAGE_PAGE && self.usage == protocol::CONFIG_USAGE
    }
    pub fn summary(&self) -> String {
        format!(
            "MI_{:02} usage_page=0x{:04X} usage=0x{:04X} {}{}",
            self.interface_number.max(0),
            self.usage_page,
            self.usage,
            if self.is_config() { "[CONFIG] " } else { "" },
            self.path.to_string_lossy()
        )
    }
}

/// All HID collections of the target keypad (no device is opened).
pub fn enumerate(api: &HidApi) -> Vec<InterfaceInfo> {
    api.device_list()
        .filter(|d| d.vendor_id() == protocol::VID && d.product_id() == protocol::PID)
        .map(|d| InterfaceInfo {
            path: d.path().to_owned(),
            interface_number: d.interface_number(),
            usage_page: d.usage_page(),
            usage: d.usage(),
            product: d.product_string().unwrap_or("").to_string(),
            manufacturer: d.manufacturer_string().unwrap_or("").to_string(),
            serial: d.serial_number().unwrap_or("").to_string(),
            release: d.release_number(),
        })
        .collect()
}

pub fn new_api() -> Result<HidApi> {
    Ok(HidApi::new()?)
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub direction: Direction,
    pub text: String,
    pub hex: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Out,
    OutDryRun,
    In,
    Note,
}

impl fmt::Display for LogEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = match self.direction {
            Direction::Out => "TX >",
            Direction::OutDryRun => "DRY ",
            Direction::In => "RX <",
            Direction::Note => " -- ",
        };
        if self.hex.is_empty() {
            write!(f, "{tag} {}", self.text)
        } else {
            write!(f, "{tag} {}\n        {}", self.text, self.hex)
        }
    }
}

/// Anything that can carry frames: the real device, or nothing (offline dry-run).
pub trait Transport {
    /// Send one frame and return the device's 64-byte reply.
    fn transfer(&mut self, frame: &Frame) -> Result<Vec<u8>>;
    /// True if write frames are only logged.
    fn dry_run(&self) -> bool;
    fn set_dry_run(&mut self, on: bool);
    /// Permit destructive frames until the next call to `transfer`.
    fn allow_destructive_once(&mut self);
    fn take_log(&mut self) -> Vec<LogEntry>;
    fn note(&mut self, text: String);
    fn has_device(&self) -> bool;
}

/// Shared policy for both transports. Returns whether the frame should be
/// sent for real (`true`) or only logged (`false`).
fn gate(frame: &Frame, dry_run: bool, allow_destructive: &mut bool, log: &mut Vec<LogEntry>) -> Result<bool> {
    let access = match protocol::classify(frame) {
        Ok(a) => a,
        Err(e) => {
            log.push(LogEntry { direction: Direction::Note, text: format!("BLOCKED {e}"), hex: frame.hex_trimmed() });
            return Err(Error::Blocked(e.to_string()));
        }
    };
    if access == Access::Destructive && !std::mem::take(allow_destructive) {
        let msg = "destructive frame refused (needs explicit confirmation)".to_string();
        log.push(LogEntry { direction: Direction::Note, text: msg.clone(), hex: frame.hex_trimmed() });
        return Err(Error::Blocked(msg));
    }
    let live = access == Access::Read || !dry_run;
    log.push(LogEntry {
        direction: if live { Direction::Out } else { Direction::OutDryRun },
        text: protocol::describe(frame),
        hex: frame.hex_trimmed(),
    });
    Ok(live)
}

fn fake_ack(frame: &Frame) -> Vec<u8> {
    let mut r = vec![0u8; REPORT_LEN];
    r[0] = protocol::REPLY_MARKER;
    r[1] = frame.sub();
    r[2] = frame.0[2];
    r[3] = frame.0[3];
    r[4] = frame.0[4];
    r
}

/// The open configuration interface of a connected keypad.
pub struct HidTransport {
    dev: HidDevice,
    pub info: InterfaceInfo,
    dry_run: bool,
    allow_destructive: bool,
    timeout: Duration,
    log: Vec<LogEntry>,
}

impl HidTransport {
    /// Open the configuration interface (usage page 0xFF00, usage 0x0002).
    pub fn open(api: &HidApi, dry_run: bool) -> Result<HidTransport> {
        let all = enumerate(api);
        if all.is_empty() {
            return Err(Error::NotFound(format!(
                "No keypad with VID {:04X} / PID {:04X} found. Is it plugged in?",
                protocol::VID,
                protocol::PID
            )));
        }
        let cfg = all.iter().find(|i| i.is_config()).cloned().ok_or_else(|| {
            Error::NotFound(format!(
                "Keypad found, but none of its {} HID collections has usage page 0xFF00 / usage 0x0002:\n{}",
                all.len(),
                all.iter().map(|i| format!("  {}", i.summary())).collect::<Vec<_>>().join("\n")
            ))
        })?;
        let dev = api.open_path(&cfg.path)?;
        let _ = dev.set_blocking_mode(false);
        let mut t = HidTransport {
            dev,
            info: cfg,
            dry_run,
            allow_destructive: false,
            timeout: Duration::from_millis(1000),
            log: Vec::new(),
        };
        t.note(format!("opened {}", t.info.summary()));
        Ok(t)
    }

    fn drain(&mut self) {
        let mut buf = [0u8; REPORT_LEN + 1];
        for _ in 0..64 {
            match self.dev.read_timeout(&mut buf, 0) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let data = &buf[..n];
                    self.log.push(LogEntry {
                        direction: Direction::In,
                        text: "stale/unsolicited report discarded".into(),
                        hex: protocol::hex_trimmed(data),
                    });
                }
            }
        }
    }
}

impl Transport for HidTransport {
    fn transfer(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        let live = gate(frame, self.dry_run, &mut self.allow_destructive, &mut self.log)?;
        if !live {
            return Ok(fake_ack(frame));
        }
        self.drain();
        let out = frame.to_hid_output();
        let n = self.dev.write(&out)?;
        if n < REPORT_LEN {
            return Err(Error::Hid(format!("short write: {n} bytes")));
        }
        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; REPORT_LEN + 1];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout(format!("no reply to {}", protocol::describe(frame))));
            }
            let n = self.dev.read_timeout(&mut buf, left.as_millis().max(1) as i32)?;
            if n == 0 {
                continue;
            }
            // hidapi strips report ID 0 on Windows; be tolerant if a backend does not.
            let data: Vec<u8> = if n == REPORT_LEN + 1 && buf[0] == 0 { buf[1..n].to_vec() } else { buf[..n].to_vec() };
            match protocol::reply_matches(frame, &data) {
                ReplyMatch::Yes => {
                    self.log.push(LogEntry {
                        direction: Direction::In,
                        text: "reply".into(),
                        hex: protocol::hex_trimmed(&data),
                    });
                    return Ok(data);
                }
                ReplyMatch::Loose => {
                    self.log.push(LogEntry {
                        direction: Direction::In,
                        text: "reply (sub/offset echo differs — accepted in order)".into(),
                        hex: protocol::hex_trimmed(&data),
                    });
                    return Ok(data);
                }
                ReplyMatch::Skip => {
                    self.log.push(LogEntry {
                        direction: Direction::In,
                        text: "skipped report".into(),
                        hex: protocol::hex_trimmed(&data),
                    });
                }
            }
        }
    }
    fn dry_run(&self) -> bool {
        self.dry_run
    }
    fn set_dry_run(&mut self, on: bool) {
        self.dry_run = on;
    }
    fn allow_destructive_once(&mut self) {
        self.allow_destructive = true;
    }
    fn take_log(&mut self) -> Vec<LogEntry> {
        std::mem::take(&mut self.log)
    }
    fn note(&mut self, text: String) {
        self.log.push(LogEntry { direction: Direction::Note, text, hex: String::new() });
    }
    fn has_device(&self) -> bool {
        true
    }
}

/// No device: writes are logged (dry-run only), reads fail.
#[derive(Default)]
pub struct OfflineTransport {
    allow_destructive: bool,
    log: Vec<LogEntry>,
}

impl Transport for OfflineTransport {
    fn transfer(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        let live = gate(frame, true, &mut self.allow_destructive, &mut self.log)?;
        if live {
            return Err(Error::NotFound("no device connected (offline dry-run)".into()));
        }
        Ok(fake_ack(frame))
    }
    fn dry_run(&self) -> bool {
        true
    }
    fn set_dry_run(&mut self, _on: bool) {}
    fn allow_destructive_once(&mut self) {
        self.allow_destructive = true;
    }
    fn take_log(&mut self) -> Vec<LogEntry> {
        std::mem::take(&mut self.log)
    }
    fn note(&mut self, text: String) {
        self.log.push(LogEntry { direction: Direction::Note, text, hex: String::new() });
    }
    fn has_device(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_blocks_forbidden_and_destructive() {
        let mut t = OfflineTransport::default();
        assert!(t.transfer(&Frame::from_prefix(&[0x5A, 0xA0])).is_err());
        assert!(t.transfer(&protocol::factory_reset()).is_err());
        t.allow_destructive_once();
        assert!(t.transfer(&protocol::factory_reset()).is_ok());
        // permission is one-shot
        assert!(t.transfer(&protocol::factory_reset()).is_err());
        // writes are logged, reads fail offline
        assert!(t.transfer(&protocol::write_key(0, 0, [0x13, 0, 0, 0])).is_ok());
        assert!(t.transfer(&protocol::device_info()).is_err());
        let log = t.take_log();
        assert!(log.iter().any(|l| l.direction == Direction::OutDryRun));
    }
}
