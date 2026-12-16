//! An example flown by a test: tcspecial on the example's configuration,
//! its sockets moved to ports nothing holds, connected to as the ground
//! connects, with what the ground hears and sends. The tests on the
//! kernel's dummy devices and on simulated devices both fly examples so.

// Each test binary that includes this uses only part of it.
#![allow(dead_code)]

use std::path::Path;
use tcsos::net::{SocketAddr, UdpSocket};
use tcsos::time::{Duration, Instant};

use tcsprotocol::graph::telemetry;
use tcsprotocol::graph::Graph;

/// How long anything here is waited for: tcspecial's start, a datum's
/// arrival. Generous, because a loaded host running the whole workspace's
/// tests at once is slow, and a wait that ends early is a false failure.
pub const PATIENCE: Duration = Duration::from_secs(20);

/// An example flown: tcspecial on its configuration, connected to, with a
/// socket where the ground hears each of its sources and the address the
/// ground's commands go up to.
pub struct Flown {
    /// Declared first so that it is dropped first: tcspecial is stopped,
    /// and its log shown should the test have failed, before the directory
    /// it writes into goes.
    _flying: super::Flying,
    /// Holds the configuration, the log and the state file, and goes with
    /// the test.
    _dir: tempfile::TempDir,
    /// The configuration as flown, for where the ground hears a source.
    pub graph: Graph,
    /// Where the gateway node binds aboard: what the ground sends goes here.
    pub up: SocketAddr,
}

impl Flown {
    /// Flies an example with its sockets moved and its device replaced.
    ///
    /// Every example here has the same `tcspecial` section and gateway node,
    /// with ports a fixed offset from the CAN example's -- 3200, 3210, 3300
    /// and so on, each plus `offset` -- so one list moves the sockets of all
    /// of them.
    ///
    /// # Arguments
    ///
    /// * `name`   - The example, as its directory under `examples/` is
    ///              named.
    /// * `offset` - Its ports' offset from the CAN example's.
    /// * `device` - What the example says its device is, quoted as it
    ///              says it, what to say instead, and how many of its
    ///              devices say it.
    ///
    /// # Returns
    ///
    /// The example, flying and connected to.
    ///
    /// # Panics
    ///
    /// If the example does not say what it is expected to, cannot be
    /// written, or tcspecial does not start and answer a CONNECT.
    pub fn fly(name: &str, offset: u16, device: (&str, &str, usize)) -> Flown {
        Flown::fly_with(name, offset, device, &[])
    }

