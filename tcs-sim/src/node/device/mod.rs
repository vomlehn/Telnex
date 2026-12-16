//! The simulations of what the vehicle carries.
//!
//! One per device kind, each putting at the far end of a node the thing the
//! node expects to find: a pseudo-terminal where a serial line would be, a
//! socket where a network device would be, a file where a device file would
//! be.

pub mod bluetooth;
#[cfg(target_os = "linux")]
pub mod can;
#[cfg(target_os = "linux")]
pub mod device_file;
pub mod evdev;
pub mod gpio;
#[cfg(target_os = "linux")]
pub mod i2c;
pub mod i2c_tmass;
#[cfg(target_os = "linux")]
pub mod iio;
pub mod network;
pub mod phc;
#[cfg(target_os = "linux")]
pub mod rpmsg;
#[cfg(target_os = "linux")]
pub mod serial;
#[cfg(target_os = "linux")]
pub mod spi;
pub mod spi_tmass;
pub mod usb;
pub mod v4l2;

// Where there is no Linux, each Linux-only module above is one of these,
// giving the stand-ins in `absent` under its own functions' names, so that
// the code every platform builds calls it without a platform test of its
// own. Built on Linux too for its test, which holds each stand-in to what it
// stands in for.
#[cfg(any(not(target_os = "linux"), test))]
pub mod absent;
/// A CAN device's simulation, which needs Linux's SocketCAN.
#[cfg(not(target_os = "linux"))]
pub mod can {
    pub use super::absent::run_node as run_can_node;
}
/// A device file's simulation, which needs a Linux path to lead to it.
#[cfg(not(target_os = "linux"))]
pub mod device_file {
    pub use super::absent::run_node as run_device_file_node;
}
/// An I2C device's simulation, which needs Linux's i2c-stub.
#[cfg(not(target_os = "linux"))]
pub mod i2c {
    pub use super::absent::linked_to_a_stub;
    pub use super::absent::run_node as run_i2c_node;
}
/// An IIO device's simulation, which needs Linux's Industrial I/O.
#[cfg(not(target_os = "linux"))]
pub mod iio {
    pub use super::absent::run_node as run_iio_node;
}
/// An rpmsg device's simulation, which needs Linux's rpmsg devices.
#[cfg(not(target_os = "linux"))]
pub mod rpmsg {
    pub use super::absent::run_node as run_rpmsg_node;
}
/// A serial line's simulation, which needs a Linux pseudo-terminal.
#[cfg(not(target_os = "linux"))]
pub mod serial {
    pub use super::absent::run_node as run_serial_node;
}
/// An SPI device's simulation, which needs Linux's spidev.
#[cfg(not(target_os = "linux"))]
pub mod spi {
    pub use super::absent::run_node as run_spi_node;
}
