//! Stand-ins, where there is no Linux, for the simulations that need one of
//! Linux's devices: a pseudo-terminal, an i2c-stub bus, a SocketCAN
//! interface, a Unix-domain socket and the rest.
//!
//! Each Linux-only module has, on every other platform, a module of the same
//! name in `super` that gives these under its own functions' names. Code
//! every platform builds then calls `crate::node::device::i2c::run_i2c_node`
//! and the rest as it stands, with no platform test of its own: a call
//! marked Linux-only one place and not another is what broke tcs-sim's build
//! for a web page once, unseen for two days. The test below holds each
//! stand-in to the signature of what it stands in for, in an ordinary Linux
//! build.

use crate::device::{could_not_simulate, DeviceConfig, DeviceStats};
use crate::running::Running;
use tcsos::sync::{Arc, Mutex};
use tcsprotocol::simulate::Judged;

/// Says that the device could not be simulated here, as every simulation
/// says why it could not, and returns.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Unused: there is nothing to stop.
/// * `stats`   - Unused: nothing is sent or received.
pub fn run_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<Mutex<DeviceStats>>,
) {
    let _ = (running, stats);
    could_not_simulate(
        &config,
        "this kind of device is simulated with one of Linux's devices, \
         which a web page does not have"
            .to_string(),
    );
}

/// What an I2C device's endpoint is judged where there is no i2c-stub to
/// link its path to: what was found, unchanged, as on Linux where no stub
/// is loaded.
///
/// # Arguments
///
/// * `node_type` - The device's node type.
/// * `simulate`  - Its `simulate` in the simulator file, if it is named.
/// * `found`     - What was found at its endpoint.
///
/// # Returns
///
/// `found`.
pub fn linked_to_a_stub(
    node_type: &str,
    simulate: Option<bool>,
    found: Judged,
) -> Judged {
    let _ = (node_type, simulate);
    found
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::node::device as real;

    /// Each stand-in has the signature of what it stands in for. A fault
    /// here is a compile error, in the Linux build every change is tested
    /// with, rather than one only a web page's build would find.
    #[test]
    fn each_stand_in_has_its_simulations_signature() {
        type Run = fn(DeviceConfig, Arc<Running>, Arc<Mutex<DeviceStats>>);
        let runs: [Run; 11] = [
            run_node,
            real::usb::run_usb_node,
            real::evdev::run_evdev_node,
            real::can::run_can_node,
            real::device_file::run_device_file_node,
            real::i2c::run_i2c_node,
            real::iio::run_iio_node,
            real::rpmsg::run_rpmsg_node,
            real::serial::run_serial_node,
            real::spi::run_spi_node,
            real::network::unix::run_unix_stream_node,
        ];
        let _ = (runs, real::network::unix::run_unix_dgram_node as Run);
        type Linked = fn(&str, Option<bool>, Judged) -> Judged;
        let _: [Linked; 2] = [linked_to_a_stub, real::i2c::linked_to_a_stub];
    }
}