    /// Flies an example as [`Flown::fly`] does, with some of what it says
    /// changed first.
    ///
    /// # Arguments
    ///
    /// * `name`    - The example.
    /// * `offset`  - Its ports' offset from the CAN example's.
    /// * `device`  - What it says its device is, what to say instead, and
    ///               how many of its devices say it.
    /// * `changed` - Text it says, each once, and what to say instead.
    ///
    /// # Returns
    ///
    /// The example, flying and connected to.
    ///
    /// # Panics
    ///
    /// As [`Flown::fly`] does, and if a change's text is not said once.
    pub fn fly_with(
        name: &str,
        offset: u16,
        device: (&str, &str, usize),
        changed: &[(&str, &str)],
    ) -> Flown {
        let example = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../examples/{name}/{name}.ytcs"));
        let text = super::on_one_host(
            &tcsos::fs::read_to_string(&example).expect("the example reads"),
        );
        let dir = tempfile::tempdir().expect("a directory");
        // tcspecial writes its log into a directory that is there, and does
        // not make one.
        tcsos::fs::create_dir(dir.path().join("telemetry"))
            .expect("the log's directory");

        // Every port tcspecial binds is one tcs_testing reserves against
        // every other test process, below the kernel's ephemeral range, so
        // nothing else is given it between being found and being bound.
        // The ground's own sockets are bound here, before tcspecial starts,
        // so that nothing it sends them is lost.
        let at = |port: u16| port + offset;
        let mut written = text.clone();
        let (commands, beacons, take_at, uplink) =
            (super::bound(), super::bound(), super::free(), super::free());
        let ports = [
            (
                format!("127.0.0.1:{}", at(3200)),
                format!("127.0.0.1:{take_at}"),
            ),
            (
                format!("127.0.0.1:{}", at(3210)),
                format!("127.0.0.1:{}", super::port(&commands)),
            ),
            (
                format!("127.0.0.1:{}", at(3300)),
                format!("127.0.0.1:{}", super::free()),
            ),
            (
                format!("127.0.0.1:{}", at(3310)),
                format!("127.0.0.1:{}", super::free()),
            ),
            (
                format!("127.0.0.1:{}", at(3400)),
                format!("127.0.0.1:{}", super::free()),
            ),
            (
                format!("127.0.0.1:{}", at(3410)),
                format!("127.0.0.1:{}", super::free()),
            ),
            (
                format!("127.0.0.1:{}", at(3500)),
                format!("127.0.0.1:{}", super::free()),
            ),
            (
                format!("127.0.0.1:{}", at(3510)),
                format!("127.0.0.1:{}", super::port(&beacons)),
            ),
            (format!(":{}\"", at(3600)), format!(":{uplink}\"")),
            (
                format!("\"127.0.0.1:{}\"", at(3700)),
                format!("\"127.0.0.1:{}\"", super::free()),
            ),
            (
                format!("/tmp/telemetry/{name}"),
                dir.path().join("telemetry").display().to_string(),
            ),
            (
                format!("/tmp/tcspecial-{name}.state"),
                dir.path().join("tcspecial.state").display().to_string(),
            ),
        ];
        // All at once, so that a port found free is never taken for
        // one of the example's, nor a change for either.
        let mut moves: Vec<(&str, &str, usize)> = ports
            .iter()
            .map(|(was, now)| (was.as_str(), now.as_str(), 1))
            .collect();
        moves.push(device);
        moves.extend(changed.iter().map(|&(was, now)| (was, now, 1)));
        written = super::moved_each(&written, &moves);

        let configuration = dir.path().join(format!("{name}.ytcs"));
        tcsos::fs::write(&configuration, &written).expect("written");
        let graph = Graph::load(&configuration).expect("it reads");

        let flying = super::Flying::logged(
            &configuration,
            &dir.path().join("tcspecial.log"),
        );

        // tcspecial opens every node, and then its command links, before it
        // starts its beacons: the first beacon says that everything is
        // bound and open, so that a CONNECT sent then is taken, and what the
        // test sends a device after it is in the device's queue.
        let mut flying = flying;
        let mut beacon = [0u8; 65535];
        beacons.set_read_timeout(Some(PATIENCE)).expect("a timeout");
        if beacons.recv(&mut beacon).is_err() {
            let why = if flying.exited() {
                "it stopped"
            } else {
                "none came"
            };
            panic!("tcspecial sent no beacon within {PATIENCE:?}: {why}");
        }

        // Nothing comes down until the ground has matched the start,
        // with a CONNECT carrying the configuration's checksum.
        let take: SocketAddr =
            format!("127.0.0.1:{take_at}").parse().expect("an address");
        super::connect_once(
            &commands,
            take,
            1,
            super::checksum_of(&configuration),
            PATIENCE,
        );
        Flown {
            _flying: flying,
            _dir: dir,
            graph,
            up: format!("127.0.0.1:{uplink}").parse().expect("an address"),
        }
    }

    /// Binds the socket the ground hears a source on: the gateway node's
    /// ground_base plus the source's node id, as the vehicle works it out.
    ///
    /// # Arguments
    ///
    /// * `source` - The device whose data is listened for.
    ///
    /// # Returns
    ///
    /// The socket, with a read timeout of 100 ms.
    ///
    /// # Panics
    ///
    /// If the source sends nothing to the ground, or its port is taken.
    pub fn ground_of(&self, source: &str) -> UdpSocket {
        let links = telemetry::of(&self.graph)
            .expect("its links to the ground work out");
        let link = links
            .iter()
            .find(|link| link.source == source)
            .unwrap_or_else(|| panic!("{source} sends to the ground"));
        let ground = link.ground().expect("over UDP");
        let socket =
            UdpSocket::bind(format!("{}:{}", ground.address, ground.port))
                .expect("the ground's port");
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .expect("a timeout");
        socket
    }

