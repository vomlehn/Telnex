//! A simulated device that moves discrete lines, on a gpio-sim dummy
//! device.
//!
//! A supported type, flown against the kernel's `gpio-sim` by
//! `tcspecial/tests/kernel-dummies.rs`, which moves the lines itself rather
//! than through this; the scan below is what the tests here cover, as the
//! I2C simulation's is.
//!
//! A discrete line is the one type of device the simulator cannot simply be
//! the far end of. A serial line has a pty; a socket has another socket; a
//! line is a wire, and nothing in user space can drive one. What the kernel
//! offers instead is `gpio-sim`: a chip whose lines exist in memory, with a
//! file per line that sets what the line is being pulled to. So the simulator
//! writes that file and the handler, watching the same chip through its
//! character device, sees an edge.
//!
//! Like `i2c-stub`, the module is the kernel's and configuring it needs root,
//! so the simulator does not make a chip: it finds one and says how to make
//! one if there is none.
//!
//! What a simulated device decides here is not bytes but a pattern. Every
//! packet interval each of its lines is pulled the other way, so a device
//! watching one line produces one event an interval and a device watching
//! three produces three. The packet and segment sizes mean nothing to it --
//! an event is sixteen bytes whatever a file says -- and neither do the
//! faults, which alter bytes that do not exist here. Said plainly rather than
//! quietly ignored: a file that asks a set of discretes to drop a tenth of
//! its packets has asked for something this kind cannot do.
//!
//! A node that gives a `sim_address` needs no chip: in a run that simulates it,
//! tcspecial reaches its lines over UDP there, and this answers for them -- see
//! [`run_gpio_udp_node`]. One datagram is one state of the lines, an ASCII `1`
//! or `0` for each in the node's order, as
//! [`tcsprotocol::node::device::gpio::state_said`] says it, both ways:
//! what the vehicle drives its lines to, and what watched lines are. The lines
//! are moved and watched as a chip's are, by the same rules; only where a level
//! goes differs.
//!
//! See [`crate::device`] for the pacing, which is common to every kind.

use std::path::{Path, PathBuf};
use tcsos::net::{SocketAddr, UdpSocket};
use tcsos::sync::Arc;
use tcsos::time::Instant;
use tcsos::wait::{Source, Waitable};

use crate::device::{could_not_simulate, DeviceConfig, DeviceStats, Pacing};
use crate::exchange::{sooner, Turns};
use crate::running::Running;

/// Where the kernel puts a simulated chip's lines: see
/// [`tcsprotocol::node::device::gpio::simulated_chips`].
const SIM_DEVICES: &str = tcsprotocol::node::device::gpio::SIM_DEVICES;

/// How many bytes a set of lines is counted as having sent or been sent:
/// the whole number with a bit for each line the vehicle reads it as.
///
/// # Arguments
///
/// * `count` - How many lines.
///
/// # Returns
///
/// That number's width.
fn lines_bytes(count: usize) -> u64 {
    tcsprotocol::link_type::Basic::lines(count)
        .width()
        .expect("a set of lines is a whole number") as u64
}

/// A simulated chip's line, as a path to write a pull to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SimulatedLine {
    /// The file that sets what the line is pulled to: `pull-up` or
    /// `pull-down`.
    pub(crate) pull: PathBuf,
}

impl SimulatedLine {
    /// The file that says what the line is: `1` or `0`, whichever drove it
    /// last -- this end's pull, or the vehicle driving it as an output.
    pub(crate) fn value(&self) -> PathBuf {
        self.pull.with_file_name("value")
    }
}

/// How long until the vehicle is tried again, where it could not be told its
/// lines or heard.
const TRY_AGAIN: tcsos::time::Duration = tcsos::time::Duration::from_millis(20);

