//! mkcfg — console companion to MiniKeyboardCfg.
//!
//!   mkcfg list                          List the keypad's HID collections (opens nothing)
//!   mkcfg probe                         READ-ONLY: device info, key table, lighting
//!   mkcfg diag                          READ-ONLY: send each read command once, print raw replies
//!   mkcfg dump [--out FILE.json]        READ-ONLY: everything, optionally saved as a profile
//!   mkcfg template [--out FILE.json]    Write an example profile (no device needed)
//!   mkcfg plan FILE.json [--offline]    DRY-RUN: show every frame that apply would send
//!   mkcfg apply FILE.json [--send]      Without --send: same as plan. With --send: write + verify
//!   mkcfg factory-reset --send --confirm RESET
//!
//! Add --log to any command to print the raw TX/RX frames.

use minikb::device::{self, HidTransport, OfflineTransport, Transport};
use minikb::keycodes::*;
use minikb::model::*;
use minikb::ops::{self, ReadParts};
use minikb::protocol;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "mkcfg {} — 6D83:DCFA keypad tool (offline, USB HID only)\n\n\
         USAGE:\n  \
         mkcfg list\n  \
         mkcfg probe [--log]\n  \
         mkcfg diag\n  \
         mkcfg dump [--out FILE.json] [--log]\n  \
         mkcfg template [--out FILE.json]\n  \
         mkcfg plan FILE.json [--offline]\n  \
         mkcfg apply FILE.json [--send] [--log]\n  \
         mkcfg factory-reset --send --confirm RESET\n\n\
         Nothing is ever written unless --send is given.",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::from(2)
}

struct Args {
    cmd: String,
    file: Option<String>,
    out: Option<String>,
    send: bool,
    offline: bool,
    log: bool,
    confirm: Option<String>,
}

fn parse() -> Option<Args> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next()?;
    let mut a = Args { cmd, file: None, out: None, send: false, offline: false, log: false, confirm: None };
    while let Some(x) = it.next() {
        match x.as_str() {
            "--send" => a.send = true,
            "--offline" => a.offline = true,
            "--log" => a.log = true,
            "--out" => a.out = Some(it.next()?),
            "--confirm" => a.confirm = Some(it.next()?),
            s if s.starts_with("--") => {
                eprintln!("unknown option {s}");
                return None;
            }
            s => a.file = Some(s.to_string()),
        }
    }
    Some(a)
}

fn print_log(t: &mut dyn Transport, show: bool) {
    let log = t.take_log();
    if show {
        for l in log {
            println!("{l}");
        }
    }
}

fn open(dry_run: bool) -> Result<HidTransport, String> {
    let api = device::new_api().map_err(|e| e.to_string())?;
    HidTransport::open(&api, dry_run).map_err(|e| e.to_string())
}

fn print_keys(c: &DeviceConfig, raw: Option<&[[u8; 4]]>) {
    println!("\nKey table (layer 0):");
    for ctl in CONTROLS.iter() {
        let a = c.action(ctl.index);
        let bytes = raw
            .and_then(|r| r.get(ctl.index as usize))
            .map(|e| protocol::hex(e))
            .unwrap_or_else(|| protocol::hex(&a.to_entry()));
        println!("  [{:2}] {:<26} {}   {}", ctl.index, ctl.name, bytes, a.describe());
    }
}

fn print_info(i: &protocol::DeviceInfo) {
    println!("Device info:");
    println!("  pid        {:04X}", i.pid);
    println!("  firmware   {:04X}   protocol {:04X}", i.firmware, i.protocol_version);
    println!("  profiles   {} (current {})", i.profile_count, i.profile);
    println!("  layers     {} (current {})", i.layer_count, i.layer);
    if !i.serial.is_empty() {
        println!("  serial     {}", i.serial);
    }
    println!("  raw        {}", i.raw);
}

fn cmd_list() -> Result<(), String> {
    let api = device::new_api().map_err(|e| e.to_string())?;
    let all = device::enumerate(&api);
    if all.is_empty() {
        return Err(format!("no HID device with VID {:04X} PID {:04X}", protocol::VID, protocol::PID));
    }
    for i in &all {
        println!("{}  product={:?} release={:04X}", i.summary(), i.product, i.release);
    }
    let n = all.iter().filter(|i| i.is_config()).count();
    println!("\n{n} configuration interface(s) found (usage page FF00, usage 0002).");
    Ok(())
}

