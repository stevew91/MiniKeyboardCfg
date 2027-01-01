//! MiniKeyboardCfg — native configurator for the 6D83:DCFA mini keypad.
//! Offline only: no network code, USB HID + local files.

// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gui;

fn main() -> eframe::Result {
    gui::run()
}
