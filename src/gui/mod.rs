//! Native egui front end.

mod keymap;
mod worker;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use minikb::device::LogEntry;
use minikb::keycodes::*;
use minikb::model::*;
use minikb::ops::Snapshot;
use minikb::protocol::{self, DeviceInfo};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use worker::{Cmd, Evt};

/// Title-bar icon, decoded from assets/MiniKeyboardCfg.ico by build.rs.
fn window_icon() -> Option<egui::IconData> {
    const RGBA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/window_icon.rgba"));
    let (width, height): (u32, u32) = include!(concat!(env!("OUT_DIR"), "/window_icon_size.rs"));
    (width > 0 && RGBA.len() == (width * height * 4) as usize).then(|| egui::IconData {
        rgba: RGBA.to_vec(),
        width,
        height,
    })
}

pub fn run() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MiniKeyboardCfg")
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([980.0, 680.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("MiniKeyboardCfg", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Button,
    Lighting,
    Macro,
    Setting,
    Log,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyTab {
    Basic,
    Media,
    Mouse,
    Shortcut,
    Custom,
    Macro,
    Website,
}

const ACCENT: Color32 = Color32::from_rgb(0x2F, 0x8C, 0xF4);
const CHANGED: Color32 = Color32::from_rgb(0xF5, 0xA6, 0x23);
const BAD: Color32 = Color32::from_rgb(0xE0, 0x4F, 0x4F);
const GOOD: Color32 = Color32::from_rgb(0x3C, 0xB3, 0x71);

struct App {
    tx: Sender<Cmd>,
    rx: Receiver<Evt>,

    // device
    connected: Option<String>,
    info: Option<DeviceInfo>,
    baseline: Option<DeviceConfig>,
    busy: Option<String>,
    progress: Option<(usize, usize)>,
    status: (String, Color32),

    // editor
    config: DeviceConfig,
    page: Page,
    selected: u8,
    key_tab: KeyTab,
    combo_mods: u8,
    cursor_dx: i16,
    cursor_dy: i16,
    macro_assign_slot: u8,
    macro_assign_mode: MacroMode,
    macro_assign_count: u8,
    swap_knob: bool,
    light_key_sel: usize,

    // macro editor
    macro_sel: usize,
    step_sel: Option<usize>,
    recording: bool,
    rec_last: Option<f64>,
    rec_prev_mods: egui::Modifiers,
    fixed_delay_on: bool,
    fixed_delay: u16,
    add_mods: u8,
    add_key: u8,
    add_mouse: u8,

    // apply / safety
    dry_run: bool,
    confirm_write: bool,
    reset_dialog: bool,
    reset_text: String,

    // files / log
    profile_path: String,
    log: Vec<String>,
    last_plan: String,
    unavailable: Vec<String>,
}

fn profiles_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("profiles")))
        .unwrap_or_else(|| PathBuf::from("profiles"))
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let (cmd_tx, cmd_rx) = channel();
        let (evt_tx, evt_rx) = channel();
        worker::spawn(cc.egui_ctx.clone(), cmd_rx, evt_tx);
        let _ = cmd_tx.send(Cmd::Connect);
        App {
            tx: cmd_tx,
            rx: evt_rx,
            connected: None,
            info: None,
            baseline: None,
            busy: Some("Looking for keypad…".into()),
            progress: None,
            status: ("Starting…".into(), Color32::GRAY),
            config: DeviceConfig::default(),
            page: Page::Button,
            selected: 0,
            key_tab: KeyTab::Basic,
            combo_mods: 0,
            cursor_dx: 0,
            cursor_dy: 10,
            macro_assign_slot: 0,
            macro_assign_mode: MacroMode::Count,
            macro_assign_count: 1,
            swap_knob: false,
            light_key_sel: 0,
            macro_sel: 0,
            step_sel: None,
            recording: false,
            rec_last: None,
            rec_prev_mods: egui::Modifiers::NONE,
            fixed_delay_on: false,
            fixed_delay: 10,
            add_mods: 0,
            add_key: 0x04,
            add_mouse: 1,
            dry_run: true,
            confirm_write: false,
            reset_dialog: false,
            reset_text: String::new(),
            profile_path: profiles_dir().join("profile1.json").to_string_lossy().into_owned(),
            log: Vec::new(),
            last_plan: String::new(),
            unavailable: Vec::new(),
        }
    }

    fn set_status(&mut self, s: impl Into<String>, c: Color32) {
        let s = s.into();
        self.push_log(format!("  ·   {s}"));
        self.status = (s, c);
    }

    fn push_log(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > 5000 {
            self.log.drain(..1000);
        }
    }

    fn poll(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Evt::Busy(b) => {
                    if b.is_none() {
                        self.progress = None;
                    }
                    self.busy = b;
                }
                Evt::Connected(s) => {
                    self.connected = Some(s.clone());
                    self.set_status(format!("Connected: {s}"), GOOD);
                }
                Evt::Disconnected(s) => {
                    self.connected = None;
                    self.info = None;
                    self.baseline = None;
                    self.set_status(s, BAD);
                }
                Evt::Snapshot { snap, load_into_editor } => self.on_snapshot(*snap, load_into_editor),
                Evt::Plan { text, frames, dry_run } => {
                    self.last_plan = text;
                    if dry_run {
                        self.page = Page::Log;
                    }
                    self.push_log(format!("  ·   plan: {frames} frame(s){}", if dry_run { " (dry run)" } else { "" }));
                }
                Evt::Applied { diffs } => {
                    if diffs.is_empty() {
                        self.set_status("Applied and verified: keypad matches.", GOOD);
                    } else {
                        for d in &diffs {
                            self.push_log(format!("  !   {d}"));
                        }
                        self.set_status(
                            format!("Applied, but read-back differs in {} place(s) — see Log.", diffs.len()),
                            BAD,
                        );
                    }
                }
                Evt::Progress(i, n) => self.progress = Some((i, n)),
                Evt::Log(entries) => {
                    for l in entries {
                        self.push_log(fmt_log(&l));
                    }
                }
                Evt::Error(s) => self.set_status(s, BAD),
                Evt::Info(s) => self.set_status(s, GOOD),
            }
        }
    }

    fn on_snapshot(&mut self, snap: Snapshot, load: bool) {
        self.info = Some(snap.info.clone());
        self.baseline = Some(snap.config.clone());
        if !snap.unavailable.is_empty() {
            self.unavailable = snap.unavailable.clone();
        }
        if load {
            self.unavailable = snap.unavailable.clone();
            self.config = snap.config;
            if self.unavailable.is_empty() {
                self.set_status("Read keypad configuration.", GOOD);
            } else {
                self.set_status(
                    format!(
                        "Read keypad. Not readable on this firmware: {} — shown as defaults, written only if you change them.",
                        self.unavailable.join(", ")
                    ),
                    CHANGED,
                );
            }
        }
    }

    fn pending(&self) -> Result<usize, String> {
        let base = self.baseline.as_ref();
        let snap = base.map(fake_snapshot);
        minikb::ops::plan(snap.as_ref(), &self.config).map(|p| p.frames.len()).map_err(|e| e.join("; "))
    }

    fn is_changed(&self, index: u8) -> bool {
        match &self.baseline {
            Some(b) => b.action(index) != self.config.action(index),
            None => false,
        }
    }

    fn knob_label(&self, ctl: &Control) -> String {
        let name = ctl.name.to_string();
        if self.swap_knob && ctl.kind == ControlKind::KnobRotate {
            if name.contains("counter-clockwise") {
                name.replace("counter-clockwise", "clockwise")
            } else {
                name.replace("clockwise", "counter-clockwise")
            }
        } else {
            name
        }
    }
}

