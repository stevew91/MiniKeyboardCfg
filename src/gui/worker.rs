//! Background thread that owns the HID device, so the UI never blocks on USB I/O.

use minikb::device::{self, HidTransport, LogEntry, OfflineTransport, Transport};
use minikb::model::DeviceConfig;
use minikb::ops::{self, ReadParts, Snapshot};
use std::sync::mpsc::{Receiver, Sender};

pub enum Cmd {
    Connect,
    Read,
    /// Plan against the last read-back and either log it (dry-run) or send + verify.
    Apply {
        desired: Box<DeviceConfig>,
        dry_run: bool,
    },
    FactoryReset {
        dry_run: bool,
    },
}

pub enum Evt {
    Busy(Option<String>),
    Connected(String),
    Disconnected(String),
    /// A fresh read of the keypad. `load_into_editor` = replace the editor contents.
    Snapshot {
        snap: Box<Snapshot>,
        load_into_editor: bool,
    },
    Plan {
        text: String,
        frames: usize,
        dry_run: bool,
    },
    Applied {
        diffs: Vec<String>,
    },
    Progress(usize, usize),
    Log(Vec<LogEntry>),
    Error(String),
    Info(String),
}

struct Worker {
    tx: Sender<Evt>,
    ctx: eframe::egui::Context,
    api: Option<hidapi::HidApi>,
    dev: Option<HidTransport>,
    baseline: Option<Snapshot>,
}

impl Worker {
    fn send(&self, e: Evt) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }

    fn flush_log(&mut self) {
        let log = match self.dev.as_mut() {
            Some(d) => d.take_log(),
            None => Vec::new(),
        };
        if !log.is_empty() {
            self.send(Evt::Log(log));
        }
    }

    fn fail(&mut self, context: &str, e: device::Error) {
        self.flush_log();
        // A timeout on one command is not a lost connection; only a USB error is.
        let lost = matches!(e, device::Error::Hid(_));
        self.send(Evt::Error(format!("{context}: {e}")));
        if lost {
            self.dev = None;
            self.baseline = None;
            self.send(Evt::Disconnected("connection lost — click Connect".into()));
        }
    }

    fn connect(&mut self) {
        self.dev = None;
        self.baseline = None;
        if self.api.is_none() {
            match device::new_api() {
                Ok(a) => self.api = Some(a),
                Err(e) => return self.send(Evt::Error(format!("cannot start HID: {e}"))),
            }
        }
        let api = self.api.as_mut().unwrap();
        let _ = api.refresh_devices();
        match HidTransport::open(api, true) {
            Ok(d) => {
                let summary = d.info.summary();
                self.dev = Some(d);
                self.send(Evt::Connected(summary));
                self.read(true);
            }
            Err(e) => self.send(Evt::Disconnected(e.to_string())),
        }
    }

    fn read(&mut self, load_into_editor: bool) {
        if self.dev.is_none() {
            return self.send(Evt::Error("not connected".into()));
        }
        self.send(Evt::Busy(Some("Reading keypad…".into())));
        let dev = self.dev.as_mut().unwrap();
        let r = ops::read_snapshot(dev, ReadParts::ALL);
        self.flush_log();
        match r {
            Ok(s) => {
                self.baseline = Some(s.clone());
                self.send(Evt::Snapshot { snap: Box::new(s), load_into_editor });
            }
            Err(e) => self.fail("read failed", e),
        }
    }

    fn apply(&mut self, desired: DeviceConfig, dry_run: bool) {
        let plan = match ops::plan(self.baseline.as_ref(), &desired) {
            Ok(p) => p,
            Err(errs) => return self.send(Evt::Error(format!("cannot apply:\n{}", errs.join("\n")))),
        };
        self.send(Evt::Plan { text: plan.dump(), frames: plan.frames.len(), dry_run });

        if dry_run {
            // Push the frames through the same gate as a real write so the
            // log shows exactly what would go out — but nothing is sent.
            let r = match self.dev.as_mut() {
                Some(d) => {
                    d.set_dry_run(true);
                    ops::execute(d, &plan, |_, _| {})
                }
                None => {
                    let mut off = OfflineTransport::default();
                    let r = ops::execute(&mut off, &plan, |_, _| {});
                    let log = off.take_log();
                    self.send(Evt::Log(log));
                    r
                }
            };
            self.flush_log();
            if let Err(e) = r {
                self.send(Evt::Error(format!("dry-run: {e}")));
            } else {
                self.send(Evt::Info(format!("Dry run: {} frame(s) logged, nothing sent.", plan.frames.len())));
            }
            return;
        }

        if self.dev.is_none() {
            return self.send(Evt::Error("not connected — connect first, or turn on Dry run".into()));
        }
        if plan.is_empty() {
            return self.send(Evt::Info("Keypad already matches — nothing to write.".into()));
        }
        self.send(Evt::Busy(Some(format!("Writing {} frame(s)…", plan.frames.len()))));
        let dev = self.dev.as_mut().unwrap();
        dev.set_dry_run(false);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let r = ops::execute(dev, &plan, |i, n| {
            let _ = tx.send(Evt::Progress(i, n));
            ctx.request_repaint();
        });
        dev.set_dry_run(true);
        self.flush_log();
        if let Err(e) = r {
            return self.fail("write failed", e);
        }
        self.send(Evt::Busy(Some("Verifying (read-back)…".into())));
        let dev = self.dev.as_mut().unwrap();
        let r = ops::verify(dev, &desired);
        self.flush_log();
        match r {
            Ok((snap, diffs)) => {
                self.baseline = Some(snap.clone());
                self.send(Evt::Snapshot { snap: Box::new(snap), load_into_editor: false });
                self.send(Evt::Applied { diffs });
            }
            Err(e) => self.fail("verify failed", e),
        }
    }

    fn factory_reset(&mut self, dry_run: bool) {
        if dry_run {
            let mut off = OfflineTransport::default();
            let _ = ops::factory_reset(&mut off, "RESET");
            let log = off.take_log();
            self.send(Evt::Log(log));
            return self.send(Evt::Info("Dry run: factory-reset frame logged, nothing sent.".into()));
        }
        let Some(dev) = self.dev.as_mut() else {
            return self.send(Evt::Error("not connected".into()));
        };
        dev.set_dry_run(false);
        let r = ops::factory_reset(dev, "RESET");
        dev.set_dry_run(true);
        self.flush_log();
        match r {
            Ok(()) => {
                self.send(Evt::Info("Factory reset sent. Re-reading…".into()));
                std::thread::sleep(std::time::Duration::from_millis(800));
                self.read(true);
            }
            Err(e) => self.fail("factory reset failed", e),
        }
    }
}

pub fn spawn(ctx: eframe::egui::Context, rx: Receiver<Cmd>, tx: Sender<Evt>) {
    std::thread::Builder::new()
        .name("hid-worker".into())
        .spawn(move || {
            let mut w = Worker { tx, ctx, api: None, dev: None, baseline: None };
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    Cmd::Connect => w.connect(),
                    Cmd::Read => w.read(true),
                    Cmd::Apply { desired, dry_run } => w.apply(*desired, dry_run),
                    Cmd::FactoryReset { dry_run } => w.factory_reset(dry_run),
                }
                w.send(Evt::Busy(None));
            }
        })
        .expect("spawn worker thread");
}