/// Finds the simulated lines of a chip, where the kernel has any.
///
/// Where they are is tcsprotocol's to say, once, for everything that looks:
/// see [`tcsprotocol::node::device::gpio::simulated_chips`]. The chip is
/// matched by its node's name, not its number, which is given out as chips
/// appear, exactly as an `i2c-stub` adapter's bus is.
///
/// # Arguments
///
/// * `devices` - Where to look, given so that a test can hand over a tree
///               of its own: the scan is the part of this that can be checked
///               without the module loaded.
/// * `chip`    - The character device a handler was told to open, such as
///               `/dev/gpiochip3`.
/// * `lines`   - The offsets of the lines wanted on it.
///
/// # Returns
///
/// The wanted lines of the matching chip, or `None` if no simulated chip is
/// that one or `devices` cannot be read.
pub(crate) fn lines_of(
    devices: &Path,
    chip: &str,
    lines: &[u32],
) -> Option<Vec<SimulatedLine>> {
    let dir = tcsprotocol::node::device::gpio::simulated_chip(devices, chip)?;
    Some(
        lines
            .iter()
            .map(|line| SimulatedLine {
                pull: dir.join(format!("sim_gpio{line}")).join("pull"),
            })
            .collect(),
    )
}

/// What to say when there is no simulated chip to be.
///
/// The two commands that make one, as the I2C simulation names its module: a
/// configuration that runs on one machine and not the next is a set whose
/// kernel was set up differently, and the message is the whole of what says
/// which.
pub(crate) fn how_to_make_one(chip: &str) -> String {
    format!(
        "no dummy GPIO chip is at {chip}. Load the module with \
         \"modprobe gpio-sim\" and make a chip through configfs under \
         /sys/kernel/config/gpio-sim, which needs root; the chip's node has to \
         be the one this device names"
    )
}

/// Runs a simulated device that moves discrete lines, or watches them
/// where the vehicle drives them.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_gpio_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let lines = match lines_of(
        Path::new(SIM_DEVICES),
        &config.address,
        &config.gpio_lines,
    ) {
        Some(lines) => lines,
        None => {
            could_not_simulate(&config, how_to_make_one(&config.address));
            return;
        }
    };
    config.standing.made();

    if config.driven {
        watch_driven_lines(&config, &running, &stats, &lines);
        return;
    }
    if let Some(world @ crate::node::physical::Attachment::Pulls { .. }) =
        &config.attachment
    {
        pull_to_the_world(&config, world, &running, &stats, &lines);
        return;
    }

    // What each line is being pulled to, which is what moving it means.
    let mut high = false;

    let mut turns = Turns::default();
    while running.is_on() {
        let pacing = Pacing::read(&config);

        // Nothing is read: these are inputs, which is why a GPIO device
        // cannot be triggered. A device whose interval is nought is a chip
        // whose lines do not move, as a device with no interval is silent
        // everywhere else.
        if turns.take(&pacing) {
            high = !high;
            let pull = if high { "pull-up" } else { "pull-down" };

            let mut moved = 0u64;
            for line in &lines {
                match tcsos::fs::write(&line.pull, pull) {
                    Ok(()) => moved += 1,
                    Err(e) => {
                        eprintln!(
                            "{}: cannot move {}: {e}",
                            config.name,
                            line.pull.display()
                        );
                    }
                }
            }

            if moved > 0 {
                let mut guard = stats.lock().unwrap();
                // What the vehicle reads of the lines is one number of their
                // width: what this device produces is not bytes a file chose.
                guard.bytes_sent += lines_bytes(lines.len());
                guard.a_packet_has_gone(pull.as_bytes());
            }
        }

        running.wait_on(Source::NONE, turns.next(&Pacing::read(&config)));
    }
}