/// Rebuild a snapshot-like baseline from a decoded config (for counting pending writes in the UI).
fn fake_snapshot(c: &DeviceConfig) -> Snapshot {
    let mut entries = vec![[0u8; 4]; KEY_TABLE_LEN];
    for k in &c.keys {
        entries[k.index as usize] = k.action.to_entry();
    }
    let mut rgb = vec![0u8; RGB_TABLE_BYTES];
    for i in 0..6 {
        rgb[3 * i..3 * i + 3].copy_from_slice(&c.key_colors[i]);
    }
    let mut url = vec![0u8; URL_TABLE_BYTES];
    if let Ok(u) = encode_url(&c.website_url) {
        url[..u.len()].copy_from_slice(&u);
    }
    Snapshot {
        info: DeviceInfo::default(),
        key_entries: entries,
        light_block: c.lighting.to_block(),
        rgb_table: rgb,
        macro_table: encode_macro_table(&c.macros).unwrap_or_default(),
        url_table: url,
        config: c.clone(),
        unavailable: Vec::new(),
    }
}

fn fmt_log(l: &LogEntry) -> String {
    l.to_string()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        if self.recording {
            self.capture_recording(ui.ctx());
        }

        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("nav").exact_size(170.0).resizable(false).show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.page {
                Page::Button => self.page_buttons(ui),
                Page::Lighting => self.page_lighting(ui),
                Page::Macro => self.page_macro(ui),
                Page::Setting => self.page_settings(ui),
                Page::Log => self.page_log(ui),
            });
        });

        self.dialogs(ui.ctx());
    }
}

// ---------------------------------------------------------------------------
// Chrome: top bar, nav, status
// ---------------------------------------------------------------------------

