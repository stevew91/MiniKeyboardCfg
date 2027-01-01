//! High-level operations: read the keypad, plan the frames needed to reach a
//! desired configuration, apply them, and verify by reading back.

use crate::device::{Error, Result, Transport};
use crate::model::*;
use crate::protocol::{self, DeviceInfo, Frame, BLOCK_DATA, CHUNK_DATA};

/// Everything read from the keypad, raw and decoded.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub info: DeviceInfo,
    pub key_entries: Vec<[u8; 4]>,
    pub light_block: [u8; 11],
    pub rgb_table: Vec<u8>,
    pub macro_table: Vec<u8>,
    pub url_table: Vec<u8>,
    pub config: DeviceConfig,
    /// Optional parts the keypad did not answer for (their table is left empty).
    /// The editor starts them at defaults; they are only written if changed.
    pub unavailable: Vec<String>,
}

pub fn read_info(t: &mut dyn Transport) -> Result<DeviceInfo> {
    let rep = t.transfer(&protocol::device_info())?;
    let info = protocol::parse_device_info(&rep)
        .ok_or_else(|| Error::Protocol(format!("unexpected device-info reply {}", protocol::hex_trimmed(&rep))))?;
    if info.pid != 0 && info.pid != protocol::PID {
        t.note(format!("warning: device reports PID {:04X}, expected {:04X}", info.pid, protocol::PID));
    }
    Ok(info)
}

fn read_blocks(t: &mut dyn Transport, total: usize, make: impl Fn(u16) -> Frame) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(total);
    let mut off = 0usize;
    while off < total {
        let rep = t.transfer(&make(off as u16))?;
        let data = protocol::block_data(&rep);
        let take = (total - off).min(BLOCK_DATA).min(data.len());
        if take == 0 {
            return Err(Error::Protocol(format!("empty block reply at offset {off}")));
        }
        out.extend_from_slice(&data[..take]);
        off += BLOCK_DATA;
    }
    out.resize(total, 0);
    Ok(out)
}

pub fn read_key_entries(t: &mut dyn Transport) -> Result<Vec<[u8; 4]>> {
    let raw = read_blocks(t, KEY_TABLE_BYTES, |o| protocol::read_keys_block(o, LAYER))?;
    Ok(raw.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect())
}

pub fn read_light(t: &mut dyn Transport) -> Result<[u8; 11]> {
    let rep = t.transfer(&protocol::read_light())?;
    protocol::light_block(&rep)
        .ok_or_else(|| Error::Protocol(format!("unexpected backlight reply {}", protocol::hex_trimmed(&rep))))
}

pub fn read_rgb(t: &mut dyn Transport) -> Result<Vec<u8>> {
    read_blocks(t, RGB_TABLE_BYTES, protocol::read_rgb_block)
}

pub fn read_macro_table(t: &mut dyn Transport) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(MACRO_TABLE_BYTES);
    let mut off = 0usize;
    while off < MACRO_TABLE_BYTES {
        let len = (MACRO_TABLE_BYTES - off).min(BLOCK_DATA);
        let rep = t.transfer(&protocol::read_macro(off as u16, len as u8))?;
        let data = protocol::block_data(&rep);
        out.extend_from_slice(&data[..len.min(data.len())]);
        out.resize(off + len, 0);
        off += len;
    }
    Ok(out)
}

pub fn read_url_table(t: &mut dyn Transport) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(URL_TABLE_BYTES);
    let mut off = 0usize;
    while off < URL_TABLE_BYTES {
        let len = (URL_TABLE_BYTES - off).min(BLOCK_DATA);
        let rep = t.transfer(&protocol::read_url(off as u16, len as u8))?;
        let data = protocol::block_data(&rep);
        out.extend_from_slice(&data[..len.min(data.len())]);
        out.resize(off + len, 0);
        off += len;
    }
    Ok(out)
}