/// Answers for discrete lines over UDP, at their node's `sim_address`, with no
/// chip.
///
/// Lines the vehicle drives are taken from what it sends, as a chip's are
/// read from its values: where they all agree it is a decision, and the part
/// they are joined to in the world is driven by it; a change is counted as a
/// datum received. Lines the vehicle watches are said whenever they change --
/// to what the world says they sense, or every packet interval the other way
/// where they are joined to nothing -- and again to a vehicle that has just
/// said where it is, by an empty datagram.
///
/// # Arguments
///
/// * `config`  - The device's configuration: its address and port are the
///               `sim_address`.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_gpio_udp_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let at = format!("{}:{}", config.address, config.port);
    let socket = match UdpSocket::bind(&at).and_then(|socket| {
        socket.set_nonblocking(true)?;
        Ok(socket)
    }) {
        Ok(socket) => socket,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("cannot answer for its lines at {at}: {e}"),
            );
            return;
        }
    };
    config.standing.made();

    let count = config.gpio_lines.len();
    let mut vehicle: Option<SocketAddr> = None;
    let mut datagram = [0u8; tcsprotocol::node::device::gpio::MOST_LINES + 1];
    // What the vehicle last drove the lines to, and what watched lines were
    // last said to be: nothing yet, so the first of each counts.
    let mut driven: Option<u64> = None;
    let mut said: Option<u64> = None;
    // What watched lines are to be: from the world, or the pattern.
    let mut levels = vec![false; count];
    let mut high = false;
    let mut moved = Instant::now();

    // Whether the vehicle could not be told, and is to be told again.
    let mut untold = false;

    while running.is_on() {
        // Lines the vehicle drives are moved by what it sends and nothing
        // else. Watched lines also follow the world, which says when it
        // foresees a change, or move every packet interval.
        let mut until = untold.then(|| Instant::now() + TRY_AGAIN);
        if !config.driven {
            let pacing = Pacing::read(&config);
            let moves = match &config.attachment {
                Some(world) => world.next_change(),
                None => {
                    pacing.produces().then(|| moved + pacing.packet_interval)
                }
            };
            until = sooner(until, moves.filter(|_| pacing.sending));
        }
        running.wait_on(socket.source(), until);
        match socket.recv_from(&mut datagram) {
            Ok((0, from)) => {
                // A hello: say the lines again, to where it came from.
                vehicle = Some(from);
                said = None;
            }
            Ok((n, from)) => {
                vehicle = Some(from);
                if config.driven {
                    took_a_drive(
                        &config,
                        &stats,
                        count,
                        &datagram[..n],
                        &mut driven,
                    );
                }
            }
            Err(ref e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::ConnectionRefused
                ) => {}
            Err(e) => {
                eprintln!(
                    "{}: cannot hear the vehicle at {at}: {e}",
                    config.name
                );
                running.wait(TRY_AGAIN);
            }
        }
        if config.driven {
            continue;
        }

        let pacing = Pacing::read(&config);
        let now = match &config.attachment {
            Some(world @ crate::node::physical::Attachment::Pulls { .. }) => {
                if pacing.sending && world.levels(&mut levels) {
                    Some(
                        levels.iter().enumerate().fold(0u64, |bits, (n, l)| {
                            bits | (u64::from(*l) << n)
                        }),
                    )
                } else {
                    said
                }
            }
            _ => {
                if pacing.sending
                    && pacing.produces()
                    && moved.elapsed() >= pacing.packet_interval
                {
                    high = !high;
                    moved = Instant::now();
                }
                Some(if high { (1u64 << count) - 1 } else { 0 })
            }
        };
        untold = false;
        if let (Some(to), Some(now)) = (vehicle, now) {
            if said != Some(now) {
                let state =
                    tcsprotocol::node::device::gpio::state_said(count, now);
                match socket.send_to(&state, to) {
                    Ok(_) => {
                        said = Some(now);
                        let mut guard = stats.lock().unwrap();
                        guard.bytes_sent += lines_bytes(count);
                        guard.a_packet_has_gone(&state);
                    }
                    Err(e) => {
                        eprintln!(
                            "{}: cannot tell the vehicle at {to} what its \
                             lines are: {e}",
                            config.name
                        );
                        untold = true;
                    }
                }
            }
        }
    }
}