impl App {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("My device:").strong());
            let (txt, col) = match &self.connected {
                Some(_) => ("SIDE-KEYBOARD  6D83:DCFA", GOOD),
                None => ("not connected", BAD),
            };
            ui.label(RichText::new(txt).color(Color32::WHITE).background_color(col).monospace());
            let idle = self.busy.is_none();
            if ui
                .add_enabled(idle, egui::Button::new(if self.connected.is_some() { "Reconnect" } else { "Connect" }))
                .clicked()
            {
                let _ = self.tx.send(Cmd::Connect);
            }
            if ui
                .add_enabled(idle && self.connected.is_some(), egui::Button::new("Read from keyboard"))
                .on_hover_text("Read-only. Replaces the editor with what the keypad holds.")
                .clicked()
            {
                let _ = self.tx.send(Cmd::Read);
            }
            ui.separator();
            ui.checkbox(&mut self.dry_run, RichText::new("Dry run").strong())
                .on_hover_text("When on, Apply only shows and logs the exact bytes. Nothing is written.");
            let pending = self.pending();
            let label = match (&pending, self.dry_run) {
                (Ok(n), true) => format!("Preview {n} frame(s)"),
                (Ok(n), false) => format!("Apply to Keyboard ({n})"),
                (Err(_), _) => "Apply to Keyboard".into(),
            };
            let can = idle && pending.is_ok() && (self.dry_run || self.connected.is_some());
            let btn = egui::Button::new(RichText::new(label).strong()).fill(if self.dry_run {
                Color32::from_gray(225)
            } else {
                ACCENT
            });
            let r = ui.add_enabled(can, btn);
            if let Err(e) = &pending {
                r.clone().on_disabled_hover_text(e.clone());
            }
            if r.clicked() {
                if self.dry_run {
                    let _ = self.tx.send(Cmd::Apply { desired: Box::new(self.config.clone()), dry_run: true });
                } else {
                    self.confirm_write = true;
                }
            }
        });
        ui.add_space(4.0);
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(b) = &self.busy {
                ui.spinner();
                ui.label(b);
                if let Some((i, n)) = self.progress {
                    ui.add(
                        egui::ProgressBar::new(i as f32 / n.max(1) as f32)
                            .desired_width(200.0)
                            .text(format!("{i}/{n}")),
                    );
                }
            } else {
                ui.label(RichText::new(&self.status.0).color(self.status.1));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(if self.dry_run {
                        "DRY RUN — writes are not sent"
                    } else {
                        "LIVE — Apply writes to flash"
                    })
                    .color(if self.dry_run { Color32::GRAY } else { CHANGED })
                    .small(),
                );
            });
        });
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        for (p, label) in [
            (Page::Button, "Button"),
            (Page::Lighting, "Lighting"),
            (Page::Macro, "Macro"),
            (Page::Setting, "Setting"),
            (Page::Log, "Log / Packets"),
        ] {
            let sel = self.page == p;
            let b = egui::Button::new(RichText::new(label).size(17.0).color(if sel {
                Color32::WHITE
            } else {
                Color32::from_gray(60)
            }))
            .fill(if sel { ACCENT } else { Color32::from_gray(225) })
            .min_size(Vec2::new(150.0, 44.0));
            if ui.add(b).clicked() {
                self.page = p;
            }
            ui.add_space(6.0);
        }
        ui.add_space(16.0);
        ui.separator();
        ui.label(RichText::new("Profile: single (Main Layer)").small().color(Color32::GRAY));
        if let Ok(n) = self.pending() {
            if self.baseline.is_some() && n > 0 {
                ui.label(RichText::new(format!("{n} pending write(s)")).color(CHANGED));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Device picture
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum DrawMode {
    Keys,
    Lights,
}

impl App {
    /// Draws the keypad; returns the table index that was clicked.
    fn draw_device(&self, ui: &mut egui::Ui, mode: DrawMode) -> Option<u8> {
        const W: f32 = 434.0;
        const H: f32 = 463.0;
        let s = (ui.available_width().min(520.0) / W).min(1.15);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(W * s, H * s), Sense::hover());
        let p = ui.painter_at(rect);
        let at = |x: f32, y: f32| rect.min + Vec2::new(x * s, y * s);
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));

        // Body
        p.rect(
            r(8.0, 6.0, 426.0, 457.0),
            CornerRadius::same((34.0 * s) as u8),
            Color32::from_gray(98),
            Stroke::new(4.0 * s, Color32::from_gray(55)),
            StrokeKind::Inside,
        );
        // Ports
        for x in [80.0, 125.0, 170.0] {
            p.rect_filled(r(x, 28.0, x + 26.0, 86.0), CornerRadius::same(3), Color32::WHITE);
            p.rect_filled(r(x + 5.0, 34.0, x + 11.0, 80.0), 0.0, Color32::from_rgb(0x22, 0x3A, 0xC8));
        }
        p.rect_filled(r(213.0, 38.0, 226.0, 76.0), CornerRadius::same(5), Color32::WHITE);
        p.rect_filled(r(217.0, 44.0, 222.0, 70.0), 0.0, Color32::BLACK);
        p.rect_filled(r(242.0, 38.0, 350.0, 52.0), CornerRadius::same(3), Color32::from_gray(80));
        p.rect_filled(r(265.0, 60.0, 325.0, 68.0), CornerRadius::same(3), Color32::from_gray(75));
        p.rect_filled(r(12.0, 96.0, 422.0, 110.0), 0.0, Color32::from_gray(50));
        p.rect_filled(r(12.0, 232.0, 422.0, 248.0), 0.0, Color32::from_gray(50));

        let mut clicked = None;
        let mut hit = |rect: Rect, idx: u8, part: u8, ui: &mut egui::Ui| -> egui::Response {
            let resp = ui.interact(rect, ui.scope_id().with(("ctl", idx, part, mode as u8)), Sense::click());
            if resp.clicked() {
                clicked = Some(idx);
            }
            resp
        };

        let selected = match mode {
            DrawMode::Keys => Some(self.selected),
            DrawMode::Lights => Some(self.light_key_sel as u8),
        };

        // Knobs: (centre x, press idx). Rotation: left label = counter-clockwise, right = clockwise.
        for (cx, press) in [(122.0f32, 16u8), (308.0, 19)] {
            let (cw, ccw) = if self.swap_knob { (press + 2, press + 1) } else { (press + 1, press + 2) };
            let centre = at(cx, 160.0);
            let resp = hit(Rect::from_center_size(centre, Vec2::splat(76.0 * s)), press, 0, ui);
            let sel = mode == DrawMode::Keys && selected == Some(press);
            p.circle(
                centre,
                37.0 * s,
                Color32::from_gray(70),
                Stroke::new(if sel { 3.0 } else { 2.0 } * s, if sel { ACCENT } else { Color32::from_gray(55) }),
            );
            draw_down_arrow(&p, centre, s);
            if mode == DrawMode::Keys {
                resp.on_hover_text(self.config.action(press).describe());
                let boxes = [
                    (ccw, r(cx - 92.0, 162.0, cx - 40.0, 196.0), "ccw", at(cx - 66.0, 142.0)),
                    (cw, r(cx + 40.0, 162.0, cx + 92.0, 196.0), "cw", at(cx + 66.0, 142.0)),
                    (press, r(cx - 34.0, 200.0, cx + 34.0, 228.0), "", at(cx, 0.0)),
                ];
                for (idx, br, arrow, arrow_pos) in boxes {
                    if !arrow.is_empty() {
                        draw_rotate_arrow(&p, arrow_pos, 11.0 * s, arrow == "cw");
                    }
                    let resp = hit(br, idx, 1, ui);
                    self.paint_label(&p, br, idx, selected == Some(idx), s, false);
                    resp.on_hover_text(format!(
                        "{}: {}",
                        self.knob_label(control(idx)),
                        self.config.action(idx).describe()
                    ));
                }
            }
        }

        // Keys 2×3
        for i in 0..6u8 {
            let (col, row) = ((i % 3) as f32, (i / 3) as f32);
            let x = 92.0 + col * 90.0;
            let y = 268.0 + row * 88.0;
            let outer = r(x, y, x + 72.0, y + 72.0);
            let cap = r(x + 8.0, y + 2.0, x + 64.0, y + 58.0);
            p.rect_filled(outer, CornerRadius::same(3), Color32::from_gray(48));
            let resp = hit(outer, i, 0, ui);
            match mode {
                DrawMode::Keys => {
                    self.paint_label(&p, cap, i, selected == Some(i), s, true);
                    resp.on_hover_text(format!("{}: {}", control(i).name, self.config.action(i).describe()));
                }
                DrawMode::Lights => {
                    let c = self.config.key_colors[i as usize];
                    let fill = if self.config.lighting.mode == LIGHT_USER_MODE {
                        Color32::from_rgb(c[0], c[1], c[2])
                    } else {
                        Color32::from_gray(78)
                    };
                    p.rect(
                        cap,
                        CornerRadius::same(4),
                        fill,
                        Stroke::new(if selected == Some(i) { 3.0 } else { 0.0 }, ACCENT),
                        StrokeKind::Outside,
                    );
                }
            }
        }
        clicked
    }

    fn paint_label(&self, p: &egui::Painter, rect: Rect, idx: u8, selected: bool, s: f32, keycap: bool) {
        let fill = if keycap { Color32::from_gray(78) } else { Color32::from_gray(72) };
        let stroke = if selected {
            Stroke::new(3.0, ACCENT)
        } else if self.is_changed(idx) {
            Stroke::new(2.0, CHANGED)
        } else {
            Stroke::NONE
        };
        p.rect(rect, CornerRadius::same(4), fill, stroke, StrokeKind::Outside);
        let text = self.config.action(idx).short_label();
        let size = if keycap { 12.5 } else { 10.5 } * s;
        let galley = p.layout(text, FontId::proportional(size), Color32::WHITE, rect.width() - 6.0);
        let pos = rect.center() - galley.size() / 2.0;
        p.with_clip_rect(rect).galley(pos, galley, Color32::WHITE);
    }
}