    /// Sends a command up, as the ground does, once: the gateway node is
    /// bound before tcspecial's first beacon, which [`Flown::fly`] waits
    /// for, so it is taken.
    ///
    /// # Arguments
    ///
    /// * `command` - What the ground sends.
    ///
    /// # Panics
    ///
    /// If it cannot be sent.
    pub fn command(&self, command: &[u8]) {
        super::bound().send_to(command, self.up).expect("sent");
    }
}

/// Makes the device produce something with `poke`, once, and listens on
/// `at` until a datagram `wanted` takes arrives.
///
/// Once is enough: every node is open before [`Flown::fly`] returns, so
/// what `poke` does is in the device's queue, and the ground's socket is
/// bound before it, so nothing tcspecial sends it is lost. Each wait blocks
/// until a datagram comes; the time allowed is how long a failure takes to
/// say so.
///
/// # Arguments
///
/// * `at`     - The ground's socket for the source.
/// * `poke`   - Makes the device produce something.
/// * `wanted` - Says whether a datagram is the one looked for; every
///              datagram is shown it, in the order they arrive.
///
/// # Returns
///
/// The one it took.
///
/// # Panics
///
/// If none is taken within PATIENCE.
pub fn heard_while(
    at: &UdpSocket,
    poke: impl FnOnce(),
    mut wanted: impl FnMut(&[u8]) -> bool,
) -> Vec<u8> {
    poke();
    let deadline = Instant::now() + PATIENCE;
    let mut buffer = [0u8; 65536];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            panic!("nothing arrived at {:?} for the ground", at.local_addr());
        }
        at.set_read_timeout(Some(left)).expect("a timeout");
        if let Ok(got) = at.recv(&mut buffer) {
            if wanted(&buffer[..got]) {
                return buffer[..got].to_vec();
            }
        }
    }
}

/// What reaches the ground of a device's bytes: they come down after the
/// count of them, in groups of seven bits.
///
/// # Arguments
///
/// * `datum` - What the ground heard.
///
/// # Returns
///
/// The bytes after the count.
///
/// # Panics
///
/// If `datum` does not begin with a count.
pub fn uncounted(datum: &[u8]) -> &[u8] {
    let start = tcsprotocol::link_type::uncounted(
        datum,
        tcsprotocol::link_type::Count::Groups,
    )
    .expect("counted");
    &datum[start..]
}

/// The IIO example's sensor, as the example writes it, and a node written
/// in its place: how the tests fly a device type that no example shows.
///
/// # Arguments
///
/// * `node` - The node to put in the sensor's place, as the example would
///            write it, its type line first.
///
/// # Returns
///
/// What the example says, and what to say instead: a `device` for
/// [`Flown::fly`].
///
/// # Panics
///
/// If the example does not say what it is expected to.
fn in_place_of_the_iio_sensor(node: String) -> (String, String) {
    let example = tcsos::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../examples/iio/iio.ytcs"
    ))
    .expect("the example reads");
    let from = example.find("  - type iio:\n").expect("the sensor's type");
    let end = "                  - gateway.sensor\n";
    let to = example[from..].find(end).expect("the sensor's link") + from;
    (example[from..to + end.len()].to_string(), node)
}

/// The IIO example's sensor, as the example writes it, and a joystick's two
/// axes written in its place: an `evdev` node, which no example shows.
///
/// The joystick reads `ABS_X` from -100 to 100 and `ABS_Y` from 0 to 100,
/// one axis's range unlike the other's, every 50 ms, and is still called
/// `sensor`, so that the example's gateway takes it as it took the sensor.
///
/// # Arguments
///
/// * `at` - What locates it, as it is to be written under the node: a
///          `path`, and a `sim_address` where it is simulated.
///
/// # Returns
///
/// What the example says, and what to say instead: a `device` for
/// [`Flown::fly`].
///
/// # Panics
///
/// If the example does not say what it is expected to.
pub fn as_a_joystick(at: &str) -> (String, String) {
    in_place_of_the_iio_sensor(format!(
        "  - type evdev:
      - manufacturer unknown:
          - part unk-12:
              - device: sensor
                polling_interval: \"50 ms\"
                {at}
                axes:
                  - {{ axis: ABS_X, minimum: -100, maximum: 100 }}
                  - {{ axis: ABS_Y, minimum: 0, maximum: 100 }}
                world-out:
                  - gateway.sensor
"
    ))
}