/// Takes what the vehicle drove its lines to, from a datagram.
///
/// Where every line agrees it is a decision, and the part the lines are
/// joined to in the world is driven by it, each time -- the part keeps the
/// latest, and an unpowered one stays off -- and a change is counted as a
/// datum received. A datagram that is not a state of the lines is said, and
/// taken for nothing.
///
/// # Arguments
///
/// * `config`   - The device's configuration.
/// * `stats`    - Where a change is counted.
/// * `count`    - How many lines the node has.
/// * `datagram` - What arrived.
/// * `driven`   - What the lines were last driven to, which this updates.
fn took_a_drive(
    config: &DeviceConfig,
    stats: &tcsos::sync::Mutex<DeviceStats>,
    count: usize,
    datagram: &[u8],
    driven: &mut Option<u64>,
) {
    let now = match tcsprotocol::node::device::gpio::state_read(count, datagram)
    {
        Ok(now) => now,
        Err(why) => {
            eprintln!("{}: the vehicle sent {why}", config.name);
            return;
        }
    };
    // The lines as the one number they are, which is what the world is
    // driven with: see `physical::driven`.
    crate::node::physical::driven(
        &config.attachment,
        &config.name,
        &now.to_be_bytes(),
    );
    if *driven != Some(now) {
        *driven = Some(now);
        let mut guard = stats.lock().unwrap();
        guard.a_packet_has_come(datagram);
        guard.bytes_recv += lines_bytes(count);
    }
}

/// Pulls each line of a chip to what the world says it senses -- a line on a
/// heater, high while the heater is heating -- rather than to a pattern.
///
/// Looked at when the world changes, and every packet interval, and a line is
/// moved only when what it senses changes, so the vehicle, polling or
/// watching for edges, reads what the part is doing as it does it.
/// While the device is disabled in its panel its lines are left where they
/// are, as a disabled device sends nothing.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `world`   - What its lines are pulled to: an `Attachment::Pulls`.
/// * `running` - Cleared to stop it.
/// * `stats`   - Where each move is counted.
/// * `lines`   - The chip's lines, from [`lines_of`], in the node's order.
fn pull_to_the_world(
    config: &DeviceConfig,
    world: &crate::node::physical::Attachment,
    running: &Running,
    stats: &tcsos::sync::Mutex<DeviceStats>,
    lines: &[SimulatedLine],
) {
    // Made here, before the loop, and reused: what each line is to be, and
    // what it was last pulled to -- nothing yet, so the first look pulls
    // every line.
    let mut levels = vec![false; lines.len()];
    let mut pulled: Vec<Option<bool>> = vec![None; lines.len()];
    let mut turns = Turns::default();
    while running.is_on() {
        let pacing = Pacing::read(config);
        turns.take(&pacing);
        if pacing.sending && world.levels(&mut levels) {
            let mut moved = 0u64;
            for ((line, &level), was) in
                lines.iter().zip(&levels).zip(pulled.iter_mut())
            {
                if *was == Some(level) {
                    continue;
                }
                let pull = if level { "pull-up" } else { "pull-down" };
                match tcsos::fs::write(&line.pull, pull) {
                    Ok(()) => {
                        moved += 1;
                        *was = Some(level);
                    }
                    Err(e) => eprintln!(
                        "{}: cannot move {}: {e}",
                        config.name,
                        line.pull.display()
                    ),
                }
            }
            if moved > 0 {
                let mut guard = stats.lock().unwrap();
                guard.bytes_sent += lines_bytes(lines.len());
                guard.a_packet_has_gone(b"pulled");
            }
        }
        // Until what a line senses can have changed: the model says when it
        // foresees a change, and wakes this device when something is driven.
        running.wait_on(
            Source::NONE,
            sooner(turns.next(&Pacing::read(config)), world.next_change()),
        );
    }
}

/// Watches the lines of a chip the vehicle drives -- a heater, a valve -- and
/// counts each time it moves them: see [`DrivenLines`].
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it.
/// * `stats`   - Where each move is counted.
/// * `lines`   - The chip's lines, from [`lines_of`].
fn watch_driven_lines(
    config: &DeviceConfig,
    running: &Running,
    stats: &tcsos::sync::Mutex<DeviceStats>,
    lines: &[SimulatedLine],
) {
    let mut driven = DrivenLines::new(lines);
    while running.is_on() {
        driven.look(config, stats);
        // Polled, gpio-sim saying nothing when the vehicle drives a line.
        running.wait(
            config
                .polling_interval
                .unwrap_or(tcsprotocol::sim_config::GPIO_POLLING_INTERVAL),
        );
    }
}