fn draw_down_arrow(p: &egui::Painter, c: egui::Pos2, s: f32) {
    let col = Stroke::new(4.0 * s, Color32::from_gray(115));
    p.line_segment([c + Vec2::new(0.0, -18.0 * s), c + Vec2::new(0.0, 10.0 * s)], col);
    p.line_segment([c + Vec2::new(-11.0 * s, 0.0), c + Vec2::new(0.0, 11.0 * s)], col);
    p.line_segment([c + Vec2::new(11.0 * s, 0.0), c + Vec2::new(0.0, 11.0 * s)], col);
    p.line_segment([c + Vec2::new(-12.0 * s, 18.0 * s), c + Vec2::new(12.0 * s, 18.0 * s)], col);
}

/// Open circular arrow: clockwise (arrow head on the right) or counter-clockwise.
fn draw_rotate_arrow(p: &egui::Painter, c: egui::Pos2, r: f32, clockwise: bool) {
    let stroke = Stroke::new(2.5, Color32::from_gray(160));
    let (a0, a1) = (-200f32.to_radians(), 40f32.to_radians());
    let pts: Vec<egui::Pos2> = (0..=20)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / 20.0;
            let x = if clockwise { a.cos() } else { -a.cos() };
            c + Vec2::new(x * r, a.sin() * r)
        })
        .collect();
    let end = *pts.last().unwrap();
    p.add(egui::Shape::line(pts, stroke));
    let dir = if clockwise { 1.0 } else { -1.0 };
    p.line_segment([end, end + Vec2::new(-dir * 6.0, -1.0)], stroke);
    p.line_segment([end, end + Vec2::new(0.0, -6.5)], stroke);
}

fn control(idx: u8) -> &'static Control {
    CONTROLS.iter().find(|c| c.index == idx).unwrap_or(&CONTROLS[0])
}

// ---------------------------------------------------------------------------
// Page: Button (key mapper)
// ---------------------------------------------------------------------------

