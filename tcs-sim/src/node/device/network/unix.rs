//! The far end of a Unix-domain socket, played by the simulator.
//!
//! The easiest of the kinds to play: the socket is a real one, and the
//! simulator can simply be its far end. There is no emulation here and
//! nothing the simulation leaves out -- unlike a bus, a line, or a
//! peripheral, where a simulated or dummy device had to be found and
//! something had to be given up.
//!
//! What a Unix socket does bring is a path, and which end owns it differs by
//! protocol, because which end binds does:
//!
//! * A stream device listens, as a TCP one does, so the simulator binds the
//!   path the handler was told to connect to. The path is the device's.
//! * A datagram device sends first, as a UDP one does, so the handler binds
//!   that path and the simulator binds one of its own beside it -- a datagram
//!   socket needs a path of its own to be answered at, which a UDP one gets
//!   for nothing from its port.
//!
//! Either way the file outlives the process that bound it, so what is already
//! at a path is looked at before binding: a socket nothing answers is one a
//! killed run left and is replaced, a socket something answers belongs to
//! something running and is left alone, and anything else is left for the bind
//! to refuse. Tcspecial applies the same rule to the paths it binds; see
//! `endpoint_unix`.
//!
//! See [`crate::device`] for the pacing, which is common to every kind.

use std::path::{Path, PathBuf};
use tcsos::linux::net::{
    UnixDatagram, UnixListener, UnixSocketAddr, UnixStream,
};
use tcsos::sync::Arc;
use tcsos::wait::{Source, Waitable};

use crate::device::{could_not_simulate, DeviceConfig, DeviceStats};
use crate::exchange::{exchange, Link, Listens, StreamLink};
use crate::running::Running;

/// What a datagram device's own path is called, given the handler's.
///
/// Derived rather than configured: nothing in a tcspecial configuration names
/// it, and nothing needs to -- the handler learns where its device is from the
/// first datagram, as it does over UDP. Beside the handler's path so that the
/// two are plainly a pair when something goes wrong and somebody is looking at
/// a directory.
fn a_path_of_its_own(handler: &str) -> PathBuf {
    PathBuf::from(format!("{handler}.device"))
}

/// A socket bound at a path, which is removed with it.
struct BoundPath {
    path: PathBuf,
}

impl Drop for BoundPath {
    /// Take the file away with the socket. One left behind is what the next
    /// run has to clear before it can bind, and a path that still looks
    /// bound is a path nothing answers.
    fn drop(&mut self) {
        let _ = tcsos::fs::remove_file(&self.path);
    }
}

/// Makes a path available to bind, or says what is in the way.
///
/// See the module comment. This is tcs-sim's copy of a rule tcspecial applies
/// to its own binds; the two crates share no code and the rule is four lines,
/// so it is written twice rather than made into a dependency.
///
/// # Arguments
///
/// * `path` - The path to be bound.
///
/// # Returns
///
/// Nothing, once the path is free: nothing was there, or a socket nothing
/// answered on has been removed.
///
/// # Errors
///
/// A message if something other than a socket is there, a live socket is,
/// or a dead one cannot be removed.
fn clear_a_dead_socket(path: &Path) -> Result<(), String> {
    let found = match tcsos::fs::symlink_metadata(path) {
        Ok(found) => found,
        // Nothing there, which is the ordinary case.
        Err(_) => return Ok(()),
    };

    if !tcsos::linux::net::is_a_socket(&found) {
        return Err(format!(
            "{} already exists and is not a socket, so the simulator will not \
             take its place",
            path.display()
        ));
    }

    // A datagram sent to it is the question: a live socket takes it, a dead
    // one answers that there is nothing there.
    let probe = UnixDatagram::unbound()
        .map_err(|e| format!("no socket to ask with: {e}"))?;
    match probe.send_to(&[], path) {
        Ok(_) => Err(format!(
            "{} is a socket something is already listening on: another \
             simulator, or a handler, is using that path",
            path.display()
        )),
        Err(_) => {
            eprintln!(
                "{} is a socket nothing answers, left by a run that was killed \
                 rather than stopped; replacing it",
                path.display()
            );
            tcsos::fs::remove_file(path).map_err(|e| {
                format!("{} cannot be replaced: {e}", path.display())
            })
        }
    }
}