/// The lines of a chip the vehicle drives, and what they were at the last
/// look.
///
/// The vehicle drives them as outputs, and gpio-sim keeps what each line is
/// in its `value`, so what the vehicle decided can be read back without being
/// in its way. A move is the lines' values, one byte each, `1` or `0`; where
/// they all agree it is a decision, and the heater it is joined to in the
/// world is driven by it, as one reached over a socket is.
///
/// Disabled -- its panel's button off -- the part is unpowered: a move is
/// counted, as every simulated device counts what arrives, and kept as the
/// latest decision, and the part stays off until it is enabled. See
/// [`crate::node::physical::Power`].
struct DrivenLines {
    /// Each line's `value` file, in the node's order.
    values: Vec<PathBuf>,
    /// What each line was at the last look, `1` or `0`: meaningless until
    /// there has been one.
    was: Vec<u8>,
    /// What each line is at this look. Made once, and reused by each.
    now: Vec<u8>,
    /// Whether there has been no look yet. The first only learns what the
    /// lines are: nothing has moved.
    first: bool,
}

impl DrivenLines {
    /// Makes the lines ready to be looked at.
    ///
    /// # Arguments
    ///
    /// * `lines` - The chip's lines, from [`lines_of`].
    ///
    /// # Returns
    ///
    /// The lines, not looked at yet.
    fn new(lines: &[SimulatedLine]) -> Self {
        Self {
            values: lines.iter().map(SimulatedLine::value).collect(),
            was: vec![0; lines.len()],
            now: vec![0; lines.len()],
            first: true,
        }
    }