/// The IIO example's sensor, as the example writes it, and a PTP hardware
/// clock written in its place: a `phc` node, which no example shows.
///
/// The clock is read every 50 ms, and is still called `sensor`, so that
/// the example's gateway takes it as it took the sensor.
///
/// # Arguments
///
/// * `at` - What locates it, as it is to be written under the node: a
///          `path`, and a `sim_address` where it is simulated.
///
/// # Returns
///
/// What the example says, and what to say instead: a `device` for
/// [`Flown::fly`].
///
/// # Panics
///
/// If the example does not say what it is expected to.
pub fn as_a_clock(at: &str) -> (String, String) {
    in_place_of_the_iio_sensor(format!(
        "  - type phc:
      - manufacturer unknown:
          - part unk-12:
              - device: sensor
                polling_interval: \"50 ms\"
                {at}
                world-out:
                  - gateway.sensor
"
    ))
}

/// The IIO example's sensor, as the example writes it, and a camera written
/// in its place: a `v4l2` node, which no example shows.
///
/// The camera's frame is 160 by 120 grey, 19200 bytes, its newest taken
/// every 50 ms, and it is still called `sensor`, so that the example's
/// gateway takes it as it took the sensor.
///
/// # Arguments
///
/// * `at` - What locates it, as it is to be written under the node: a
///          `path`, and a `sim_address` where it is simulated.
///
/// # Returns
///
/// What the example says, and what to say instead: a `device` for
/// [`Flown::fly`].
///
/// # Panics
///
/// If the example does not say what it is expected to.
pub fn as_a_camera(at: &str) -> (String, String) {
    in_place_of_the_iio_sensor(format!(
        "  - type v4l2:
      - manufacturer unknown:
          - part unk-12:
              - device: sensor
                polling_interval: \"50 ms\"
                width: 160
                height: 120
                pixel_format: GREY
                {at}
                world-out:
                  - gateway.sensor
"
    ))
}

/// The IIO example's sensor, as the example writes it, and a USB device
/// written in its place: a `usb` node, which no example shows.
///
/// It is read from its IN endpoint, 0x81, 64 bytes a transfer, and sends
/// on its own, and it is still called `sensor`, so that the example's
/// gateway takes it as it took the sensor.
///
/// # Arguments
///
/// * `at` - What else is to be written under the node: a `sim_address`
///          where it is simulated.
///
/// # Returns
///
/// What the example says, and what to say instead: a `device` for
/// [`Flown::fly`].
///
/// # Panics
///
/// If the example does not say what it is expected to.
#[allow(dead_code)]
pub fn as_a_usb_device(at: &str) -> (String, String) {
    in_place_of_the_iio_sensor(format!(
        "  - type usb:
      - manufacturer unknown:
          - part unk-13:
              - device: sensor
                vendor: 0x1209
                product: 0x0001
                in_endpoint: 0x81
                read_size: 64
                moc-in-optional: \"true\"
                {at}
                world-out:
                  - gateway.sensor
"
    ))
}

/// The IIO example's sensor, as the example writes it, and a Bluetooth
/// sensor's value written in its place: a `bluetooth` node, which no
/// example shows.
///
/// A thermometer's Temperature Measurement, in its Health Thermometer
/// service, and it is still called `sensor`, so that the example's gateway
/// takes it as it took the sensor.
///
/// # Arguments
///
/// * `how` - How the value is had: `polling_interval: "50 ms"` to read it,
///           or `notify: "true"` to take its notifications.
/// * `at`  - What else is to be written under the node: a `sim_address`
///           where it is simulated.
///
/// # Returns
///
/// What the example says, and what to say instead: a `device` for
/// [`Flown::fly`].
///
/// # Panics
///
/// If the example does not say what it is expected to.
#[allow(dead_code)]
pub fn as_a_bluetooth_sensor(how: &str, at: &str) -> (String, String) {
    in_place_of_the_iio_sensor(format!(
        "  - type bluetooth:
      - manufacturer unknown:
          - part unk-14:
              - device: sensor
                adapter: hci0
                address: \"C4:7C:8D:6A:3E:91\"
                address_type: public
                service: \"1809\"
                characteristic: 2a1c
                {how}
                {at}
                world-out:
                  - gateway.sensor
"
    ))
}
