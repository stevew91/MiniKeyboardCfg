//! Build script:
//! 1. On Windows, compiles assets/MiniKeyboardCfg.rc so the .exe files carry
//!    the program icon (Explorer, taskbar, Alt+Tab).
//! 2. Decodes the 128×128 image from assets/MiniKeyboardCfg.ico into raw RGBA
//!    for the window's title-bar icon, so the .ico stays the single source.
//!
//! Runs locally only: no downloads, no network.

use std::path::PathBuf;

const ICO: &str = "assets/MiniKeyboardCfg.ico";
const RC: &str = "assets/MiniKeyboardCfg.rc";

fn main() {
    println!("cargo:rerun-if-changed={ICO}");
    println!("cargo:rerun-if-changed={RC}");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let (w, h, rgba) = match std::fs::read(ICO).ok().and_then(|d| ico_to_rgba(&d, 128)) {
        Some(x) => x,
        None => {
            println!("cargo:warning=could not decode {ICO}; window will use the default icon");
            (0, 0, Vec::new())
        }
    };
    std::fs::write(out.join("window_icon.rgba"), &rgba).unwrap();
    std::fs::write(out.join("window_icon_size.rs"), format!("({w}u32, {h}u32)")).unwrap();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match embed_resource::compile(RC, embed_resource::NONE) {
            embed_resource::CompilationResult::Ok | embed_resource::CompilationResult::NotWindows => {}
            other => println!(
                "cargo:warning=program icon NOT embedded in the .exe ({other}). \
                 Install the Windows SDK component of the MSVC Build Tools to get rc.exe."
            ),
        }
    }
}

/// Pick the 32-bit BMP entry closest to `want` px and convert it to top-down RGBA.
fn ico_to_rgba(d: &[u8], want: u32) -> Option<(u32, u32, Vec<u8>)> {
    let u16le = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as u32;
    let u32le = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
    if d.len() < 6 || u16le(2) != 1 {
        return None;
    }
    let count = u16le(4) as usize;
    let mut best: Option<(u32, usize)> = None;
    for i in 0..count {
        let e = 6 + 16 * i;
        if e + 16 > d.len() {
            return None;
        }
        let size = if d[e] == 0 { 256 } else { d[e] as u32 };
        let off = u32le(e + 12) as usize;
        let is_png = d.get(off..off + 4) == Some(b"\x89PNG");
        if !is_png && u16le(e + 6) == 32 {
            let score = size.abs_diff(want);
            if best.map(|(s, _)| score < s).unwrap_or(true) {
                best = Some((score, off));
            }
        }
    }
    let (_, off) = best?;
    // BITMAPINFOHEADER
    let w = u32le(off + 4);
    let h = u32le(off + 8) / 2; // height covers XOR + AND masks
    if u16le(off + 14) != 32 || w == 0 || h == 0 {
        return None;
    }
    let pixels = off + u32le(off) as usize;
    let row = (w * 4) as usize;
    if pixels + row * h as usize > d.len() {
        return None;
    }
    let mut rgba = Vec::with_capacity(row * h as usize);
    for y in (0..h as usize).rev() {
        for x in 0..w as usize {
            let p = pixels + y * row + x * 4;
            rgba.extend_from_slice(&[d[p + 2], d[p + 1], d[p], d[p + 3]]);
        }
    }
    Some((w, h, rgba))
}
