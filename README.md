# MiniKeyboardCfg

A small, offline replacement for the vendor configurator of the **SIDE-KEYBOARD mini keypad**
(USB `VID 6D83 / PID DCFA`: 2×3 keys and two push-knobs with RGB lighting).

It is a single portable `.exe` written in pure Rust with a native egui interface. It talks
to the keypad directly over USB HID. There is no browser, WebView, installer, driver,
telemetry or network code.

<p align="center">
  <img src="docs/images/MiniKeyboardCfg.jpeg" width="160" alt="MiniKeyboardCfg logo: a cartoon keypad with a gear">
</p>
<p align="center">
  <img src="docs/images/Photo.jpg" width="49%" alt="The SIDE-KEYBOARD mini keypad: six keys and two knobs with RGB lighting">
  <img src="docs/images/Screenshot.png" width="49%" alt="MiniKeyboardCfg Button page showing the keypad layout and the key picker">
</p>
<p align="center"><em>The keypad, and the MiniKeyboardCfg Button page.</em></p>

## Features
- **Key and knob mapping:** keyboard keys and combos, media keys, mouse buttons, wheel and
  cursor movement, system keys (Power, Sleep, Wakeup), keypad functions, macros and "open website".
- **Lighting:** Off, Static, Breath, TrigSingle, Spectrum and UserLight (per-key colours),
  with brightness, speed and colour.
- **Macros:** 16 slots with live keyboard recording, manual steps, per-step delays and loop modes.
- **Profiles:** saved as plain JSON files next to the exe.
- **Safe writes:** dry run is on by default and shows every outgoing 64-byte packet. Only
  changed settings are written, and everything is read back to verify.
- **Command-line tool `mkcfg`:** `list`, `probe`, `diag`, `dump`, `plan` and `apply` for
  backups, diagnostics and scripted configuration.

## Safety
Every packet passes a hard allow-list before it reaches the device. The vendor's
firmware-update and bootloader commands can never be sent. Factory reset requires typing
`RESET`. Only the keypad's vendor configuration interface (usage page `0xFF00`) is ever opened.

## Status
Tested on Windows 10 x64 with keypad firmware 0x0065. The protocol is documented in
[SPEC.md](SPEC.md).

## Build (Windows 10/11 x64)

Requirements: `rustup` (stable, MSVC toolchain) and the MSVC Build Tools.
The Windows SDK component, which provides `rc.exe`, embeds the program icon `assets/MiniKeyboardCfg.ico`. If it's missing, the build still succeeds and prints a warning.

```bat
cd D:\Claude\MiniKeyboard_Driver
cargo build --release
```

Output:

| File | What |
|---|---|
| `target\release\MiniKeyboardCfg.exe` | The GUI app (no console window) |
| `target\release\mkcfg.exe` | Console tool for probing, dumping and dry-runs |