pub fn config_from_raw(
    key_entries: &[[u8; 4]],
    light_block: [u8; 11],
    rgb_table: &[u8],
    macro_table: &[u8],
    url_table: &[u8],
) -> DeviceConfig {
    let mut c = DeviceConfig::default();
    for ctl in CONTROLS.iter() {
        if let Some(e) = key_entries.get(ctl.index as usize) {
            c.set_action(ctl.index, KeyAction::from_entry(*e));
        }
    }
    c.lighting = Lighting::from_block(light_block);
    for i in 0..6 {
        if rgb_table.len() >= 3 * i + 3 {
            c.key_colors[i] = [rgb_table[3 * i], rgb_table[3 * i + 1], rgb_table[3 * i + 2]];
        }
    }
    c.macros = decode_macro_table(macro_table);
    c.website_url = decode_url(url_table);
    c
}

/// Which optional parts to read. Info, keys and lighting are always read.
#[derive(Clone, Copy, Debug)]
pub struct ReadParts {
    pub colors: bool,
    pub macros: bool,
    pub url: bool,
}

impl ReadParts {
    pub const ALL: ReadParts = ReadParts { colors: true, macros: true, url: true };
    pub const BASIC: ReadParts = ReadParts { colors: false, macros: false, url: false };
}

/// Read an optional table. A timeout or malformed reply is not fatal: the part
/// is recorded as unavailable and left empty. USB errors still propagate.
fn optional_read(
    t: &mut dyn Transport,
    name: &str,
    wanted: bool,
    unavailable: &mut Vec<String>,
    f: fn(&mut dyn Transport) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    if !wanted {
        return Ok(Vec::new());
    }
    match f(t) {
        Ok(v) => Ok(v),
        Err(e @ (Error::Timeout(_) | Error::Protocol(_))) => {
            t.note(format!("{name} could not be read ({e}); skipped"));
            unavailable.push(format!("{name} ({e})"));
            Ok(Vec::new())
        }
        Err(e) => Err(e),
    }
}

/// Read-only: full snapshot of the keypad.
pub fn read_snapshot(t: &mut dyn Transport, parts: ReadParts) -> Result<Snapshot> {
    let info = read_info(t)?;
    let key_entries = read_key_entries(t)?;
    let light_block = read_light(t)?;
    let mut unavailable = Vec::new();
    let rgb_table = optional_read(t, "per-key colours", parts.colors, &mut unavailable, read_rgb)?;
    let macro_table = optional_read(t, "macros", parts.macros, &mut unavailable, read_macro_table)?;
    let url_table = optional_read(t, "website URL", parts.url, &mut unavailable, read_url_table)?;
    let config = config_from_raw(&key_entries, light_block, &rgb_table, &macro_table, &url_table);
    Ok(Snapshot { info, key_entries, light_block, rgb_table, macro_table, url_table, config, unavailable })
}

// ---------------------------------------------------------------------------
// Planning
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PlannedFrame {
    pub frame: Frame,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub frames: Vec<PlannedFrame>,
    pub notes: Vec<String>,
}

