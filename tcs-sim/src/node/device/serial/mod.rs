//! A simulated device at the far end of a serial line, by way of a pty.
//!
//! The one kind of hardware the simulator can honestly be. A pseudo-terminal
//! is a pair: a master, which this end holds, and a slave, which is a device
//! file with a line discipline behind it -- so a handler opens the slave, sets
//! it to the rate and framing its configuration gives, and reads and writes it
//! exactly as it would a real port. Whatever is written to the master arrives
//! there.
//!
//! What a pty cannot be is the line itself. The kernel accepts a data rate and
//! then ignores it: bytes cross at memory speed whatever the configuration
//! says, so a simulated line tests the handler's reading and writing and the
//! terms it sets, and says nothing about whether 115200 is too fast for the
//! cable. That is what a cable is for.
//!
//! The slave's name is the kernel's to choose -- `/dev/pts/4` and the like --
//! and the configuration names a port, so the path the handler was told to
//! open is made a symbolic link to the slave for as long as the device runs.
//! A path that is anything other than a link the simulator made is left alone
//! and reported: a simulator that unlinked `/dev/ttyS0` to simulate it
//! would be worse than one that could not.
//!
//! See [`crate::device`] for the pacing, which is common to every kind.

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

/// Runs a simulated device on a serial line.
///
/// As every other kind: a packet every packet interval, in segments, from
/// Start until Stop. What a handler reads is the slave side of the pty, which
/// is a device file with a line discipline -- so the bytes arrive as bytes on
/// a port, not as datagrams with edges.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_serial_node(
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let mut line = match SimulatedNode::open(
        &format!("{}: a serial line", config.name),
        &config.address,
    ) {
        Ok(line) => line,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to simulate a serial line: {}", e),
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

        // Whatever the handler has written down the line.
        let mut buf = vec![0u8; 4096];
        let mut asked = 0;
        if let Ok(n) = line.master.read(&mut buf) {
            if n > 0 {
                asked = n;
                let mut guard = stats.lock().unwrap();
                guard.a_packet_has_come(&buf[..n]);
                guard.bytes_recv += n as u64;
            }
        }

        // And a packet of this device's own. A segment is a write rather
        // than a datagram: a line has no edges, so what divides a packet for
        // a handler reading one is when the bytes arrive, which is what the
        // segment interval decides.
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
                &mut |segment| line.master.write(segment),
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

    // The link goes with the line; see SimulatedLine::drop. Named here so
    // that it is plain the line is not merely dropped at the end of a scope.
    drop(line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{
        arrives_within, DeviceProtocol, SimulatedDevice, MOST,
    };
    use std::path::{Path, PathBuf};
    use tcsos::fs::File;
    use tcsos::linux::fs::symlink;
    use tcsos::linux::pty::make_raw;
    use tcsos::sync::atomic::AtomicU32;

    /// Makes a path in the temporary directory unique to this process and
    /// test thread.
    ///
    /// # Arguments
    ///
    /// * `name` - What the path is for, which is part of its name.
    ///
    /// # Returns
    ///
    /// The path, which nothing has made yet.
    fn a_path(name: &str) -> PathBuf {
        tcsos::env::temp_dir().join(format!(
            "tcs-sim-{name}-{}-{:?}",
            tcsos::process::id(),
            tcsos::thread::current().id()
        ))
    }

    /// Makes a simulated serial device that sends a packet every 200 ms in
    /// segments 40 ms apart.
    ///
    /// # Arguments
    ///
    /// * `path`    - The path a handler opens, which the device makes lead
    ///               to its pty.
    /// * `packet`  - Its packet size in bytes.
    /// * `segment` - Its segment size in bytes.
    ///
    /// # Returns
    ///
    /// The device, not yet started.
    fn device_at(path: &Path, packet: u32, segment: u32) -> SimulatedDevice {
        SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Serial,
            address: path.display().to_string(),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(packet)),
            segment_size: Arc::new(AtomicU32::new(segment)),
            packet_interval_ms: Arc::new(AtomicU32::new(200)),
            segment_interval_ms: Arc::new(AtomicU32::new(40)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            triggered: false,
        })
    }

    /// The configured path leads to a line a handler can open, and the data a
    /// handler reads there is the packets the device is producing.
    ///
    /// This is what the simulator could not do at all: a serial handler had no
    /// far end to talk to, so a tcspecial configuration with a line in it could
    /// be run only against real hardware.
    #[test]
    fn a_serial_device_is_a_line_the_configured_path_leads_to() {
        let path = a_path("line");
        let mut device = device_at(&path, 12, 5);
        device.start_and_wait();
        assert!(
            tcsos::fs::is_symlink(&path),
            "{} is not a link to anything",
            path.display()
        );
        let slave = tcsos::fs::read_link(&path).expect("where it leads");
        assert!(
            slave.starts_with("/dev/pts/"),
            "it leads to {}, which is not a pty slave",
            slave.display()
        );

        // Open it as the handler does, and read what the device is sending.
        // Raw, so that nothing is waiting for a line of text: this is the
        // same thing SerialEndpoint does when it applies the configured
        // terms.
        let port = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .expect("the line opens");
        make_raw(&port).expect("it takes raw terms");

        let mut got = Vec::new();
        let mut buf = [0u8; 64];
        while got.len() < 12 {
            assert!(
                arrives_within(&port, MOST),
                "only {} bytes arrived",
                got.len()
            );
            let n = (&port).read(&mut buf).expect("what arrived");
            got.extend_from_slice(&buf[..n]);
        }

        // Stopped first: the device counts what it wrote after writing it,
        // so the bytes can be read here before they are counted. Stopping
        // waits for its thread, and the count with it.
        device.stop();
        let stats = device.stats();

        assert!(
            stats.bytes_sent >= 12,
            "the device counted {} bytes sent",
            stats.bytes_sent
        );

        // And the link goes when the device does, rather than pointing at a
        // pty that no longer exists.
        assert!(
            !tcsos::fs::is_symlink(&path),
            "{} outlived the line it led to",
            path.display()
        );
    }

    /// A real device at the configured path is left alone, and said to be
    /// there. A simulator that unlinked /dev/ttyS0 to simulate it would
    /// be worse than one that could not.
    #[test]
    fn a_real_device_at_the_path_is_left_alone() {
        let real = Path::new("/dev/null");
        let e = match SimulatedNode::open(
            "a serial line",
            &real.display().to_string(),
        ) {
            Ok(_) => panic!("a real device is not ours to displace"),
            Err(e) => e,
        };
        assert!(
            e.contains("real serial device")
                || e.contains("not a link the simulator made"),
            "the refusal does not say what is there: {e}"
        );
        assert!(tcsos::fs::path_exists(real), "/dev/null was displaced");
    }

    /// A file somebody else put there is likewise left alone.
    #[test]
    fn a_file_at_the_path_is_left_alone() {
        let path = a_path("occupied");
        tcsos::fs::write(&path, b"not a line").expect("a file in the way");

        let e = match SimulatedNode::open(
            "a serial line",
            &path.display().to_string(),
        ) {
            Ok(_) => panic!("a file is not ours to displace"),
            Err(e) => e,
        };
        assert!(e.contains("already exists"), "{e}");
        assert_eq!(
            tcsos::fs::read(&path).expect("it is still there"),
            b"not a line"
        );

        tcsos::fs::remove_file(&path).ok();
    }

    /// A link left by a run that was killed rather than stopped is replaced:
    /// it points at a pty that is gone.
    #[test]
    fn a_link_from_an_earlier_run_is_replaced() {
        let path = a_path("stale");
        tcsos::fs::remove_file(&path).ok();
        symlink("/dev/pts/999", &path).expect("a stale link");

        let line =
            SimulatedNode::open("a serial line", &path.display().to_string())
                .expect("a link of our own making is ours to replace");
        assert_eq!(
            tcsos::fs::read_link(&path).expect("where it leads now"),
            Path::new(line.slave())
        );
        drop(line);
        assert!(!tcsos::fs::is_symlink(&path));
    }
}