fn cmd_probe(log: bool) -> Result<(), String> {
    let mut t = open(true)?;
    println!("Opened {}\n(read-only: no write frames are sent)\n", t.info.summary());
    let r = ops::read_snapshot(&mut t, ReadParts::BASIC);
    print_log(&mut t, log);
    let s = r.map_err(|e| e.to_string())?;
    print_info(&s.info);
    print_keys(&s.config, Some(&s.key_entries));
    println!(
        "\nUnused slots 6..15: {}",
        (6..16).map(|i| protocol::hex(&s.key_entries[i])).collect::<Vec<_>>().join(" | ")
    );
    println!("\nLighting: {}\n  raw [{}]", s.config.lighting.describe(), protocol::hex(&s.light_block));
    println!(
        "\nKnob direction check: turn knob 2 clockwise and note what happens.\n  \
         It should match the entry shown for index 20 (\"Knob 2 clockwise\").\n  \
         If it matches index 21 instead, tick \"Swap knob rotation labels\" in the app."
    );
    Ok(())
}

fn cmd_dump(out: Option<String>, log: bool) -> Result<(), String> {
    let mut t = open(true)?;
    println!("Opened {} (read-only)\n", t.info.summary());
    let r = ops::read_snapshot(&mut t, ReadParts::ALL);
    print_log(&mut t, log);
    let s = r.map_err(|e| e.to_string())?;
    print_info(&s.info);
    print_keys(&s.config, Some(&s.key_entries));
    println!("\nLighting: {}", s.config.lighting.describe());
    println!(
        "Key colours: {}",
        s.config
            .key_colors
            .iter()
            .map(|c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
            .collect::<Vec<_>>()
            .join(" ")
    );
    println!("Website URL: {:?}", s.config.website_url);
    println!("\nMacros:");
    for (i, m) in s.config.macros.iter().enumerate() {
        if m.steps.is_empty() {
            continue;
        }
        println!("  M{i}: {} steps", m.steps.len());
        for st in &m.steps {
            println!(
                "      {:<8} {:<16} {:<7} {} ms",
                st.kind.label(),
                st.describe_code(),
                if st.press { "press" } else { "release" },
                st.delay_ms
            );
        }
    }
    if !s.macro_table.is_empty() {
        println!("\nRaw macro header: {}", protocol::hex(&s.macro_table[..64.min(s.macro_table.len())]));
    }
    for u in &s.unavailable {
        println!("NOTE: not readable on this keypad: {u}");
    }
    if let Some(path) = out {
        std::fs::write(&path, s.config.to_json()).map_err(|e| format!("{path}: {e}"))?;
        println!("\nSaved profile to {path}");
    }
    Ok(())
}

/// Send every read command once and show exactly what comes back.
fn cmd_diag() -> Result<(), String> {
    let mut t = open(true)?;
    println!("Opened {}\n(read-only: each read command is sent once)\n", t.info.summary());
    let tests: Vec<(&str, protocol::Frame)> = vec![
        ("device info      06 05", protocol::device_info()),
        ("key table 0..56  06 08", protocol::read_keys_block(0, LAYER)),
        ("key table 56..   06 08", protocol::read_keys_block(56, LAYER)),
        ("backlight        06 0A", protocol::read_light()),
        ("per-key RGB      06 13", protocol::read_rgb_block(0)),
        ("macro table      06 0C", protocol::read_macro(0, 56)),
        ("URL table        06 41", protocol::read_url(0, 56)),
    ];
    for (name, f) in tests {
        let started = std::time::Instant::now();
        let r = t.transfer(&f);
        let ms = started.elapsed().as_millis();
        match r {
            Ok(rep) => println!(
                "OK      {name}  ({ms} ms)\n        sent  {}\n        reply {}",
                f.hex_trimmed(),
                protocol::hex_trimmed(&rep)
            ),
            Err(e) => println!("FAILED  {name}  ({ms} ms): {e}\n        sent  {}", f.hex_trimmed()),
        }
        for l in t.take_log() {
            if l.direction == device::Direction::In && l.text != "reply" {
                println!("        {}: {}", l.text, l.hex);
            }
        }
    }
    Ok(())
}

fn example_profile() -> DeviceConfig {
    let mut c = DeviceConfig::default();
    c.set_action(0, KeyAction::Key { modifiers: MOD_LWIN, usage: 0x07 });
    c.set_action(1, KeyAction::Media { usage: 0x0227 });
    c.set_action(2, KeyAction::System { code: 2 });
    c.set_action(3, KeyAction::Key { modifiers: 0, usage: 0x50 });
    c.set_action(4, KeyAction::Mouse { buttons: MOUSE_MIDDLE, wheel: 0 });
    c.set_action(5, KeyAction::Key { modifiers: 0, usage: 0x4F });
    c.set_action(16, KeyAction::Media { usage: 0x00CD });
    c.set_action(17, KeyAction::Mouse { buttons: 0, wheel: 1 });
    c.set_action(18, KeyAction::Mouse { buttons: 0, wheel: -1 });
    c.set_action(19, KeyAction::Media { usage: 0x00E2 });
    c.set_action(20, KeyAction::Media { usage: 0x00E9 });
    c.set_action(21, KeyAction::Media { usage: 0x00EA });
    c.lighting = Lighting {
        mode: 4,
        brightness: 4,
        speed: 2,
        direction: 0,
        monochrome: false,
        hue: 0,
        saturation: 255,
        value: 255,
    };
    c
}

fn load(path: &str) -> Result<DeviceConfig, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    DeviceConfig::from_json(&s).map_err(|e| format!("{path}: {e}"))
}