impl App {
    fn page_buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(440.0);
                if let Some(i) = self.draw_device(ui, DrawMode::Keys) {
                    self.selected = i;
                }
            });
            ui.vertical(|ui| {
                let ctl = *control(self.selected);
                ui.heading(self.knob_label(&ctl));
                let a = self.config.action(self.selected).clone();
                ui.label(RichText::new(a.describe()).size(20.0).strong());
                ui.label(
                    RichText::new(format!("table index {}   bytes {}", ctl.index, protocol::hex(&a.to_entry())))
                        .monospace()
                        .small(),
                );
                if let Some(b) = &self.baseline {
                    let on_dev = b.action(ctl.index);
                    if on_dev != &a {
                        ui.label(RichText::new(format!("On keypad: {}", on_dev.describe())).color(CHANGED));
                        if ui.small_button("Revert this control").clicked() {
                            self.config.set_action(ctl.index, on_dev.clone());
                        }
                    }
                }
                ui.add_space(8.0);
                if ui.button("Disable this control").clicked() {
                    self.config.set_action(self.selected, KeyAction::Disabled);
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Tip: click a key or knob label on the picture, then pick an action below.")
                        .small()
                        .color(Color32::GRAY),
                );
            });
        });
        ui.separator();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                for (t, label) in [
                    (KeyTab::Basic, "Basic"),
                    (KeyTab::Media, "Media"),
                    (KeyTab::Mouse, "Mouse"),
                    (KeyTab::Shortcut, "Shortcut"),
                    (KeyTab::Custom, "Custom"),
                    (KeyTab::Macro, "Macro"),
                    (KeyTab::Website, "Website"),
                ] {
                    let b = egui::Button::new(label).min_size(Vec2::new(110.0, 32.0)).fill(if self.key_tab == t {
                        Color32::from_gray(205)
                    } else {
                        Color32::from_gray(240)
                    });
                    if ui.add(b).clicked() {
                        self.key_tab = t;
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| match self.key_tab {
                KeyTab::Basic => self.tab_basic(ui),
                KeyTab::Media => self.tab_media(ui),
                KeyTab::Mouse => self.tab_mouse(ui),
                KeyTab::Shortcut => self.tab_shortcut(ui),
                KeyTab::Custom => self.tab_custom(ui),
                KeyTab::Macro => self.tab_macro_assign(ui),
                KeyTab::Website => self.tab_website(ui),
            });
        });
    }

    fn assign(&mut self, a: KeyAction) {
        self.config.set_action(self.selected, a);
    }

    fn tab_basic(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Hold modifiers:");
            for (m, n) in MODIFIERS {
                let mut on = self.combo_mods & m != 0;
                if ui.toggle_value(&mut on, *n).changed() {
                    self.combo_mods ^= m;
                }
            }
            if self.combo_mods != 0 && ui.button("Modifiers only").clicked() {
                self.assign(KeyAction::Key { modifiers: self.combo_mods, usage: 0 });
            }
        });
        ui.label(
            RichText::new("Click a key to assign it (with the modifiers above, e.g. LWin + D).")
                .small()
                .color(Color32::GRAY),
        );
        ui.add_space(4.0);
        let unit = 37.0;
        for row in BASIC_ROWS {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for &(label, usage, w) in row.iter() {
                    if usage == 0 {
                        ui.add_space(w * unit);
                        continue;
                    }
                    let current =
                        matches!(self.config.action(self.selected), KeyAction::Key { usage: u, .. } if *u == usage);
                    let b = egui::Button::new(RichText::new(label).size(12.0))
                        .min_size(Vec2::new(w * unit - 3.0, 34.0))
                        .stroke(Stroke::new(1.0, Color32::from_gray(170)))
                        .fill(if current { ACCENT.gamma_multiply(0.35) } else { Color32::from_gray(252) });
                    if ui.add(b).on_hover_text(key_name(usage)).clicked() {
                        let a = if (0xE0..=0xE7).contains(&usage) {
                            KeyAction::Key { modifiers: self.combo_mods | (1 << (usage - 0xE0)), usage: 0 }
                        } else {
                            KeyAction::Key { modifiers: self.combo_mods, usage }
                        };
                        self.assign(a);
                    }
                }
            });
        }
    }

    fn grid_buttons<T: Copy>(&mut self, ui: &mut egui::Ui, items: &[(&str, T)], make: impl Fn(T) -> KeyAction) {
        ui.horizontal_wrapped(|ui| {
            for &(n, v) in items {
                let a = make(v);
                let current = self.config.action(self.selected) == &a;
                let b = egui::Button::new(RichText::new(n).size(14.0))
                    .min_size(Vec2::new(60.0, 38.0))
                    .stroke(Stroke::new(1.0, Color32::from_gray(150)))
                    .fill(if current { ACCENT.gamma_multiply(0.35) } else { Color32::from_gray(252) });
                if ui.add(b).clicked() {
                    self.assign(a);
                }
            }
        });
    }

    fn tab_media(&mut self, ui: &mut egui::Ui) {
        self.grid_buttons(ui, MEDIA_KEYS, |u| KeyAction::Media { usage: u });
    }

    fn tab_mouse(&mut self, ui: &mut egui::Ui) {
        let items: Vec<(&str, (u8, i8))> = MOUSE_ACTIONS.iter().map(|(n, b, w)| (*n, (*b, *w))).collect();
        self.grid_buttons(ui, &items, |(b, w)| KeyAction::Mouse { buttons: b, wheel: w });
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.label(RichText::new("Cursor Move").strong());
            ui.horizontal(|ui| {
                ui.label("X (− left / + right)");
                ui.add(egui::DragValue::new(&mut self.cursor_dx).range(-255..=255));
                ui.label("Y (− up / + down)");
                ui.add(egui::DragValue::new(&mut self.cursor_dy).range(-255..=255));
                if ui.button("Assign").clicked() {
                    self.assign(KeyAction::CursorMove { dx: self.cursor_dx, dy: self.cursor_dy });
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Wheel steps per click:");
            for n in [1i8, 2, 3, 5] {
                if ui.button(format!("Up ×{n}")).clicked() {
                    self.assign(KeyAction::Mouse { buttons: 0, wheel: n });
                }
                if ui.button(format!("Down ×{n}")).clicked() {
                    self.assign(KeyAction::Mouse { buttons: 0, wheel: -n });
                }
            }
        });
    }

    fn tab_shortcut(&mut self, ui: &mut egui::Ui) {
        let items: Vec<(&str, (u8, u8))> = SHORTCUTS.iter().map(|(n, m, u)| (*n, (*m, *u))).collect();
        self.grid_buttons(ui, &items, |(m, u)| KeyAction::Key { modifiers: m, usage: u });
        ui.add_space(6.0);
        self.grid_buttons(ui, SYSTEM_KEYS, |c| KeyAction::System { code: c });
        ui.add_space(6.0);
        if ui.button("Custom combination… (use Basic with modifiers)").clicked() {
            self.key_tab = KeyTab::Basic;
        }
    }

    fn tab_custom(&mut self, ui: &mut egui::Ui) {
        self.grid_buttons(ui, KEYPAD_FUNCTIONS, |id| KeyAction::KeypadFunction { id });
        ui.label(
            RichText::new("These act on the keypad itself (lighting, profile, lock).").small().color(Color32::GRAY),
        );
    }

    fn tab_macro_assign(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for slot in 0..16u8 {
                let n = self.config.macros[slot as usize].steps.len();
                let txt = if n > 0 { format!("M{slot} ({n})") } else { format!("M{slot}") };
                ui.selectable_value(&mut self.macro_assign_slot, slot, txt);
            }
        });
        ui.add_space(6.0);
        for m in MacroMode::ALL {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.macro_assign_mode, m, m.label());
                if m == MacroMode::Count {
                    ui.add(egui::DragValue::new(&mut self.macro_assign_count).range(1..=255));
                    ui.label("Times");
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Assign macro to this control").strong()).clicked() {
                self.assign(KeyAction::Macro {
                    slot: self.macro_assign_slot,
                    mode: self.macro_assign_mode,
                    count: self.macro_assign_count,
                });
            }
            if ui.button("Edit macros…").clicked() {
                self.macro_sel = self.macro_assign_slot as usize;
                self.page = Page::Macro;
            }
        });
        if self.config.macros[self.macro_assign_slot as usize].steps.is_empty() {
            ui.label(RichText::new("This macro slot is empty.").color(CHANGED));
        }
    }

    fn tab_website(&mut self, ui: &mut egui::Ui) {
        ui.label("The keypad stores one URL (max 127 characters), shared by all “Open website” keys.");
        ui.horizontal(|ui| {
            ui.label("URL:");
            ui.add(
                egui::TextEdit::singleline(&mut self.config.website_url)
                    .desired_width(420.0)
                    .hint_text("https://example.com"),
            );
        });
        match encode_url(&self.config.website_url) {
            Ok(_) => ui.label(
                RichText::new(format!("Allowed characters: {URL_ALLOWED_DESCRIPTION}. Letters are stored lower-case."))
                    .small()
                    .color(Color32::GRAY),
            ),
            Err(e) => ui.label(RichText::new(e.to_string()).color(BAD)),
        };
        if ui.button(RichText::new("Assign “Open website” to this control").strong()).clicked() {
            self.assign(KeyAction::Website);
        }
    }
}

// ---------------------------------------------------------------------------
// Page: Lighting
// ---------------------------------------------------------------------------

