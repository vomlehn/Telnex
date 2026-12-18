//! A simulated device playing a SPI peripheral.
//!
//! The one kind with nothing to be. A serial line has a pty, which is a line
//! in everything but its rate. A device on a bus has the kernel's `i2c-stub`,
//! which really does answer an address with a register bank. There is no
//! equivalent for SPI: no module emulates a peripheral, because a peripheral
//! is a thing a controller clocks, and nothing in user space can be clocked.
//!
//! So the simulated device is a pty, as for a serial line, and the difference
//! is worth being plain about. The bytes are real: a packet the simulator
//! writes arrives at the handler, in the segments it was divided into, at the
//! pace the simulator file gives. The clocking is not simulated at all --
//! there is no clock, no mode, no chip select and no word width -- and a
//! handler that opens this finds a node that will not take its terms and says
//! so.
//!
//! What that tests is the handler's reading and writing of a peripheral, and
//! the pacing of a device that produces data in blocks. What it cannot test
//! is whether the peripheral would stand being clocked that way, which is a
//! question for the peripheral.
//!
//! See [`crate::device`] for the pacing, and [`crate::pty`] for the pty.

use tcsos::sync::Arc;

use crate::device::{could_not_simulate, DeviceConfig, DeviceStats};
use crate::exchange::exchange;
use crate::pty::SimulatedNode;
use crate::running::Running;

/// Runs a simulated device on a SPI link.
///
/// As every other kind: a packet every packet interval, in segments, from Start
/// until Stop. A segment is one write, which is as near as a simulated device
/// gets to a transfer: a real peripheral answers a transfer the controller
/// starts, and this one simply has the bytes ready.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_spi_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let mut node = match SimulatedNode::open(
        &format!("{}: a SPI peripheral", config.name),
        &config.address,
    ) {
        Ok(node) => node,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to simulate a SPI peripheral: {}", e),
            );
            return;
        }
    };
    config.standing.made();

    // The link goes with it: see SimulatedNode::drop.
    exchange(&config, &running, &stats, &mut node);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{
        arrives_within, DeviceProtocol, SimulatedDevice, MOST,
    };
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use tcsos::fs::File;
    use tcsos::linux::pty::make_raw;
    use tcsos::sync::atomic::AtomicU32;

    /// Makes a path in the temporary directory unique to this process and
    /// test thread.
    ///
    /// # Returns
    ///
    /// The path, which nothing has made yet.
    fn a_path() -> PathBuf {
        tcsos::env::temp_dir().join(format!(
            "tcs-sim-spi-{}-{:?}",
            tcsos::process::id(),
            tcsos::thread::current().id()
        ))
    }

    /// The configured path leads to a node the handler can open, and the data
    /// there is the packets the device is producing.
    ///
    /// Which is all a simulated peripheral can offer: the bytes, in their
    /// segments, at their pace. Nothing here says anything about a clock,
    /// because there is nothing here that has one.
    #[test]
    fn a_spi_device_is_a_node_the_configured_path_leads_to() {
        let path = a_path();
        let mut simulated = SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Spi,
            address: path.display().to_string(),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(5)),
            packet_interval_ms: Arc::new(AtomicU32::new(200)),
            segment_interval_ms: Arc::new(AtomicU32::new(40)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            triggered: false,
            evdev: None,
            usb: None,
        });
        simulated.start_and_wait();
        assert!(
            tcsos::fs::is_symlink(&path),
            "{} is not a link to anything",
            path.display()
        );
        assert!(
            tcsos::fs::read_link(&path)
                .expect("where it leads")
                .starts_with("/dev/pts/"),
            "it does not lead to a pty slave"
        );

        let node = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .expect("the node opens");
        make_raw(&node).expect("it takes raw terms");

        let mut got = Vec::new();
        let mut buf = [0u8; 64];
        while got.len() < 12 {
            assert!(
                arrives_within(&node, MOST),
                "only {} bytes arrived",
                got.len()
            );
            let n = (&node).read(&mut buf).expect("what arrived");
            got.extend_from_slice(&buf[..n]);
        }

        // Stopped first: the device counts what it wrote after writing it,
        // so the bytes can be read here before they are counted. Stopping
        // waits for its thread, and the count with it.
        simulated.stop();
        let stats = simulated.stats();

        assert!(
            stats.bytes_sent >= 12,
            "the device counted {} bytes sent",
            stats.bytes_sent
        );
        assert!(
            !tcsos::fs::is_symlink(&path),
            "{} outlived the node it led to",
            path.display()
        );
    }

    /// A real device at the path is left alone, as for every kind that stands
    /// in for hardware: see device::make_the_path_lead_to.
    #[test]
    fn a_real_device_at_the_path_is_left_alone() {
        let e = match SimulatedNode::open("a SPI peripheral", "/dev/null") {
            Ok(_) => panic!("a real device is not ours to displace"),
            Err(e) => e,
        };
        assert!(
            e.contains("real serial device")
                || e.contains("not a link the simulator made"),
            "{e}"
        );
        assert!(tcsos::fs::path_exists(Path::new("/dev/null")));
    }
}