fn cmd_plan_apply(file: &str, send: bool, offline: bool, log: bool) -> Result<(), String> {
    let desired = load(file)?;
    let mut owned_hid;
    let mut owned_off = OfflineTransport::default();
    let t: &mut dyn Transport = if offline {
        &mut owned_off
    } else {
        match open(!send) {
            Ok(h) => {
                owned_hid = h;
                &mut owned_hid
            }
            Err(e) if !send => {
                println!("# No device ({e}); planning offline.");
                &mut owned_off
            }
            Err(e) => return Err(e),
        }
    };

    let baseline = if t.has_device() {
        println!("# Reading current configuration (read-only)…");
        let r = ops::read_snapshot(t, ReadParts::ALL);
        print_log(t, log);
        Some(r.map_err(|e| e.to_string())?)
    } else {
        None
    };

    let plan = ops::plan(baseline.as_ref(), &desired).map_err(|e| e.join("\n"))?;
    println!("{}", plan.dump());
    println!("# {} frame(s).", plan.frames.len());

    if !send {
        println!("# DRY-RUN: nothing was sent. Re-run with `apply {file} --send` to write.");
        return Ok(());
    }
    if plan.is_empty() {
        return Ok(());
    }
    t.set_dry_run(false);
    println!("# Sending…");
    let r = ops::execute(t, &plan, |i, n| {
        if i == n || i % 10 == 0 {
            println!("#   {i}/{n}");
        }
    });
    print_log(t, log);
    r.map_err(|e| e.to_string())?;
    println!("# Verifying (read-back)…");
    let (_, diffs) = ops::verify(t, &desired).map_err(|e| e.to_string())?;
    print_log(t, log);
    if diffs.is_empty() {
        println!("# OK: keypad matches the profile.");
        Ok(())
    } else {
        Err(format!("read-back differs:\n  {}", diffs.join("\n  ")))
    }
}

fn cmd_factory_reset(send: bool, confirm: Option<String>, log: bool) -> Result<(), String> {
    if !send || confirm.as_deref() != Some("RESET") {
        return Err("factory reset needs both --send and --confirm RESET".into());
    }
    let mut t = open(false)?;
    let r = ops::factory_reset(&mut t, "RESET");
    print_log(&mut t, log);
    r.map_err(|e| e.to_string())?;
    println!("Factory reset sent.");
    Ok(())
}

fn main() -> ExitCode {
    let Some(a) = parse() else { return usage() };
    let r = match a.cmd.as_str() {
        "list" => cmd_list(),
        "probe" => cmd_probe(a.log),
        "diag" => cmd_diag(),
        "dump" => cmd_dump(a.out, a.log),
        "template" => {
            let json = example_profile().to_json();
            match a.out {
                Some(p) => std::fs::write(&p, json).map(|_| println!("Wrote {p}")).map_err(|e| e.to_string()),
                None => {
                    println!("{json}");
                    Ok(())
                }
            }
        }
        "plan" => match a.file {
            Some(f) => cmd_plan_apply(&f, false, a.offline, a.log),
            None => return usage(),
        },
        "apply" => match a.file {
            Some(f) => cmd_plan_apply(&f, a.send, a.offline, a.log),
            None => return usage(),
        },
        "factory-reset" => cmd_factory_reset(a.send, a.confirm, a.log),
        _ => return usage(),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