impl App {
    fn page_lighting(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(440.0);
                if let Some(i) = self.draw_device(ui, DrawMode::Lights) {
                    if is_key_index(i) {
                        self.light_key_sel = i as usize;
                    }
                }
            });
            ui.vertical(|ui| {
                ui.heading("RGB lighting effect");
                let l = &mut self.config.lighting;
                ui.horizontal_wrapped(|ui| {
                    for m in LIGHT_MODES.iter() {
                        let b =
                            egui::Button::new(RichText::new(m.name).size(14.0)).min_size(Vec2::new(90.0, 56.0)).fill(
                                if l.mode == m.value { ACCENT.gamma_multiply(0.35) } else { Color32::from_gray(235) },
                            );
                        if ui.add(b).clicked() {
                            l.mode = m.value;
                        }
                    }
                });
                let caps = light_mode(l.mode).copied().unwrap_or(LIGHT_MODES[1]);
                ui.add_space(10.0);
                egui::Grid::new("light").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label("Monochrome");
                    ui.add_enabled(caps.color, egui::Checkbox::without_text(&mut l.monochrome))
                        .on_hover_text("On: single colour below. Off: rainbow palette.");
                    ui.end_row();
                    ui.label("Brightness");
                    ui.add_enabled(caps.brightness, egui::Slider::new(&mut l.brightness, 0..=4));
                    ui.end_row();
                    ui.label("Speed");
                    let max = if l.mode == 4 { 2 } else { 4 };
                    ui.add_enabled(caps.speed, egui::Slider::new(&mut l.speed, 0..=max)).on_hover_text(
                        if l.mode == 4 { "Spectrum speed is only monotonic for 0–2 on this firmware." } else { "" },
                    );
                    ui.end_row();
                    ui.label("Colour");
                    let mut hsva = egui::ecolor::Hsva::new(
                        l.hue as f32 / 255.0,
                        l.saturation as f32 / 255.0,
                        l.value as f32 / 255.0,
                        1.0,
                    );
                    if ui
                        .add_enabled_ui(caps.color && l.monochrome, |ui| ui.color_edit_button_hsva(&mut hsva))
                        .inner
                        .changed()
                    {
                        l.hue = (hsva.h.rem_euclid(1.0) * 255.0).round() as u8;
                        l.saturation = (hsva.s * 255.0).round() as u8;
                        l.value = (hsva.v * 255.0).round() as u8;
                    }
                    ui.end_row();
                });
                ui.label(
                    RichText::new(format!("Block sent: [{}]", protocol::hex(&l.to_block())))
                        .monospace()
                        .small()
                        .color(Color32::GRAY),
                );

                ui.add_space(14.0);
                ui.heading("UserLight per-key colours");
                if l.mode != LIGHT_USER_MODE {
                    ui.label(RichText::new("Select the UserLight effect to use these colours.").color(Color32::GRAY));
                }
                let k = self.light_key_sel.min(5);
                ui.horizontal(|ui| {
                    ui.label(format!("Key {} (click a key on the picture):", k + 1));
                    ui.color_edit_button_srgb(&mut self.config.key_colors[k]);
                    if ui.button("Apply this colour to all keys").clicked() {
                        let c = self.config.key_colors[k];
                        self.config.key_colors.iter_mut().for_each(|x| *x = c);
                    }
                });
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Page: Macro editor
// ---------------------------------------------------------------------------

