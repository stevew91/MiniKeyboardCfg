# MiniKeyboardCfg — USB HID Protocol Spec (Phase 1)

Target: SIDE-KEYBOARD-style mini keypad, **VID `0x6D83` / PID `0xDCFA`** — 6 keys, 2 push-knobs, RGB, 3 profiles, 16 macro slots.

Status: **reviewed.** Your answers are recorded in §11. Implemented in `src/protocol.rs`.

---

## 0. Sources and confidence

| Tag | Source | How it was used |
|---|---|---|
| **[V]** | Vendor WebHID configurator at `www.huali-tech.com` (Next.js bundle `app/page-d873a0b43e811175.js` and device file `6d83_dcfa.json`, chunk `8497`) | Read statically in a browser tab. No device was connected and no WebHID call was made. **This is the main source.** |
| **[K]** | `dozzenn/knurl` (macOS, GPL-3.0). Its notes are verified on real hardware `6D7B:DCFA`, a sibling of your device. | Cross-check only. No code copied. |
| **[M]** | `ysalitrynskyi/MacroPad` v1.1 (Windows, GPL-3.0). Has a WebHub transport for `6D7B:DCFA`. | Cross-check only. No code copied. |
| **[S]** | Your screenshots in `D:\Claude\MiniKeyboard_Driver` | UI → protocol mapping |

The fallback (static inspection of `SDTech Options Setup 1.0.3.exe`) **was not needed**. The installer was not opened, read or run.

Confidence: ✅ confirmed in vendor code *and* matches hardware-verified notes. 🟡 confirmed in vendor code only. ⚠️ sources disagree or it is unknown, so it must be checked on hardware (see §9).

---

## 1. Transport

| Item | Value | Conf. |
|---|---|---|
| Config interface selector | **Usage Page `0xFF00`, Usage `0x0002`**. The vendor's `requestDevice` filter has the exact entry `{vendorId:28035 (0x6D83), productId:56570 (0xDCFA), usagePage:65280, usage:2}`. | ✅ [V] |
| Expected interface | `MI_02`. Sibling `6D7B:DCFA` uses interface 2 [K][M]. **Select by usage page/usage, not by interface number.** | 🟡 |
| `MI_00` (COL03/04/05), `MI_01` | Standard keyboard / consumer / mouse collections. **Never write to them.** | ✅ |
| Report ID | **None, so 0**. The vendor calls `sendReport(0, data)`. | ✅ [V][K] |
| Report type | **Output report** (interrupt OUT). It is *not* a feature report. Replies arrive as **input reports**. | ✅ [V][M] |
| Payload length | **64 bytes**, zero-padded. With hidapi, write **65 bytes** (`[0x00] + 64`). `read()` returns 64 bytes with no report-ID prefix. | ✅ |
| Flow control | Strict request → reply, one frame in flight. The vendor serialises everything through one queue and reads a reply after every command. The firmware stops accepting frames until the previous reply is read [M]. | ✅ |
| Before each request | Drain or ignore stale input reports. The device also pushes unsolicited `AA FA …` light-status reports, for example after an on-keyboard brightness key. | ✅ [V][M] |

### 1.1 Request frame (64 bytes)

```
byte 0     : CMD      (0x06 = "device data" for everything we use)
byte 1     : SUB      sub-command
byte 2..   : sub-command arguments, zero-padded to 64
```

### 1.2 Reply frame (64 bytes)

```
byte 0 : 0xAA          reply marker
byte 1 : SUB echo      (exception: SUB 0x08 is answered with 0x07)
byte 2 : length
byte 3 : offset lo     (echoed for table reads/writes)
byte 4 : offset hi
byte 5..  : payload for config/backlight replies
byte 8..  : data for 56-byte table-block reads
```

Match a reply by `[0]==0xAA`, `[1]==expected SUB`, and an echoed offset for table operations. Timeout is about 1000 ms.

---

## 2. Command table (CMD `0x06`)

Offsets are 16-bit little-endian (`lo, hi`). `L` = layer byte.

