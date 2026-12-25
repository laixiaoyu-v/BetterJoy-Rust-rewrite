//! Platform-independent BetterJoy core. Windows HID and virtual-controller
//! backends can build on these types without coupling protocol logic to a GUI.

pub mod auto_bias;
pub mod config;
pub mod controller;
pub mod dsu;
pub mod hid;
pub mod hidhide;
pub mod imu;
#[cfg(windows)]
pub mod keyinput;
pub mod keymap;
#[cfg(windows)]
pub mod main_window;
#[cfg(windows)]
pub mod mouse;
#[cfg(windows)]
pub mod reassign;
pub mod report;
#[cfg(windows)]
pub mod skin;
#[cfg(windows)]
pub mod xoutput;

pub const NINTENDO_VENDOR_ID: u16 = 0x057e;
pub const PRODUCT_PRO_CONTROLLER: u16 = 0x2009;
