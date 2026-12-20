//! Platform-independent BetterJoy core. Windows HID and virtual-controller
//! backends can build on these types without coupling protocol logic to a GUI.

pub mod controller;
pub mod dsu;
pub mod hid;
pub mod imu;
pub mod report;
#[cfg(windows)]
pub mod xoutput;

pub const NINTENDO_VENDOR_ID: u16 = 0x057e;
pub const PRODUCT_JOY_CON_LEFT: u16 = 0x2006;
pub const PRODUCT_JOY_CON_RIGHT: u16 = 0x2007;
pub const PRODUCT_PRO_CONTROLLER: u16 = 0x2009;
pub const PRODUCT_SNES_CONTROLLER: u16 = 0x2017;