    /// Looks at the lines once, and where they have moved since the last
    /// look drives the world by them and counts a datum received.
    ///
    /// # Arguments
    ///
    /// * `config` - The device's configuration.
    /// * `stats`  - Where a move is counted.
    fn look(
        &mut self,
        config: &DeviceConfig,
        stats: &tcsos::sync::Mutex<DeviceStats>,
    ) {
        use std::io::Read;

        let mut read = [0u8; 4];
        for (path, value) in self.values.iter().zip(self.now.iter_mut()) {
            // Opened each time, as a sysfs attribute is read: its value is
            // what it is when it is opened.
            let high = tcsos::fs::File::open(path)
                .and_then(|mut file| file.read(&mut read))
                .is_ok_and(|n| n > 0 && read[0] == b'1');
            *value = if high { b'1' } else { b'0' };
        }
        if self.now != self.was && !self.first {
            // The lines as the one number they are, lowest first.
            let bits = self
                .now
                .iter()
                .enumerate()
                .filter(|(_, &v)| v == b'1')
                .fold(0u64, |bits, (n, _)| bits | 1 << n);
            crate::node::physical::driven(
                &config.attachment,
                &config.name,
                &bits.to_be_bytes(),
            );
            let mut guard = stats.lock().unwrap();
            guard.a_packet_has_come(&self.now);
            guard.bytes_recv += lines_bytes(self.now.len());
        }
        self.first = false;
        self.was.copy_from_slice(&self.now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{SimulatedDevice, MOST};
    use tcsos::sync::atomic::AtomicBool;

    /// A simulated chip is found by the node it became, not by its number.
    ///
    /// Which is the whole of the scan: a `gpio-sim` chip's node is numbered as
    /// chips appear, so the number a device set names is not an identity -- the
    /// same reason the I2C simulation scans for its adapter rather than
    /// assuming one.
    #[test]
    fn a_simulated_chip_is_found_by_the_node_it_became() {
        let tree = tempfile::tempdir().expect("a tree of our own");

        // Something that is not a simulated chip, to be passed over.
        tcsos::fs::create_dir(tree.path().join("serial8250"))
            .expect("another device");

        // And one that is, gpiochip3, whose lines the kernel puts in a
        // directory of the chip's name under its gpio-sim device.
        let bank = tree.path().join("gpio-sim.1").join("gpiochip3");
        tcsos::fs::create_dir_all(&bank).expect("the chip");
        // And another simulated chip, which is not the one wanted.
        tcsos::fs::create_dir_all(tree.path().join("gpio-sim.0/gpiochip1"))
            .expect("another chip");

        let found = lines_of(tree.path(), "/dev/gpiochip3", &[0, 5])
            .expect("the dummy chip at gpiochip3");
        assert_eq!(
            found,
            vec![
                SimulatedLine {
                    pull: bank.join("sim_gpio0").join("pull")
                },
                SimulatedLine {
                    pull: bank.join("sim_gpio5").join("pull")
                },
            ]
        );

        // A chip with no dummy device behind it is not found, which is what
        // the message below is for.
        assert_eq!(lines_of(tree.path(), "/dev/gpiochip9", &[0]), None);
    }

    /// A chip the vehicle drives is watched: each time its lines move, a
    /// datum is counted as received, and nothing is counted while they stay.
    #[test]
    fn a_driven_chip_counts_each_move_of_its_lines() {
        use tcsos::sync::atomic::AtomicU32;
        use tcsos::sync::{Arc, Mutex};

        let tree = tempfile::tempdir().expect("a tree of our own");
        let lines: Vec<SimulatedLine> = [0]
            .iter()
            .map(|n| {
                let dir = tree.path().join(format!("sim_gpio{n}"));
                tcsos::fs::create_dir_all(&dir).unwrap();
                tcsos::fs::write(dir.join("value"), "0\n").unwrap();
                SimulatedLine {
                    pull: dir.join("pull"),
                }
            })
            .collect();
        let config = DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "heaters".to_string(),
            protocol: crate::device::DeviceProtocol::Gpio,
            address: "/dev/gpiochip3".to_string(),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: vec![0],
            triggered: false,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(0)),
            segment_size: Arc::new(AtomicU32::new(0)),
            packet_interval_ms: Arc::new(AtomicU32::new(0)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(AtomicBool::new(true)),
            standing: Default::default(),
            driven: true,
            polling_interval: None,
            evdev: None,
            usb: None,
        };
        let stats = Mutex::new(DeviceStats::default());
        let received = || stats.lock().unwrap().packets_recv;
        let mut driven = DrivenLines::new(&lines);

        driven.look(&config, &stats);
        driven.look(&config, &stats);
        assert_eq!(received(), 0, "nothing has moved");
        for line in &lines {
            tcsos::fs::write(line.value(), "1\n").unwrap();
        }
        driven.look(&config, &stats);
        assert_eq!(received(), 1, "the line moved");
        driven.look(&config, &stats);
        assert_eq!(received(), 1, "and stayed");
    }

    /// A device of discrete lines answered for over UDP, for the tests
    /// below: no world, sending, at a port of its own on the loopback
    /// interface.
    ///
    /// # Arguments
    ///
    /// * `driven`   - Whether the vehicle drives the lines.
    /// * `lines`    - Their offsets.
    /// * `interval` - Its packet interval, in milliseconds.
    ///
    /// # Returns
    ///
    /// The configuration, and its address.
    fn over_udp(
        driven: bool,
        lines: Vec<u32>,
        interval: u32,
    ) -> (DeviceConfig, SocketAddr) {
        use tcsos::sync::atomic::AtomicU32;

        let at = SocketAddr::from(([127, 0, 0, 1], tcs_testing::free()));
        let config = DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "lines".to_string(),
            protocol: crate::device::DeviceProtocol::GpioUdp,
            address: at.ip().to_string(),
            port: at.port(),
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: lines,
            triggered: false,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(0)),
            segment_size: Arc::new(AtomicU32::new(0)),
            packet_interval_ms: Arc::new(AtomicU32::new(interval)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(AtomicBool::new(true)),
            standing: Default::default(),
            driven,
            polling_interval: None,
            evdev: None,
            usb: None,
        };
        (config, at)
    }

