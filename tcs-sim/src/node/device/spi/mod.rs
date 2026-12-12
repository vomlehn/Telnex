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

use std::io::{Read, Write};
use tcsos::sync::atomic::{AtomicBool, Ordering};
use tcsos::sync::Arc;
use tcsos::time::Instant;

use crate::device::{
    a_packet, could_not_simulate, ignore_this_request, lateness,
    send_in_segments, wait_out_packet, wait_while_running, DeviceConfig,
    DeviceStats, Pacing, Produce,
};
use crate::pty::SimulatedNode;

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
    running: Arc<AtomicBool>,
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

    let mut rng = rand::thread_rng();
    // Packets that have gone, which the faults that are counted rather than
    // random ask about.
    let mut sent = 0u64;

    while running.load(Ordering::SeqCst) {
        let started = Instant::now();
        let pacing = Pacing::read(&config);

        // Whatever the handler has sent this way.
        let mut buf = vec![0u8; 4096];
        let mut asked = 0;
        if let Ok(n) = node.master.read(&mut buf) {
            if n > 0 {
                asked = n;
                let mut guard = stats.lock().unwrap();
                guard.a_packet_has_come(&buf[..n]);
                guard.bytes_recv += n as u64;
            }
        }

        if pacing.a_packet_is_due(config.triggered, asked)
            && !ignore_this_request(&config, &mut rng)
        {
            let late = lateness(&config, &mut rng);
            let packet = match a_packet(&config, &pacing, sent, &mut rng) {
                Produce::Send(packet) => packet,
                // Dropped, or gone quiet: nothing goes, and nothing
                // is counted, because nothing moved.
                Produce::Nothing => Vec::new(),
            };
            // However late this one is being made, before it goes.
            wait_while_running(late, &running);
            let (bytes, whole) = send_in_segments(
                &packet,
                pacing.segment_size,
                pacing.segment_interval,
                &running,
                &mut |segment| node.master.write(segment),
            );

            if bytes > 0 {
                let mut guard = stats.lock().unwrap();
                guard.bytes_sent += bytes;
                if whole {
                    guard.a_packet_has_gone(&packet);
                    sent += 1;
                }
            }
        }

        wait_out_packet(&pacing, started, &running);
    }

    // The link goes with the node; see SimulatedNode::drop.
    drop(node);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceProtocol, SimulatedDevice};
    use std::path::{Path, PathBuf};
    use tcsos::fs::File;
    use tcsos::linux::pty::make_raw;
    use tcsos::sync::atomic::AtomicU32;
    use tcsos::time::Duration;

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
            triggered: false,
        });
        simulated.start().expect("the device starts");

        let deadline = Instant::now() + Duration::from_secs(5);
        while !tcsos::fs::is_symlink(&path) && Instant::now() < deadline {
            tcsos::thread::sleep(Duration::from_millis(10));
        }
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
        let deadline = Instant::now() + Duration::from_secs(5);
        while got.len() < 12 && Instant::now() < deadline {
            match (&node).read(&mut buf) {
                Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                _ => tcsos::thread::sleep(Duration::from_millis(10)),
            }
        }

        // Stopped first: the device counts what it wrote after writing it,
        // so the bytes can be read here before they are counted. Stopping
        // waits for its thread, and the count with it.
        simulated.stop();
        let stats = simulated.stats();

        assert!(got.len() >= 12, "only {} bytes arrived", got.len());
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
