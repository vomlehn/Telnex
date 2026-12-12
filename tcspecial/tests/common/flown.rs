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

        // Every port is one found free and let go, for tcspecial to bind;
        // another test can take one in between, and tcspecial then stops
        // at once. That is the test's doing, not tcspecial's, so the
        // ports are found afresh and it is flown again, a few times.
        let at = |port: u16| port + offset;
        let mut tries = 0;
        let (flying, graph, uplink) = loop {
            tries += 1;
            let mut written = text.clone();
            let (commands, take_at, uplink) =
                (super::bound(), super::free(), super::free());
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
                    format!("127.0.0.1:{}", super::free()),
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

            let mut flying = super::Flying::logged(
                &configuration,
                &dir.path().join("tcspecial.log"),
            );

            // Nothing comes down until the ground has matched the start,
            // with a CONNECT carrying the configuration's checksum.
            let take: SocketAddr =
                format!("127.0.0.1:{take_at}").parse().expect("an address");
            let answered = super::connect_unless(
                &commands,
                take,
                1,
                super::checksum_of(&configuration),
                || flying.exited(),
            );
            if answered.is_some() {
                break (flying, graph, uplink);
            }
            if tries < 5 && flying.lost_a_port() {
                continue;
            }
            panic!("nothing answered a CONNECT at {take}");
        };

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

    /// Sends a command up, as the ground does, until `arrived` says it has.
    ///
    /// Again and again, because the gateway node may not have bound its
    /// socket the first time, and a command sent before then is lost.
    ///
    /// # Arguments
    ///
    /// * `command` - What the ground sends.
    /// * `arrived` - Says whether the device has it.
    ///
    /// # Panics
    ///
    /// If the device does not have it within PATIENCE.
    pub fn command_until(
        &self,
        command: &[u8],
        mut arrived: impl FnMut() -> bool,
    ) {
        let ground = super::bound();
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            ground.send_to(command, self.up).expect("sent");
            let wait = Instant::now() + Duration::from_millis(250);
            while Instant::now() < wait {
                if arrived() {
                    return;
                }
                tcsos::thread::sleep(Duration::from_millis(10));
            }
        }
        panic!(
            "{command:?}, sent up to {}, did not reach the device",
            self.up
        );
    }
}

/// Listens on `at` while `poke` is called again and again, until a datagram
/// `wanted` takes arrives.
///
/// # Arguments
///
/// * `at`     - The ground's socket for the source.
/// * `poke`   - Makes the device produce something; called every 250 ms.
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
    mut poke: impl FnMut(),
    mut wanted: impl FnMut(&[u8]) -> bool,
) -> Vec<u8> {
    let deadline = Instant::now() + PATIENCE;
    let mut buffer = [0u8; 65536];
    while Instant::now() < deadline {
        poke();
        let wait = Instant::now() + Duration::from_millis(250);
        while Instant::now() < wait {
            if let Ok(got) = at.recv(&mut buffer) {
                if wanted(&buffer[..got]) {
                    return buffer[..got].to_vec();
                }
            }
        }
    }
    panic!("nothing arrived at {:?} for the ground", at.local_addr());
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