    /// Lines the vehicle drives over UDP are taken from what it sends, a
    /// change counted as a datum received and a repeat not.
    #[test]
    fn lines_driven_over_udp_count_each_change() {
        let (config, at) = over_udp(true, vec![4, 5], 0);
        let mut device = SimulatedDevice::new(config);
        device.start_and_wait();
        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a socket");

        // A repeat, and what is not a state of the two lines, which is said
        // and taken for nothing, each between two changes. The device takes
        // them in the order they were sent, so once it has counted the last
        // change it has taken every one of them.
        for state in [&b"11"[..], b"11", b"00", b"1", b"11"] {
            vehicle.send_to(state, at).expect("sent");
        }
        assert!(
            device.within(MOST, |stats| {
                stats.packets_recv >= 3 && stats.last_recv.data() == b"11"
            }),
            "the last change was never counted"
        );
        device.stop();
        assert_eq!(device.stats().packets_recv, 3, "each change, and no more");
    }

    /// Lines the vehicle watches over UDP, joined to nothing, are said to the
    /// vehicle once it says where it is, and every packet interval the other
    /// way, every line together.
    #[test]
    fn lines_watched_over_udp_are_said_as_they_move() {
        let (config, at) = over_udp(false, vec![3, 7], 50);
        let mut device = SimulatedDevice::new(config);
        device.start_and_wait();
        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a socket");
        vehicle
            .set_read_timeout(Some(tcsos::time::Duration::from_secs(1)))
            .expect("a timeout");

        vehicle.send_to(&[], at).expect("the hello");
        let mut said = [0u8; 8];
        let mut states = Vec::new();
        for _ in 0..3 {
            let n = vehicle.recv(&mut said).expect("a state");
            states.push(said[..n].to_vec());
        }
        assert!(
            states.iter().all(|s| s == b"11" || s == b"00"),
            "{states:?}"
        );
        assert!(states.windows(2).all(|w| w[0] != w[1]), "{states:?}");

        device.stop();
    }

    /// With no simulated chip at all, nothing is found.
    #[test]
    fn with_no_simulated_chip_nothing_is_found() {
        let tree = tempfile::tempdir().expect("an empty tree");
        assert_eq!(lines_of(tree.path(), "/dev/gpiochip0", &[0]), None);
    }

    /// The message says how to make a chip, and which chip was wanted.
    ///
    /// A device set that runs on one machine and not the next is a set whose
    /// kernel was set up differently, and this is what says so rather than
    /// leaving a panel at nought with no reason.
    #[test]
    fn the_message_says_how_to_make_a_chip() {
        let said = how_to_make_one("/dev/gpiochip3");
        assert!(
            said.contains("/dev/gpiochip3")
                && said.contains("modprobe gpio-sim")
                && said.contains("root"),
            "the message should name the chip, the module and the privilege: \
             {said}"
        );
    }

    /// Moving a line writes what the kernel reads as a pull.
    ///
    /// Against files of our own, which is as far as this can go without the
    /// module: what the kernel does with `pull-up` is the kernel's, and what
    /// this is responsible for is writing the word to the right file.
    #[test]
    fn moving_a_line_writes_a_pull() {
        let tree = tempfile::tempdir().expect("a tree of our own");
        let bank = tree.path().join("gpio-sim.0").join("gpiochip0");
        tcsos::fs::create_dir_all(bank.join("sim_gpio2")).expect("the line");

        let lines =
            lines_of(tree.path(), "/dev/gpiochip0", &[2]).expect("the line");
        tcsos::fs::write(&lines[0].pull, "pull-up")
            .expect("the line is pulled up");

        assert_eq!(
            tcsos::fs::read_to_string(&lines[0].pull)
                .expect("what it is pulled to"),
            "pull-up"
        );
    }
}