| SUB | Name | Request bytes (after `06`) | Reply | Use in app | Conf. |
|---|---|---|---|---|---|
| `0x05` | Get device info | `05` | `AA 05 len …` → §3 | Read-only | ✅ |
| `0x07` | Read raw key table (all) | `07 38 offLo offHi` (offsets 0…575, step 56) | data from byte 8 | Read-only (optional) | 🟡 |
| `0x08` | Read key table block | `08 3A offLo offHi 00 L` | `AA 07 …`, data from byte 8 (56 B) | Read-only | ✅ |
| `0x09` | Write key table block | `09 len offLo offHi 00 L 00 <56 B data>`; `len` = `0x3B`, or `bytes+3` on the last partial block | ack | Write | 🟡 |
| `0x10` | Write one key | `10 07 offLo offHi 00 L 00 TYPE C1 C2 C3`, offset = `4 × keyIndex` | ack, offset echoed | **Write (preferred)** | ✅ |
| `0x0A` | Read backlight | `0A` | `AA 0A …`, 11 bytes at `[5..16)` → §6 | Read-only | ✅ |
| `0x0B` | Write backlight | `0B 0B 00 00 <11 B block>` | ack | Write | ✅ |
| `0x16` | Prepare effect change | `16 00 00 00 01 00 MODE` | backlight block at `[5..16)` | The vendor sends it before `0x0B` when the user picks an effect. Semantics unknown, so it is **not used**; the app reads `0A`, modifies fields and writes `0B` instead. Not on the allow-list. | ⚠️ |
| `0x0C` | Read macro table | `0C len offLo offHi` (len ≤ 56, 0…4095) | data from byte 8 | Read-only | ✅ |
| `0x0D` | Write macro table | `0D len offLo offHi <≤59 B data>` (data from byte 5) | ack | Write | ✅ |
| `0x12` | Write per-key RGB block | `12 len offLo offHi 00 00 00 <56 B>`, 3 bytes (R,G,B) per key index | ack | Not used (per-key `0x14` instead) | 🟡 |
| `0x13` | Read per-key RGB block | `13 3A offLo offHi` | data from byte 8 | Read-only | 🟡 |
| `0x14` | Write one key's RGB | `14 03 offLo offHi 00 00 00 R G B`, offset = `3 × keyIndex` | ack | Write (UserLight only) | 🟡 (seen on hardware for `6D7D:DCFC`) |
| `0x40` | Write URL table | `40 len offLo offHi <≤59 B>` (128 B total) | ack | Write (v1, §11) | 🟡 |
| `0x41` | Read URL table | `41 len offLo offHi` | data from byte 8 | Read-only | 🟡 |
| `0xFB` | Select active profile | `FB n` (0…profileCnt-1) | ack | **Not used** (single profile, §11). Not on the allow-list. | ✅ |
| `0xFC` | Set auto-sleep time | `FC 02 00 00 secLo secHi` | ack | **Excluded** (wireless models) | 🟡 |
| `0x0F` | Reset | `0F 04` = clear macros; `0F FF` = factory reset | ack | Write, **behind a confirmation dialog** | ✅ |

### 2.1 🚫 Forbidden: never sent by this app

These come from the vendor's firmware-update path. Sending them can brick the device or drop it into its bootloader.

| CMD | Bytes | Vendor meaning |
|---|---|---|
| `0x5A` | `5A A0` | Jump to IAP/bootloader (`goToIAP`, `startUpdateForArtery`) |
| `0x55` | `55 FF 00 00` / `55 FF 01 00` / `55 FF 02 04 …` / `55 FF 04 00` / `55 FF 05 01 01` | Start update / connect bootloader / write ROM / check ROM / end update |
| raw `sendData` | arbitrary first byte | ROM chunk upload |

The packet builder will contain a **hard allow-list**: CMD must be `0x06` and SUB must be in `{05,07,08,09,0A,0B,0C,0D,0F,10,12,13,14,16,FB}`. Anything else is rejected at build time, in dry-run as well. Command sweeping/fuzzing is never done.