Both are standalone. Copy them anywhere, for example to a USB stick. Profiles are stored in a `profiles\` folder next to the exe.
The first build downloads crates from crates.io; after that it builds offline (`cargo build --release --offline`).

## First run: read-only checks (recommended)

```bat
target\release\mkcfg.exe list      :: shows every HID collection of 6D83:DCFA; expect one [CONFIG] at usage page FF00/0002
target\release\mkcfg.exe probe     :: READ-ONLY: device info, key table, lighting
target\release\mkcfg.exe diag      :: READ-ONLY: sends each read command once and prints the raw replies
target\release\mkcfg.exe dump --out profiles\backup.json   :: READ-ONLY: full backup incl. macros, URL, colours
```

`probe` also asks you to turn knob 2 clockwise. If the action that fires matches **"Knob 2 counter-clockwise"**, tick *Setting → Swap knob rotation labels* in the app. This only changes which picture label edits which slot.

Keep `backup.json`. *Setting → Load* followed by *Apply* restores it.

## Using the app

1. Start `MiniKeyboardCfg.exe`. It connects and **reads** the keypad (read-only) on startup.
2. **Button page:** click a key or knob label on the picture, then pick an action from Basic, Media, Mouse, Shortcut, Custom, Macro or Website. Changed controls get an orange outline.
3. **Lighting page:** choose an effect (Light Off, Static, Breath, TrigSingle, Spectrum, UserLight) and set Monochrome, brightness, speed and colour. For UserLight, click a key on the picture and set its colour.
4. **Macro page:** 16 slots (M0–M15). You can record from the keyboard, add keystrokes, mouse clicks and scrolls, and reorder or edit delays. To use a macro, assign it to a key on *Button → Macro* with a loop mode.
5. **Dry run** is **on** by default. The top button then reads *Preview N frame(s)*, and clicking it shows every outgoing 64-byte frame on the *Log / Packets* page. **Nothing is sent.**
6. To write, untick **Dry run** and click **Apply to Keyboard (N)**, then confirm. Only changed entries are sent. Afterwards the app reads everything back and reports any difference.
7. **Setting page:** save or load profiles (local JSON), see device and firmware info, and restore factory values (requires typing `RESET`).

## Console dry-run and apply

```bat
mkcfg template --out profiles\example.json     :: example profile
mkcfg plan profiles\example.json               :: reads keypad (read-only), prints the exact frames
mkcfg plan profiles\example.json --offline     :: same, without a keypad (full write)
mkcfg apply profiles\example.json              :: still a dry run
mkcfg apply profiles\example.json --send       :: writes, then verifies by read-back
```

Add `--log` to see every TX/RX report.

## Safety design

- Only `VID 6D83 / PID DCFA` is opened, and only its vendor collection (usage page `0xFF00`, usage `0x0002`). The keyboard, mouse and consumer collections are never written to.
- Every frame passes a **hard allow-list** (`src/protocol.rs::classify`): command `0x06` with sub-commands `05 08 0A 0B 0C 0D 0F 10 13 14 40 41` only. The vendor's firmware-update (`0x55`) and bootloader (`0x5A`) commands are refused, along with anything unknown. This applies in dry-run mode too.
- Destructive frames (`06 0F FF` factory reset, `06 0F 04` macro clear) need a one-shot explicit permission, plus the typed `RESET` in the app or `--send --confirm RESET` on the CLI.
- Dry run is the default. Writes go to the keypad's flash only on *Apply* with Dry run off, after a confirmation dialog.
- Single profile / layer 0 only: the profile-switch command (`0xFB`) is not used.

## Known limitations / to verify on hardware

- **Knob direction labels:** confirmed correct on firmware 0x0065 (17/20 = clockwise).
- **Macros:** the encoding mirrors the vendor tool exactly. An open-source project reported that its own differing encoding didn't run on a sibling device, so test one macro first.
- **Mouse Forward/Backward** codes follow the vendor key palette (`0x10` / `0x08`). Swap them if they're reversed on your unit.
- **Website URL:** the keypad stores HID key codes, not text, so only `a–z 0–9 . / : - =` are allowed (127 characters max).
- **Website URL read-back:** firmware 0x0065 doesn't answer the URL-table read (`06 41`). Writing the URL still works, but it can't be verified by read-back.
- **Optional tables:** if the keypad doesn't answer the per-key colour, macro or URL read, that part is marked *not readable*. It starts at defaults in the editor and is written only if you change it. `mkcfg diag` shows which reads are answered.
- **Recorder:** the Windows key and mouse buttons can't be captured live. Add them with *Add steps*.

## Project layout

```
src/protocol.rs   frame builders, allow-list, reply parsing, packet decoder
src/model.rs      key actions, lighting, macro table, URL table, profile JSON
src/keycodes.rs   HID / consumer / vendor code tables
src/device.rs     hidapi enumeration + transport (live / dry-run / offline)
src/ops.rs        read snapshot, diff plan, execute, verify, factory reset
src/bin/mkcfg.rs  console tool
src/gui/          egui app (worker thread owns the HID device)
SPEC.md           protocol specification (Phase 1)
build.rs          embeds the icon (Windows resource) + decodes it for the title bar
assets/           MiniKeyboardCfg.ico, MiniKeyboardCfg.rc
docs/images/      README images (metadata stripped)
```

`cargo test` runs the byte-level encoding tests; no device is needed.

## Credits
The protocol was worked out by reading the vendor's public WebHID configurator, and
cross-checked against the notes of [knurl](https://github.com/dozzenn/knurl) and
[MacroPad](https://github.com/ysalitrynskyi/MacroPad). No code was copied from either project.

Not affiliated with the keypad's manufacturer.

## License
MIT — see [LICENSE](LICENSE).