impl App {
    fn capture_recording(&mut self, ctx: &egui::Context) {
        let (events, mods, now) = ctx.input(|i| (i.events.clone(), i.modifiers, i.time));
        let mut new_steps = Vec::new();
        // Modifier transitions (egui does not emit key events for modifier keys).
        for (was, is, usage) in [
            (self.rec_prev_mods.ctrl, mods.ctrl, 0xE0u8),
            (self.rec_prev_mods.shift, mods.shift, 0xE1),
            (self.rec_prev_mods.alt, mods.alt, 0xE2),
        ] {
            if was != is {
                new_steps.push((usage, is));
            }
        }
        self.rec_prev_mods = mods;
        for e in events {
            match e {
                egui::Event::Key { key, physical_key, pressed, repeat, .. } => {
                    if repeat {
                        continue;
                    }
                    if let Some(u) = keymap::hid_usage(physical_key.unwrap_or(key)) {
                        new_steps.push((u, pressed));
                    }
                }
                // egui turns Ctrl+C / Ctrl+X / Ctrl+V presses into these events
                // (the release still arrives as a normal key event).
                egui::Event::Copy => new_steps.push((0x06, true)),
                egui::Event::Cut => new_steps.push((0x1B, true)),
                egui::Event::Paste(_) => new_steps.push((0x19, true)),
                _ => {}
            }
        }
        if new_steps.is_empty() {
            return;
        }
        let steps = &mut self.config.macros[self.macro_sel].steps;
        for (code, press) in new_steps {
            // The delay column is "wait after this step", so the gap since the
            // previous event is written onto the previous step.
            if let (Some(last), Some(prev)) = (self.rec_last, steps.last_mut()) {
                prev.delay_ms = if self.fixed_delay_on {
                    self.fixed_delay
                } else {
                    ((now - last) * 1000.0).clamp(1.0, 65535.0) as u16
                };
            }
            steps.push(MacroStep {
                kind: StepKind::Key,
                press,
                code,
                delay_ms: if self.fixed_delay_on { self.fixed_delay } else { 10 },
            });
            self.rec_last = Some(now);
        }
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Copy
                        | egui::Event::Cut
                        | egui::Event::Paste(_)
                )
            })
        });
    }

    fn page_macro(&mut self, ui: &mut egui::Ui) {
        let total: usize = self.config.macros.iter().map(|m| m.steps.len()).sum();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(170.0);
                ui.label(RichText::new("Macro List").strong());
                for i in 0..MACRO_SLOTS {
                    let n = self.config.macros[i].steps.len();
                    let changed = self.baseline.as_ref().map(|b| b.macros[i] != self.config.macros[i]).unwrap_or(false);
                    let txt = RichText::new(if n > 0 { format!("M{i}   ({n} steps)") } else { format!("M{i}") })
                        .color(if changed { CHANGED } else { Color32::from_gray(40) });
                    if ui
                        .add_enabled(
                            !self.recording,
                            egui::Button::selectable(self.macro_sel == i, txt).min_size(Vec2::new(160.0, 26.0)),
                        )
                        .clicked()
                    {
                        self.macro_sel = i;
                        self.step_sel = None;
                    }
                }
                ui.add_space(6.0);
                let cap = macro_capacity_steps();
                ui.label(RichText::new(format!("{total} / ~{cap} steps used")).small().color(if total > cap {
                    BAD
                } else {
                    Color32::GRAY
                }));
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.heading(format!("M{}", self.macro_sel));
                self.macro_steps_table(ui);
                ui.add_space(8.0);
                self.macro_controls(ui);
                ui.add_space(8.0);
                self.macro_add_row(ui);
            });
        });
    }

    fn macro_steps_table(&mut self, ui: &mut egui::Ui) {
        let steps = &mut self.config.macros[self.macro_sel].steps;
        egui::ScrollArea::vertical().id_salt("steps").max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("steps_grid").striped(true).num_columns(5).min_col_width(70.0).show(ui, |ui| {
                ui.label(RichText::new("#").strong());
                ui.label(RichText::new("Button").strong());
                ui.label(RichText::new("Action").strong());
                ui.label(RichText::new("Kind").strong());
                ui.label(RichText::new("Delay (ms)").strong());
                ui.end_row();
                for (i, s) in steps.iter_mut().enumerate() {
                    if ui.selectable_label(self.step_sel == Some(i), format!("{}", i + 1)).clicked() {
                        self.step_sel = Some(i);
                    }
                    ui.label(s.describe_code());
                    if ui
                        .selectable_label(false, if s.press { "press" } else { "release" })
                        .on_hover_text("click to toggle")
                        .clicked()
                    {
                        s.press = !s.press;
                    }
                    ui.label(s.kind.label());
                    ui.add(egui::DragValue::new(&mut s.delay_ms).range(0..=65535));
                    ui.end_row();
                }
            });
            if steps.is_empty() {
                ui.label(RichText::new("No steps. Record keys or add steps below.").color(Color32::GRAY));
            }
        });
    }

    fn macro_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let rec_label = if self.recording {
                RichText::new("Stop recording").color(BAD).strong()
            } else {
                RichText::new("Start recording")
            };
            if ui.button(rec_label).clicked() {
                self.recording = !self.recording;
                self.rec_last = None;
                self.rec_prev_mods = ui.ctx().input(|i| i.modifiers);
                ui.ctx().memory_mut(|m| m.stop_text_input());
            }
            ui.checkbox(&mut self.fixed_delay_on, "Fixed time");
            ui.add_enabled(
                self.fixed_delay_on,
                egui::DragValue::new(&mut self.fixed_delay).range(1..=65535).suffix(" ms"),
            );
            ui.separator();
            let steps = &mut self.config.macros[self.macro_sel].steps;
            let sel = self.step_sel.filter(|&i| i < steps.len());
            let en = sel.is_some() && !self.recording;
            if ui.add_enabled(en, egui::Button::new("Top")).clicked() {
                let i = sel.unwrap();
                let s = steps.remove(i);
                steps.insert(0, s);
                self.step_sel = Some(0);
            }
            if ui.add_enabled(en && sel != Some(0), egui::Button::new("Up")).clicked() {
                let i = sel.unwrap();
                steps.swap(i, i - 1);
                self.step_sel = Some(i - 1);
            }
            if ui
                .add_enabled(en && sel.map(|i| i + 1 < steps.len()).unwrap_or(false), egui::Button::new("Down"))
                .clicked()
            {
                let i = sel.unwrap();
                steps.swap(i, i + 1);
                self.step_sel = Some(i + 1);
            }
            if ui.add_enabled(en, egui::Button::new("Bottom")).clicked() {
                let i = sel.unwrap();
                let s = steps.remove(i);
                steps.push(s);
                self.step_sel = Some(steps.len() - 1);
            }
            if ui.add_enabled(en, egui::Button::new("Delete")).clicked() {
                steps.remove(sel.unwrap());
                self.step_sel = None;
            }
            if ui.add_enabled(!self.recording && !steps.is_empty(), egui::Button::new("Clear")).clicked() {
                steps.clear();
                self.step_sel = None;
            }
        });
        if self.recording {
            ui.label(
                RichText::new(
                    "Recording keyboard… press keys now (Win key and mouse are not captured — add them below).",
                )
                .color(BAD),
            );
        }
    }

    fn macro_add_row(&mut self, ui: &mut egui::Ui) {
        let delay = if self.fixed_delay_on { self.fixed_delay } else { 10 };
        ui.group(|ui| {
            ui.label(RichText::new("Add steps").strong());
            ui.horizontal(|ui| {
                for (m, n) in MODIFIERS {
                    let mut on = self.add_mods & m != 0;
                    if ui.toggle_value(&mut on, *n).changed() {
                        self.add_mods ^= m;
                    }
                }
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("addkey").selected_text(key_name(self.add_key)).height(320.0).show_ui(
                    ui,
                    |ui| {
                        for (u, n) in HID_KEYS.iter().filter(|(u, _)| *u < 0xE0) {
                            ui.selectable_value(&mut self.add_key, *u, *n);
                        }
                    },
                );
                if ui.button("Add keystroke (press + release)").clicked() {
                    let s = Macro::keystroke_steps(self.add_mods, self.add_key, delay);
                    self.config.macros[self.macro_sel].steps.extend(s);
                }
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("addmouse")
                    .selected_text(
                        MACRO_MOUSE_BUTTONS.iter().find(|(_, c)| *c == self.add_mouse).map(|(n, _)| *n).unwrap_or("?"),
                    )
                    .show_ui(ui, |ui| {
                        for (n, c) in MACRO_MOUSE_BUTTONS {
                            ui.selectable_value(&mut self.add_mouse, *c, *n);
                        }
                    });
                if ui.button("Add click").clicked() {
                    let steps = &mut self.config.macros[self.macro_sel].steps;
                    steps.push(MacroStep {
                        kind: StepKind::MouseButton,
                        press: true,
                        code: self.add_mouse,
                        delay_ms: delay,
                    });
                    steps.push(MacroStep {
                        kind: StepKind::MouseButton,
                        press: false,
                        code: self.add_mouse,
                        delay_ms: delay,
                    });
                }
                ui.separator();
                for (label, kind, code) in [
                    ("Scroll Up", StepKind::ScrollV, 0x01u8),
                    ("Scroll Down", StepKind::ScrollV, 0xFF),
                    ("Scroll Left", StepKind::ScrollH, 0xFF),
                    ("Scroll Right", StepKind::ScrollH, 0x01),
                ] {
                    if ui.button(label).clicked() {
                        self.config.macros[self.macro_sel].steps.push(MacroStep {
                            kind,
                            press: false,
                            code,
                            delay_ms: delay,
                        });
                    }
                }
            });
        });
    }
}

// ---------------------------------------------------------------------------
// Page: Settings (profiles, device, reset)
// ---------------------------------------------------------------------------

impl App {
    fn save_profile(&mut self) {
        let path = PathBuf::from(&self.profile_path);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut c = self.config.clone();
        c.normalize();
        match std::fs::write(&path, c.to_json()) {
            Ok(()) => self.set_status(format!("Saved profile {}", path.display()), GOOD),
            Err(e) => self.set_status(format!("Save failed: {e}"), BAD),
        }
    }

