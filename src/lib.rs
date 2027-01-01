//! MiniKeyboardCfg core library.
//!
//! Offline, user-space configuration of the 6D83:DCFA mini keypad over USB HID.
//! No network code: the only I/O is hidapi and local files.

pub mod device;
pub mod keycodes;
pub mod model;
pub mod ops;
pub mod protocol;