impl Listens for UnixListener {
    type Stream = UnixStream;

    fn take(&self) -> std::io::Result<UnixStream> {
        let (stream, _) = self.accept()?;
        stream.set_nonblocking(true)?;
        Ok(stream)
    }
}

/// A datagram device's link.
struct DatagramLink {
    /// Its socket, whose reads and writes do not wait.
    socket: UnixDatagram,
    /// Where its packets go, for a device that speaks first.
    handler: Option<PathBuf>,
    /// Who last asked, for one that answers: where its answer goes.
    asker: Option<UnixSocketAddr>,
}

impl Link for DatagramLink {
    fn source(&self) -> Option<Source> {
        Some(self.socket.source())
    }

    fn receive(&mut self, into: &mut [u8]) -> usize {
        match self.socket.recv_from(into) {
            Ok((n, from)) => {
                self.asker = Some(from);
                n
            }
            Err(_) => 0,
        }
    }

    fn send(&mut self, segment: &[u8]) -> std::io::Result<usize> {
        // A send before the handler has bound its path fails, and is
        // counted as nothing sent: the handler is not there yet.
        match (&self.handler, &self.asker) {
            (Some(handler), _) => self.socket.send_to(segment, handler),
            (None, Some(asker)) => self.socket.send_to_addr(segment, asker),
            (None, None) => Err(std::io::ErrorKind::NotConnected.into()),
        }
    }
}

/// Runs a simulated Unix-domain stream device.
///
/// The simulator listens at the configured path and the handler connects to
/// it, as for TCP. Nothing is sent until there is a connection to send it on,
/// and from then on a packet goes every packet interval whether anything has
/// been received or not.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_unix_stream_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let path = PathBuf::from(&config.address);
    if let Err(e) = clear_a_dead_socket(&path) {
        could_not_simulate(
            &config,
            format!("failed to play a Unix stream device: {}", e),
        );
        return;
    }

    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to listen at {}: {}", path.display(), e),
            );
            return;
        }
    };
    let _bound = BoundPath { path: path.clone() };
    listener.set_nonblocking(true).ok();
    config.standing.made();
    eprintln!(
        "{}: a Unix stream device is listening at {}",
        config.name,
        path.display()
    );

    exchange(&config, &running, &stats, &mut StreamLink::new(listener));
}

/// Runs a simulated Unix-domain datagram device.
///
/// The handler binds the configured path and this end sends to it, as for UDP
/// and for the same reason: a datagram connect tells the far end nothing, and
/// a device produces data because it is running rather than because it was
/// asked. A path of its own is bound so that the handler can answer.
///
/// A device that is asked is the other way round: the vehicle speaks first,
/// so this end binds the configured path and answers whoever asked.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_unix_dgram_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let handler = PathBuf::from(&config.address);

    // A heater is the other way round, exactly as it is over UDP. It sends
    // nothing -- being driven is the whole of what it is for -- so the
    // vehicle cannot learn where it is from a datagram and sends to the path
    // the configuration gives instead. Then this end is the one that has to
    // be findable, so it binds that path rather than one of its own.
    //
    // The vehicle's end is unbound, so nothing arrives here from a path:
    // see `tcspecial::node::device::network::unix::UnixDatagramEndpoint::
    // reaching`.
    if config.driven
        || config
            .attachment
            .as_ref()
            .is_some_and(crate::node::physical::Attachment::drives)
    {
        run_driven_unix_dgram_node(config, running, stats, &handler);
        return;
    }
    // And a device that is asked waits at the path as a heater does: the
    // vehicle speaks first, with its trigger, and the answer goes back to
    // the name it asked from. The rule is the vehicle's own.
    let speaks_first =
        tcsprotocol::graph::interface::speaks_first(true, config.triggered);

    // The path this end answers from: the one the simulator file asked for,
    // or one beside the handler's. A file that says nothing gets the second,
    // which is what every simulator file asked for before this could be
    // stated. A device that is asked is found at the configuration's path.
    let mine = match config.own_address.as_deref() {
        _ if !speaks_first => handler.clone(),
        Some(path) => PathBuf::from(path),
        None => a_path_of_its_own(&config.address),
    };

    if let Err(e) = clear_a_dead_socket(&mine) {
        could_not_simulate(
            &config,
            format!("failed to play a Unix datagram device: {}", e),
        );
        return;
    }

    let socket = match UnixDatagram::bind(&mine) {
        Ok(socket) => socket,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to bind {}: {}", mine.display(), e),
            );
            return;
        }
    };
    let _bound = BoundPath { path: mine.clone() };
    socket.set_nonblocking(true).ok();
    config.standing.made();
    if speaks_first {
        eprintln!(
            "{}: a Unix datagram device at {} is sending to {}",
            config.name,
            mine.display(),
            handler.display()
        );
    } else {
        eprintln!(
            "{}: a Unix datagram device is waiting to be asked at {}",
            config.name,
            mine.display()
        );
    }
    let mut link = DatagramLink {
        socket,
        handler: speaks_first.then_some(handler),
        asker: None,
    };
    exchange(&config, &running, &stats, &mut link);
}