impl Plan {
    fn push(&mut self, frame: Frame) {
        let description = protocol::describe(&frame);
        self.frames.push(PlannedFrame { frame, description });
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Text dump: one line per frame plus its full 64-byte hex.
    pub fn dump(&self) -> String {
        let mut s = String::new();
        for n in &self.notes {
            s.push_str(&format!("# {n}\n"));
        }
        for (i, f) in self.frames.iter().enumerate() {
            s.push_str(&format!("[{:03}] {}\n      {}\n", i + 1, f.description, f.frame.hex_full()));
        }
        if self.frames.is_empty() {
            s.push_str("(nothing to write: keypad already matches)\n");
        }
        s
    }
}

/// Frames needed to turn `baseline` (what the keypad holds) into `desired`.
/// With no baseline, everything is written.
pub fn plan(baseline: Option<&Snapshot>, desired: &DeviceConfig) -> std::result::Result<Plan, Vec<String>> {
    let errs = desired.validate();
    if !errs.is_empty() {
        return Err(errs);
    }
    let mut p = Plan::default();
    if baseline.is_none() {
        p.notes.push("No read-back available: writing the complete configuration.".into());
    }

    // Keys: one 0x10 frame per changed control.
    for ctl in CONTROLS.iter() {
        let want = desired.action(ctl.index).to_entry();
        let have = baseline.and_then(|b| b.key_entries.get(ctl.index as usize).copied());
        if have != Some(want) {
            p.push(protocol::write_key(ctl.index, LAYER, want));
        }
    }

    // Lighting: compare at model level so an untouched read never rewrites.
    let light_changed = match baseline {
        Some(b) => Lighting::from_block(b.light_block) != desired.lighting,
        None => true,
    };
    if light_changed {
        p.push(protocol::write_light(desired.lighting.to_block()));
    }

    // Per-key colours (keys 1..6).
    for i in 0..6usize {
        let want = desired.key_colors.get(i).copied().unwrap_or([255, 255, 255]);
        let have = baseline.map(|b| match b.rgb_table.get(3 * i..3 * i + 3) {
            Some(s) => [s[0], s[1], s[2]],
            None => DEFAULT_KEY_COLOR, // not readable: only write if changed from the default
        });
        if have != Some(want) {
            p.push(protocol::write_rgb_key(i as u8, want));
        }
    }

    // Macros: only if they differ; then only the 59-byte chunks that changed.
    let macros_changed = match baseline {
        Some(b) if !b.macro_table.is_empty() => decode_macro_table(&b.macro_table) != desired.macros,
        // Not readable on this keypad: only write if the user defined macros.
        Some(_) => desired.macros.iter().any(|m| !m.steps.is_empty()),
        None => true,
    };
    if macros_changed {
        let blob = encode_macro_table(&desired.macros)
            .map_err(|e| vec![format!("macro table full ({} steps)", e.needed_steps)])?;
        let old = baseline.map(|b| b.macro_table.as_slice()).filter(|t| t.len() == MACRO_TABLE_BYTES);
        let mut off = 0;
        while off < blob.len() {
            let end = (off + CHUNK_DATA).min(blob.len());
            if old.map(|o| o[off..end] != blob[off..end]).unwrap_or(true) {
                p.push(protocol::write_macro_chunk(off as u16, &blob[off..end]));
            }
            off = end;
        }
    }

    // URL: write the string + 0xFF terminator when it changed.
    let url_changed = match baseline {
        Some(b) if !b.url_table.is_empty() => decode_url(&b.url_table) != desired.website_url,
        _ => !desired.website_url.is_empty(),
    };
    if url_changed {
        let bytes = encode_url(&desired.website_url).map_err(|e| vec![e.to_string()])?;
        let mut off = 0;
        while off < bytes.len() {
            let end = (off + CHUNK_DATA).min(bytes.len());
            p.push(protocol::write_url_chunk(off as u16, &bytes[off..end]));
            off = end;
        }
    }
    Ok(p)
}

/// Send a plan. Stops at the first error.
pub fn execute(t: &mut dyn Transport, plan: &Plan, mut progress: impl FnMut(usize, usize)) -> Result<()> {
    let n = plan.frames.len();
    for (i, f) in plan.frames.iter().enumerate() {
        t.transfer(&f.frame)?;
        progress(i + 1, n);
    }
    Ok(())
}

/// Re-read and list every difference from `desired`.
pub fn verify(t: &mut dyn Transport, desired: &DeviceConfig) -> Result<(Snapshot, Vec<String>)> {
    let snap = read_snapshot(t, ReadParts::ALL)?;
    let mut diffs = Vec::new();
    for ctl in CONTROLS.iter() {
        let want = desired.action(ctl.index);
        let have = snap.config.action(ctl.index);
        if want.to_entry() != have.to_entry() {
            diffs.push(format!("{}: wanted {}, keypad has {}", ctl.name, want.describe(), have.describe()));
        }
    }
    if snap.config.lighting != desired.lighting && snap.light_block != desired.lighting.to_block() {
        diffs.push(format!(
            "lighting: wanted [{}], keypad has [{}]",
            protocol::hex(&desired.lighting.to_block()),
            protocol::hex(&snap.light_block)
        ));
    }
    for i in 0..6 {
        if !snap.rgb_table.is_empty() && snap.config.key_colors[i] != desired.key_colors[i] {
            diffs.push(format!("Key {} colour differs", i + 1));
        }
    }
    if !snap.macro_table.is_empty() && snap.config.macros != desired.macros {
        let bad: Vec<String> =
            (0..MACRO_SLOTS).filter(|&i| snap.config.macros[i] != desired.macros[i]).map(|i| format!("M{i}")).collect();
        diffs.push(format!("macros differ: {}", bad.join(", ")));
    }
    if !snap.url_table.is_empty() && snap.config.website_url != desired.website_url {
        diffs.push(format!("URL: wanted {:?}, keypad has {:?}", desired.website_url, snap.config.website_url));
    }
    for u in &snap.unavailable {
        t.note(format!("not verified (could not read back): {u}"));
    }
    Ok((snap, diffs))
}

/// Factory reset. `confirm` must be exactly "RESET".
pub fn factory_reset(t: &mut dyn Transport, confirm: &str) -> Result<()> {
    if confirm != "RESET" {
        return Err(Error::Blocked("factory reset needs the confirmation text RESET".into()));
    }
    t.allow_destructive_once();
    t.transfer(&protocol::factory_reset())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::OfflineTransport;

    fn snapshot_of(c: &DeviceConfig) -> Snapshot {
        let mut entries = vec![[0u8; 4]; KEY_TABLE_LEN];
        for k in &c.keys {
            entries[k.index as usize] = k.action.to_entry();
        }
        let mut rgb = vec![0u8; RGB_TABLE_BYTES];
        for i in 0..6 {
            rgb[3 * i..3 * i + 3].copy_from_slice(&c.key_colors[i]);
        }
        let mut url = vec![0u8; URL_TABLE_BYTES];
        let u = encode_url(&c.website_url).unwrap();
        url[..u.len()].copy_from_slice(&u);
        Snapshot {
            info: DeviceInfo::default(),
            key_entries: entries,
            light_block: c.lighting.to_block(),
            rgb_table: rgb,
            macro_table: encode_macro_table(&c.macros).unwrap(),
            url_table: url,
            config: c.clone(),
            unavailable: Vec::new(),
        }
    }

    #[test]
    fn no_changes_means_no_frames() {
        let mut c = DeviceConfig::default();
        c.set_action(0, KeyAction::Media { usage: 0xCD });
        c.macros[1].steps = Macro::keystroke_steps(0, 4, 10);
        c.website_url = "https://a.b".into();
        c.set_action(1, KeyAction::Website);
        let snap = snapshot_of(&c);
        let p = plan(Some(&snap), &c).unwrap();
        assert!(p.is_empty(), "{}", p.dump());
    }

    #[test]
    fn single_change_single_frame() {
        let c = DeviceConfig::default();
        let snap = snapshot_of(&c);
        let mut d = c.clone();
        d.set_action(20, KeyAction::Media { usage: 0xE9 });
        let p = plan(Some(&snap), &d).unwrap();
        assert_eq!(p.frames.len(), 1);
        assert_eq!(&p.frames[0].frame.0[..12], &[6, 0x10, 7, 80, 0, 0, 0, 0, 0x30, 0xE9, 0, 0]);
    }

    #[test]
    fn full_plan_runs_offline_and_is_allowed() {
        let mut c = DeviceConfig::default();
        c.macros[0].steps = Macro::keystroke_steps(crate::keycodes::MOD_LWIN, 0x15, 10);
        let p = plan(None, &c).unwrap();
        // 12 keys + light + 6 colours + 70 macro chunks (no URL)
        assert_eq!(p.frames.len(), 12 + 1 + 6 + 70);
        let mut t = OfflineTransport::default();
        execute(&mut t, &p, |_, _| {}).unwrap();
        assert!(p.frames.iter().all(|f| protocol::classify(&f.frame) == Ok(protocol::Access::Write)));
    }

    #[test]
    fn unreadable_parts_are_not_rewritten() {
        let c = DeviceConfig::default();
        let mut snap = snapshot_of(&c);
        snap.rgb_table.clear();
        snap.macro_table.clear();
        snap.url_table.clear();
        assert!(plan(Some(&snap), &c).unwrap().is_empty());
        let mut d = c.clone();
        d.macros[0].steps = Macro::keystroke_steps(0, 4, 10);
        assert_eq!(plan(Some(&snap), &d).unwrap().frames.len(), 70);
    }

    #[test]
    fn invalid_config_is_rejected() {
        let mut c = DeviceConfig::default();
        c.set_action(0, KeyAction::Website);
        assert!(plan(None, &c).is_err());
    }
}