    fn load_profile(&mut self) {
        match std::fs::read_to_string(&self.profile_path)
            .map_err(|e| e.to_string())
            .and_then(|s| DeviceConfig::from_json(&s))
        {
            Ok(c) => {
                self.config = c;
                self.set_status(format!("Loaded {} — click Apply to write it to the keypad.", self.profile_path), GOOD);
            }
            Err(e) => self.set_status(format!("Load failed: {e}"), BAD),
        }
    }

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Profiles (local JSON files)");
        ui.horizontal(|ui| {
            ui.label("File:");
            ui.add(egui::TextEdit::singleline(&mut self.profile_path).desired_width(560.0));
            if ui.button("Save").clicked() {
                self.save_profile();
            }
            if ui.button("Load").clicked() {
                self.load_profile();
            }
        });
        let dir = profiles_dir();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        ui.label(RichText::new(format!("Profiles folder: {}", dir.display())).small().color(Color32::GRAY));
        ui.horizontal_wrapped(|ui| {
            for f in files {
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if ui.selectable_label(self.profile_path == f.to_string_lossy(), name).clicked() {
                    self.profile_path = f.to_string_lossy().into_owned();
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(self.baseline.is_some(), egui::Button::new("Revert editor to keypad state")).clicked() {
                if let Some(b) = &self.baseline {
                    self.config = b.clone();
                }
            }
            if ui.button("Reset editor to blank defaults").clicked() {
                self.config = DeviceConfig::default();
            }
        });

        ui.add_space(14.0);
        ui.heading("Knobs");
        ui.checkbox(
            &mut self.swap_knob,
            "Swap knob rotation labels (if clockwise/counter-clockwise appear reversed on your unit)",
        );
        ui.label(
            RichText::new("Only changes which picture label edits which slot; the bytes sent are the same.")
                .small()
                .color(Color32::GRAY),
        );

        ui.add_space(14.0);
        ui.heading("Device");
        match (&self.connected, &self.info) {
            (Some(iface), Some(i)) => {
                egui::Grid::new("info").num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
                    ui.label("Interface");
                    ui.monospace(iface);
                    ui.end_row();
                    ui.label("Software version");
                    ui.monospace(format!("firmware {:04X}, protocol {:04X}", i.firmware, i.protocol_version));
                    ui.end_row();
                    ui.label("PID");
                    ui.monospace(format!("{:04X}", i.pid));
                    ui.end_row();
                    ui.label("Profiles / layers");
                    ui.monospace(format!(
                        "{} (current {}) / {} (current {})",
                        i.profile_count, i.profile, i.layer_count, i.layer
                    ));
                    ui.end_row();
                    if !self.unavailable.is_empty() {
                        ui.label("Not readable");
                        ui.label(RichText::new(self.unavailable.join("\n")).color(CHANGED));
                        ui.end_row();
                    }
                    if !i.serial.is_empty() {
                        ui.label("Serial");
                        ui.monospace(&i.serial);
                        ui.end_row();
                    }
                });
            }
            _ => {
                ui.label("Not connected.");
            }
        }

        ui.add_space(14.0);
        ui.heading("Restore factory values");
        ui.label("Erases all key mappings, lighting and macros on the keypad.");
        if ui
            .add_enabled(self.busy.is_none(), egui::Button::new(RichText::new("Restore factory values…").color(BAD)))
            .clicked()
        {
            self.reset_text.clear();
            self.reset_dialog = true;
        }
    }

    fn page_log(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Last plan (exact outgoing frames)");
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(self.last_plan.clone());
            }
            if ui.button("Save to file").clicked() {
                let p = profiles_dir().join("last_plan.txt");
                let _ = std::fs::create_dir_all(profiles_dir());
                match std::fs::write(&p, &self.last_plan) {
                    Ok(()) => self.set_status(format!("Saved {}", p.display()), GOOD),
                    Err(e) => self.set_status(format!("Save failed: {e}"), BAD),
                }
            }
        });
        egui::ScrollArea::both().id_salt("plan").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(if self.last_plan.is_empty() {
                        "(no plan yet — click Preview / Apply)"
                    } else {
                        &self.last_plan
                    })
                    .monospace()
                    .size(11.5),
                )
                .extend(),
            );
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("HID log");
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(self.log.join("\n"));
            }
            if ui.button("Clear").clicked() {
                self.log.clear();
            }
        });
        egui::ScrollArea::both().id_salt("log").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            for l in &self.log {
                ui.add(egui::Label::new(RichText::new(l).monospace().size(11.5)).extend());
            }
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.confirm_write {
            let n = self.pending().unwrap_or(0);
            let mut open = true;
            egui::Window::new("Write to keyboard?")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(format!("{n} frame(s) will be written to the keypad's flash, then read back to verify."));
                    if self.baseline.is_none() {
                        ui.label(
                            RichText::new(
                                "The keypad has not been read, so the complete configuration will be written.",
                            )
                            .color(CHANGED),
                        );
                    }
                    ui.label(
                        RichText::new("Tip: tick “Dry run” first to see the exact bytes on the Log page.")
                            .small()
                            .color(Color32::GRAY),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Write to keyboard").strong().color(Color32::WHITE)).clicked() {
                            let _ = self.tx.send(Cmd::Apply { desired: Box::new(self.config.clone()), dry_run: false });
                            self.confirm_write = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_write = false;
                        }
                    });
                });
            if !open {
                self.confirm_write = false;
            }
        }
        if self.reset_dialog {
            let mut open = true;
            egui::Window::new("Restore factory values")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label("This erases every mapping, macro and lighting setting on the keypad.");
                    if self.dry_run {
                        ui.label(RichText::new("Dry run is on: the frame will only be logged.").color(Color32::GRAY));
                    }
                    ui.horizontal(|ui| {
                        ui.label("Type RESET to confirm:");
                        ui.text_edit_singleline(&mut self.reset_text);
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                self.reset_text == "RESET",
                                egui::Button::new(RichText::new("Restore").color(BAD)),
                            )
                            .clicked()
                        {
                            let _ = self.tx.send(Cmd::FactoryReset { dry_run: self.dry_run });
                            self.reset_dialog = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.reset_dialog = false;
                        }
                    });
                });
            if !open {
                self.reset_dialog = false;
            }
        }
    }
}
