//! Linux's implementation of what `tcsos` offers, and what Linux alone
//! has.

pub mod att;
pub mod bluetooth;
pub mod can;
pub mod child;
pub mod env;
pub mod evdev;
pub mod fs;
pub mod gpio;
pub mod hdlc;
pub mod i2c;
mod inotify;
pub mod interfaces;
mod ioctl;
pub mod local;
pub mod memory;
pub mod net;
pub mod phc;
pub mod process;
pub mod pty;
pub mod raw_gadget;
pub mod serial;
pub mod signals;
pub mod spi;
pub mod sync;
pub mod thread;
pub mod time;
pub mod usbfs;
pub mod v4l2;
pub mod wait;