The device JSON also names a firmware URL (`…/sidehub/firmware/101/K6HUBUD_V101.zip`). The app ignores it and has no network code.

---

## 3. Device info (`06 05`)

Reply `r`: `r[2]` = length, fields `l = r[5..43]`, u16 little-endian.

| Field | Bytes | Notes |
|---|---|---|
| protocol version | `l[0..2]` | |
| pid | `l[2..4]` | Should read `0xDCFA` |
| firmware | `l[4..6]` | Device JSON lists `fw_version: 101` |
| workMode, linkStatus | `l[6]`, `l[7]` | |
| battery, charging | `l[8]`, `l[9]` | Wired device, expect 0 |
| **profileCnt, profile** | `l[10]`, `l[11]` | Expect 3 (UI shows Profile1–3) |
| **layerCnt, layer** | `l[12]`, `l[13]` | UI shows "Main Layer" only |
| autoSleepTime | `l[14..16]` | Only if `len ≥ 16` |
| serial (ASCII) | `r[21..43]` | Only if `len ≥ 40`, NULs skipped |

The "Software version" field on the Settings page is filled from here.

---

## 4. Key table

### 4.1 Layout for `6D83:DCFA` (from the vendor `6d83_dcfa.json`)

`key_index_max = 22`, so 22 entries × 4 bytes = 88 bytes, which is 2 blocks of 56.

| Control | Table index | Conf. |
|---|---|---|
| Key row 1: K1, K2, K3 (left→right) | 0, 1, 2 | ✅ |
| Key row 2: K4, K5, K6 | 3, 4, 5 | ✅ |
| Indices 6–15 | unused | ✅ |
| Knob 1 press | **16** | ✅ |
| Knob 1 rotations | 17, 18 | ⚠️ direction |
| Knob 2 press | **19** | ✅ |
| Knob 2 rotations | 20, 21 | ⚠️ direction |

⚠️ **Rotation direction:** [K] (hardware-verified on the sibling device) says slot +1 is **clockwise** and +2 is **counter-clockwise**. The vendor drawing puts index 17 under the left-hand (↶) arrow. Its generic knob dialog labels the slots in yet another order. The app will show "Rotate A / Rotate B" until a read-only check settles it (§9 step 4).

Lighting: 6 modes (§6). Profiles: 3. Macros: 16 slots (M0–M15).

### 4.2 Entry format: 4 bytes `[TYPE, C1, C2, C3]`

| TYPE | UI tab | C1 | C2 | C3 | Conf. |
|---|---|---|---|---|---|
| `0x13` | (Disabled) | 0 | 0 | 0 | ✅ |
| `0x20` | Basic / Shortcut / Custom-combo | modifier mask | HID keyboard usage | 0 | ✅ |
| `0x30` | Media | consumer usage lo | consumer usage hi | 0 | ✅ |
| `0x10` | Mouse | button mask | 0 | wheel (`0x01` up, `0xFF` down) | 🟡 [V][M] |
| `0x11` | Mouse → Cursor Move | flags | X magnitude | Y magnitude | 🟡 (§4.6) |
| `0x1F` | Custom (keypad functions) | function id (§4.5) | 0 | 0 | 🟡 |
| `0x40` | Shortcut → Power/Sleep/Wakeup | 1 / 2 / 4 | 0 | 0 | 🟡 |
| `0x60` | Macro | slot 0–15 | loop count | loop mode (§5.2) | 🟡 |
| `0x80` | Open website | 0 | 0 | 0 (URL in the `0x40` table) | 🟡 |
| `0xFF` | Custom combination | ? | ? | ? | ⚠️ (vendor enum only; never written by v1) |
| `0x70` | (wheel, decoder only) | `0x01`/`0xFF` | | | ⚠️ (read/display only) |

The vendor's default layout JSON contains a placeholder `type 0x21, code 0x0104`. It is UI-only and gets overwritten by the read. **Never write `0x21`.**