/// Plays a datagram actuator: a device the vehicle drives and never
/// reads.
///
/// The mirror of `run_driven_udp_node`, and the same loop with the sending
/// taken out: whatever the vehicle writes is counted and acted on, and
/// nothing goes the other way. The pacing is still the file's, and for a
/// device that sends nothing it means the one thing left -- how often it
/// looks for what the vehicle decided.
///
/// This end binds the path the configuration names, which is where the
/// vehicle's end sends. The dead-socket rule applies to it as it does to
/// every path this crate binds, and the path is unlinked when the device
/// goes.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
/// * `at`      - The path to bind, which the vehicle's end sends to.
fn run_driven_unix_dgram_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
    at: &Path,
) {
    if let Err(e) = clear_a_dead_socket(at) {
        could_not_simulate(
            &config,
            format!("failed to play a driven Unix datagram device: {}", e),
        );
        return;
    }

    let socket = match UnixDatagram::bind(at) {
        Ok(socket) => socket,
        Err(e) => {
            could_not_simulate(
                &config,
                format!(
                    "failed to wait for the vehicle at {}: {}",
                    at.display(),
                    e
                ),
            );
            return;
        }
    };
    let _bound = BoundPath {
        path: at.to_path_buf(),
    };
    socket.set_nonblocking(true).ok();
    config.standing.made();
    eprintln!(
        "{}: a driven Unix datagram device is waiting at {}",
        config.name,
        at.display()
    );

    let mut link = DatagramLink {
        socket,
        handler: None,
        asker: None,
    };
    exchange(&config, &running, &stats, &mut link);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceProtocol, SimulatedDevice, MOST};
    use std::io::Read;
    use tcsos::sync::atomic::AtomicU32;
    use tcsos::time::{Duration, Instant};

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
            "tcs-sim-unix-{name}-{}-{:?}",
            tcsos::process::id(),
            tcsos::thread::current().id()
        ))
    }

    /// Makes a simulated Unix-domain device sending twelve-byte packets every
    /// 100 ms, in five-byte segments 20 ms apart.
    ///
    /// # Arguments
    ///
    /// * `path`     - The configured path.
    /// * `protocol` - Stream or datagram.
    ///
    /// # Returns
    ///
    /// The device, not yet started.
    fn device_at(path: &Path, protocol: DeviceProtocol) -> SimulatedDevice {
        SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol,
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
            packet_interval_ms: Arc::new(AtomicU32::new(100)),
            segment_interval_ms: Arc::new(AtomicU32::new(20)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            triggered: false,
            evdev: None,
            usb: None,
        })
    }

    /// A stream device listens where the handler was told to connect, and
    /// sends once connected.
    #[test]
    fn a_stream_device_listens_and_sends_once_connected() {
        let path = a_path("stream");
        tcsos::fs::remove_file(&path).ok();

        let mut device = device_at(&path, DeviceProtocol::UnixStream);
        device.start_and_wait();
        assert!(
            tcsos::fs::path_exists(&path),
            "{} was never bound",
            path.display()
        );

        // Playing the handler.
        let mut handler =
            UnixStream::connect(&path).expect("the handler connects");
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut got = Vec::new();
        let mut buf = [0u8; 64];
        while got.len() < 12 {
            let n = handler.read(&mut buf).expect("a segment");
            assert_ne!(n, 0, "the device closed the connection");
            got.extend_from_slice(&buf[..n]);
        }

        // Stopped first: the device counts a packet once the whole of it has
        // been written, which can be a moment after its last byte has
        // arrived here. Stopping waits for its thread, and the count with
        // it.
        device.stop();
        let stats = device.stats();

        assert!(got.len() >= 12, "only {} bytes arrived", got.len());
        assert!(stats.bytes_sent >= 12, "{} bytes counted", stats.bytes_sent);

        // The socket file goes with the device, rather than being left for
        // the next run to clear.
        assert!(
            !tcsos::fs::path_exists(&path),
            "{} outlived the device",
            path.display()
        );
    }

    /// A datagram device sends to where the handler waits, unprompted, from a
    /// path of its own so that it can be answered.
    #[test]
    fn a_datagram_device_sends_to_where_the_handler_waits() {
        let path = a_path("dgram");
        tcsos::fs::remove_file(&path).ok();
        tcsos::fs::remove_file(a_path_of_its_own(&path.display().to_string()))
            .ok();

        // Playing the handler, which is the end that binds.
        let handler = UnixDatagram::bind(&path).expect("the handler binds");
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut device = device_at(&path, DeviceProtocol::UnixDgram);
        device.start_and_wait();

        // Twelve bytes in fives, one datagram each, and nothing was said to
        // it first.
        let mut sizes = Vec::new();
        let mut buf = [0u8; 64];
        let mut from = None;
        while sizes.len() < 6 {
            let (n, who) = handler.recv_from(&mut buf).expect("a segment");
            sizes.push(n);
            from = who.as_pathname().map(|p| p.to_path_buf());
        }

        device.stop();

        let ended = sizes.iter().position(|&n| n == 2).unwrap_or_else(|| {
            panic!("no segment was the short last one: {sizes:?}")
        });
        assert_eq!(
            &sizes[ended + 1..ended + 4],
            &[5, 5, 2][..],
            "twelve bytes in fives did not arrive as 5, 5 and 2: {sizes:?}"
        );

        // And it has a path, so the handler can answer it.
        assert_eq!(
            from,
            Some(a_path_of_its_own(&path.display().to_string())),
            "the device sent from an unnamed socket, which cannot be answered"
        );

        tcsos::fs::remove_file(&path).ok();
    }

    /// A device that is asked waits at the path the configuration names, and
    /// answers the name it was asked from -- which the vehicle's end has,
    /// outside the filesystem, so that it can be answered.
    #[test]
    fn an_asked_datagram_device_waits_at_its_path_and_answers_the_asker() {
        let path = a_path("asked");
        tcsos::fs::remove_file(&path).ok();
        let mut device = SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "temp".to_string(),
            protocol: DeviceProtocol::UnixDgram,
            address: path.display().to_string(),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: true,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(10)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            evdev: None,
            usb: None,
        });
        device.start_and_wait();

        // The vehicle's end, named outside the filesystem as it is aboard.
        let name = format!("tcs-sim-asked-{}", tcsos::process::id());
        let vehicle = UnixDatagram::bind_addr(
            &tcsos::linux::net::abstract_address(name.as_bytes())
                .expect("a name"),
        )
        .expect("the vehicle's end binds");
        vehicle
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut buf = [0u8; 64];
        vehicle.send_to(b"READ", &path).expect("the trigger goes");
        let n = vehicle.recv(&mut buf).expect("an answer");
        device.stop();
        assert_eq!(n, 12, "a packet of twelve bytes, in one segment");

        tcsos::fs::remove_file(&path).ok();
    }

    /// A socket file left by a run that was killed is replaced: the path is
    /// the address, and a dead socket at it would stop every run from then on.
    /// A driven datagram device waits where the vehicle sends, and the
    /// heater it is joined to warms its zone by what arrives.
    ///
    /// The case the ordinary arrangement cannot serve: a heater sends nothing,
    /// so the vehicle cannot learn where it is and sends to the path the
    /// configuration names -- which means this end has to be waiting there.
    /// Bound the other way round, the vehicle's write would have had nowhere
    /// to land and the zone would never have warmed.
    #[test]
    fn a_driven_datagram_device_waits_where_the_vehicle_sends() {
        use crate::node::physical::tests::zone_world;
        use crate::node::physical::Attachment;

        let path = a_path("driven");
        tcsos::fs::remove_file(&path).ok();

        let (world, place) = zone_world();
        let temperature = place("zone.temperature");
        let cold = world.read(temperature, Instant::now());

        // A heater at the path the configuration names, looking for what the
        // vehicle decided every 20 ms -- which is all pacing means for a
        // device that sends nothing.
        let mut device = SimulatedDevice::new(DeviceConfig {
            depends: None,
            chip: None,
            attachment: Some(Attachment::Drives {
                world: world.clone(),
                place: place("heater_1.on"),
                unit: None,
                power: Arc::new(crate::node::physical::Power::new(true, true)),
                basic: None,
            }),
            thermostats: Vec::new(),
            name: "heaters_1".to_string(),
            protocol: DeviceProtocol::UnixDgram,
            address: path.display().to_string(),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(1)),
            segment_size: Arc::new(AtomicU32::new(1)),
            packet_interval_ms: Arc::new(AtomicU32::new(20)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            evdev: None,
            usb: None,
        });
        device.start_and_wait();

        // The vehicle's end: unbound, sending where the file says the device
        // is.
        let vehicle = UnixDatagram::unbound().expect("the vehicle's socket");
        vehicle
            .send_to(&[1], &path)
            .expect("the heater is driven on");
        // The world is driven before the datagram is counted.
        assert!(
            device.within(MOST, |stats| stats.packets_recv == 1),
            "the heater never took what it was sent"
        );

        // Warming, which is the whole of what a heater does: three kelvin a
        // second, so the world is asked what it will be a tenth of a second
        // from now, which is plenty to tell from nothing.
        let warmed = world
            .read(temperature, Instant::now() + Duration::from_millis(100));
        assert!(
            warmed > cold,
            "the zone should have warmed from {cold}, and is at {warmed}"
        );

        device.stop();
        tcsos::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_dead_socket_is_replaced() {
        let path = a_path("stale");
        tcsos::fs::remove_file(&path).ok();
        drop(UnixListener::bind(&path).expect("a socket to abandon"));
        assert!(
            tcsos::fs::path_exists(&path),
            "the file should outlive the socket"
        );

        clear_a_dead_socket(&path)
            .expect("a dead socket is not a reason to refuse");
        assert!(!tcsos::fs::path_exists(&path), "it was not cleared");
    }

    /// A socket something is listening on is not taken: two devices at one
    /// path is a configuration to report.
    #[test]
    fn a_live_socket_is_not_taken() {
        let path = a_path("live");
        tcsos::fs::remove_file(&path).ok();
        let live =
            UnixDatagram::bind(&path).expect("a socket that is listening");

        let e =
            clear_a_dead_socket(&path).expect_err("a live socket is not ours");
        assert!(e.contains("already listening"), "{e}");

        drop(live);
        tcsos::fs::remove_file(&path).ok();
    }

    /// Anything that is not a socket is left alone and said to be there.
    #[test]
    fn a_file_that_is_not_a_socket_is_left_alone() {
        let path = a_path("file");
        tcsos::fs::write(&path, b"not a socket").expect("a file in the way");

        let e = clear_a_dead_socket(&path).expect_err("a file is not ours");
        assert!(e.contains("not a socket"), "{e}");
        assert_eq!(tcsos::fs::read(&path).unwrap(), b"not a socket");

        tcsos::fs::remove_file(&path).ok();
    }
}