**Modifier mask (C1 for `0x20`):** `0x01` LCtrl, `0x02` LShift, `0x04` LAlt, `0x08` LWin, `0x10` RCtrl, `0x20` RShift, `0x40` RAlt, `0x80` RWin. ✅
Example from your layout: **LWIN+D** = `20 08 07 00`.

### 4.3 Basic tab
Standard USB HID Keyboard/Keypad usages (`0x04` A … `0x73` F24, `0x53`–`0x63` keypad, `0x65` Menu). The vendor catalog holds 132 type-`0x20` entries, all plain HID usages. The Rust keycode table will be generated from the HID Usage Tables spec.

### 4.4 Media tab (TYPE `0x30`, C1/C2 = 16-bit consumer usage)

| Name | Usage | | Name | Usage |
|---|---|---|---|---|
| Vol+ | `0x00E9` | | Web-Refresh | `0x0227` |
| Vol- | `0x00EA` | | Web-Stop | `0x0226` |
| Mute | `0x00E2` | | Web-Forward | `0x0225` |
| Play/Pause | `0x00CD` | | Web-Backward | `0x0224` |
| Stop | `0x00B7` | | Web-Favorites | `0x022A` |
| Prev Track | `0x00B6` | | Web-Search | `0x0221` |
| Next Track | `0x00B5` | | Home(page) | `0x0223` |
| Multimedia | `0x0183` | | Calculator | `0x0192` |
| Mail | `0x018A` | | My PC | `0x0194` |
| Brightness- | `0x0070` | | Brightness+ | `0x006F` |

### 4.5 Mouse / Shortcut / Custom tabs

- **Mouse (`0x10`)**: LButton `01 00 00`, RButton `02 00 00`, MButton `04 00 00`, Forward `10 00 00`, Backward `08 00 00`, UWheel `00 00 01`, DWheel `00 00 FF`.
  ⚠️ The vendor's *macro* decoder labels 8 = Forward and 16 = Backward, which is the opposite of the key palette. The key palette is followed, pending a hardware check.
- **Shortcut**: CTRL_A/C/V/S/G/Z = `0x20` with C1 `0x01`. F13–F24 = `0x20` usages `0x68`–`0x73`. Power/Sleep/Wakeup = `0x40` 1/2/4. "Custom" opens a modifier+key combo dialog, which produces `0x20`.
- **Custom (`0x1F`, C1 = function id)**, as shown in your screenshot:

| UI label | id | | UI label | id |
|---|---|---|---|---|
| Light switch | 0 | | Brightness- | 2 |
| Brightness+ | 1 | | Switch lighting effect | 3 |
| Color switching | 4 | | Speed+ | 5 |
| Speed- | 6 | | ProfileSwitch | 19 |
| Light direction | 20 | | KB Lock | 25 |

  Other ids exist in the vendor catalog (Bluetooth/2.4G/OS-mode, 7–55). They do not apply to this wired pad and are hidden.

### 4.6 Cursor Move (`0x11`): v1 limited to 0–255
`C1` bit 3 = up (else down), bit 7 = left (else right), bits 0–2 = high bits of magnitude. `C2` = horizontal low byte, `C3` = vertical low byte. The vendor encoder mixes the high bits of both axes into the same 3 bits, so v1 caps each axis at 255 and writes `C1` bits 0–2 as 0.

---

## 5. Macros

### 5.1 Macro table: 4096 bytes, read with `0x0C`, written with `0x0D` ✅

```
0x000–0x03F  header: 16 × u16-LE pointers (slot 0..15), then padding.
             Vendor initialises the whole 64-byte header to 0xFF.
             Empty slot = 0xFFFF.
0x040–0xFFF  steps, 4 bytes each:  delayLo delayHi FLAGS CODE
FLAGS: bits 0–5 kind   2 = keyboard (CODE = HID usage, modifiers are pressed as 0xE0–0xE7)
                        3 = mouse button (CODE = 1 L, 2 R, 4 M, 8/16 side buttons)
                        4 = vertical scroll   (CODE 0x01 up / 0xFF down)
                        5 = horizontal scroll (CODE 0x01 / 0xFF)
       bit 6           1 = press, 0 = release
       bit 7           1 = last step of this macro
delay = ms to wait (vendor "Fixed time" default 10 ms)
```

Capacity: (4096 − 64) / 4 = 1008 steps total. Encoding packs macros back-to-back from `0x40`. [K] notes that a pointer whose low byte is `0x00` reads as "no macro", so the encoder will skip 4 bytes when that would happen. The whole 4096-byte blob is written in 59-byte chunks: 70 frames.

### 5.2 Assigning a macro to a key (TYPE `0x60`)
`60 <slot> <count> <mode>`

| mode (C3) | Vendor label |
|---|---|
| 0 | Number of loops = C2 (default C2 = 1) |
| 1 | Loop until key is released |
| 2 | Loop until any key is pressed |
| 3 | Loop until trigger key is pressed again |

⚠️ [K] reports macros it wrote "were not seen to run" on its sibling device. Its encoder differs from the vendor's in the header fill (zeros vs `0xFF`). This app will mirror the **vendor** encoder exactly. Macros are flagged for a hardware check (§9 step 7).

---

## 6. Lighting (backlight block, 11 bytes)

Read `06 0A`, then the block is at `reply[5..16)`. Write `06 0B 0B 00 00 <block>`.

| idx | Field | Values |
|---|---|---|
| 0 | type | always `1` |
| 1 | — | 0 |
| 2 | **mode** | 0 Light Off, 1 Static, 2 Breath, 3 TrigSingle (lights on keypress), 4 Spectrum (tide), 5 UserLight (per-key colours) |
| 3 | brightness | 0–4 (UI slider) |
| 4 | speed | 0–4 (modes 2–4 only; [K]: mode 4 is only monotonic for 0–2) |
| 5 | direction | 0/1 (not shown for this device) |
| 6 | color flag | 0 = palette/rainbow, 1 = single colour from H/S/V (the UI's **"Monochrome"** checkbox). Forced to 0 when mode = 0. |
| 7 | singleColorIndex | write 0 |
| 8,9,10 | H, S, V | 0–255 each (H = deg × 255/360, S/V = % × 255/100) |

Vendor quirk ✅: the firmware's own brightness byte does little. The vendor also scales **V** by brightness, `V = V_user × brightness / 4`, and V = 0 when brightness = 0. The app will do the same.

Supported controls for this device (from `6d83_dcfa.json`):

| Mode | brightness | speed | colour |
|---|---|---|---|
| 0 Off | – | – | – |
| 1 Static | ✔ | – | ✔ |
| 2 Breath | ✔ | ✔ | ✔ |
| 3 TrigSingle | ✔ | ✔ | ✔ |
| 4 Spectrum | ✔ | ✔ | ✔ (palette) |
| 5 UserLight | ✔ | – | per-key via `0x12`/`0x14` |

Write order the vendor uses on an effect change: `06 16 …` (read defaults for the new mode), then `06 0B …`. For slider or colour changes it sends only `06 0B …`. The app will read `0A`, modify fields and write `0B`, which preserves unknown bytes. Whether `0x16` is needed is checked in §9.

---

## 7. Profiles and layers

- `06 FB n` switches the active profile (Profile1–3 → n = 0–2). Key/macro/light reads and writes apply to the **active** profile, so the app selects the profile first, then reads or writes it. ✅
- Each key read/write carries a **layer** byte `L` at frame byte 6. The device reports `layerCnt` (§3). The UI shows only "Main Layer", so v1 uses `L = 0` and exposes extra layers only if `layerCnt > 1`.
- Macros (4096 B) appear to be global, not per profile. ⚠️ Confirmed by the read in §9 step 6.

---

## 8. Persistence ("commit to flash")

There is **no separate save/commit command**. The vendor writes each change immediately (`0x10` per key, `0x0B` per light change, `0x0D` macro blob), and the firmware persists every accepted write to onboard flash. [K] confirms this with write → power-cycle → read-back. Its rule: "every write is a write to flash."

App policy:
1. Edit everything in memory. Nothing is sent until **Apply to Keyboard**.
2. Diff the desired state against the last read-back and send **only changed entries** to limit flash wear.
3. After applying, **read back** the key table, backlight and macro table, then compare byte-for-byte and report any mismatch.
4. Factory reset (`0F FF`) and macro clear (`0F 04`) need a typed confirmation.

---

## 9. Hardware verification plan (before any write in Phase 2)

Steps 1–5 send **read-only** frames only (`05`, `08`, `0A`, `0C`). Step 4 asks you to press and turn the knob, which needs no command at all.

1. **Enumerate** all `6D83:DCFA` interfaces with hidapi. Print interface number, usage page, usage and path. Expect exactly one with `FF00/0002` (likely `MI_02`).
2. **Device info** `06 05`. Check pid = `DCFA`, profileCnt = 3, and note layerCnt and firmware.
3. **Read key table** layer 0, 2 blocks. Compare with your current layout. Expected for key 1: `20 08 07 00` (LWIN+D), and for knob 2 press: `30 E2 00 00` (Mute).
4. **Knob direction:** with the current mapping (knob 2 = Vol+/Vol-), turn knob 2 clockwise and see whether volume rises. Then match that to the entry read at index 20 or 21. This settles §4.1.
5. **Read backlight** `06 0A` and **macro table** `06 0C …`, then dump them.
6. Switch profile in the vendor UI or with the on-device key, then re-run step 3 to confirm per-profile tables. Re-read macros to see whether they are global.
7. **First write (after your OK):** one `06 10` to an unused-by-you key, compare the read-back, then restore it. Then a single macro test (§5).

The Phase 2 dry-run mode will print every outgoing 64-byte frame as hex with a decoded line, for example `SET KEY idx=0 L=0 → 0x20 mods=LWIN usage=D`. Writes require an explicit `--send` flag.

---

## 10. Open questions for you

1. Are the six keys and two knobs on your unit laid out as in your screenshot (3+3 keys, knob 1 on the left)?
2. Do you use profiles 2–3, or should v1 treat the device as single-profile?
3. Do you want the **Open website** (`0x80` + URL table) and **UserLight per-key colour** features in v1, or only after the core works?
4. Are you OK with the §9 read-only checks before any write (I'll provide a `--probe` CLI in Phase 2)?

---

## 11. Decisions (your answers, 18 Dec 2026)

1. **Layout:** 2×3 keys and two knobs, as in `blank_keyboard_layout.jpeg`. Table indices: keys 0–5 (row 1 = 0,1,2; row 2 = 3,4,5); knob 1 = 16 (press), 17, 18; knob 2 = 19 (press), 20, 21.
2. **Single profile:** no `0xFB`. All key reads and writes use layer 0.
3. **First version includes** "Open website" (`0x80` + URL table `0x40`/`0x41`) and UserLight per-key colours (`0x13`/`0x14`).
4. **Read-only probe before writes:** `mkcfg list` / `probe` / `dump`. Dry run is the default in the GUI.

**Final allow-list** (`protocol::classify`): CMD `0x06` with SUB `05 08 0A 0C 13 41` (read), `10 0B 0D 14 40` (write), and `0F 04|FF` (destructive, explicit confirmation). Everything else is refused before it reaches hidapi.

**URL character set:** the URL table stores HID usages, and the vendor decoder can't tell shifted and unshifted characters apart. The app therefore accepts only `a–z 0–9 . / : - =`.

**Hardware-confirmed (18 Dec 2026, firmware 0x0065):** `MI_02` is the config interface (usage page `FF00`, usage `0002`). Device info reports 3 profiles and 1 layer. Key-table reads match the vendor UI. **Knob rotation: index +1 (17/20) = clockwise, +2 (18/21) = counter-clockwise** — the app's default labels are correct.

URL table read (`06 41`) gets **no reply** on firmware 0x0065. Per-key RGB (`06 13`) and macro (`06 0C`) reads work. The app treats the URL as write-only.
