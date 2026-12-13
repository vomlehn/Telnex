//! The tees example, flown: each command the ground sends reaches the heater
//! and comes back to the ground, and each reading reaches the ground.
//!
//! What is run is `examples/tees/tees.ytcs` itself, with each of its sockets
//! moved to a port nothing holds -- so that this runs beside anything else,
//! the example included -- and its log moved to a directory of the test's.
//! Everything else is the example's, so a change to it that stops a tee
//! sending both ways fails here.

use std::path::Path;
use tcsos::net::{SocketAddr, UdpSocket};
use tcsos::time::{Duration, Instant};

use tcsprotocol::graph::telemetry;
use tcsprotocol::graph::Graph;

mod common;

use common::{bound, free, moved, port};

/// Sends `datum` to `to` until something arrives at `at`, which is how
/// long tcspecial takes to start.
///
/// # Arguments
///
/// * `from`  - The socket to send from.
/// * `to`    - Where to send `datum`.
/// * `datum` - What to send, again each time nothing has arrived.
/// * `at`    - The socket to listen on.
///
/// # Returns
///
/// What arrived at `at`, and nothing but it.
///
/// # Panics
///
/// If a send fails, or nothing arrives within 20 seconds.
fn until_heard(
    from: &UdpSocket,
    to: SocketAddr,
    datum: &[u8],
    at: &UdpSocket,
) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut buffer = [0u8; 256];
    while Instant::now() < deadline {
        from.send_to(datum, to).expect("sent");
        if let Ok(got) = at.recv(&mut buffer) {
            return buffer[..got].to_vec();
        }
    }
    panic!("nothing arrived at {:?}", at.local_addr());
}

/// Listens on `at` for a few seconds.
///
/// # Arguments
///
/// * `at` - The socket to listen on.
///
/// # Returns
///
/// The first datagram to arrive within five seconds, or `None`.
fn heard(at: &UdpSocket) -> Option<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buffer = [0u8; 256];
    while Instant::now() < deadline {
        if let Ok(got) = at.recv(&mut buffer) {
            return Some(buffer[..got].to_vec());
        }
    }
    None
}

#[test]
fn a_tee_sends_each_datum_both_ways() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../examples/tees/tees.ytcs");
    let text = common::on_one_host(
        &tcsos::fs::read_to_string(&example).expect("the example reads"),
    );

    // Where the example's own ground hears each tee, which its diagram and
    // the manual say: ground_base, 8700, plus each tee's node id.
    let shipped =
        telemetry::of(&Graph::load(&example).expect("the example reads"))
            .expect("its links to the ground work out");
    // echo is node id 1 and readings 4, by the order of the names.
    for (source, at) in [("echo", 8701), ("readings", 8704)] {
        let link = shipped
            .iter()
            .find(|link| link.source == source)
            .unwrap_or_else(|| panic!("{source} sends to the ground"));
        assert_eq!(link.ground().expect("over UDP").port, at, "{source}");
    }
    let dir = tempfile::tempdir().expect("a directory");
    // tcspecial writes its log into a directory that is there, and does not
    // make one.
    tcsos::fs::create_dir(dir.path().join("telemetry"))
        .expect("the log's directory");

    // The heater is driven and never heard from, so tcspecial sends to it:
    // the test is the heater, bound where the configuration says it is.
    let heater = bound();
    let (sensor, uplink, base) = (free(), free(), free());
    // The ground's command link: where tcs_cmd.send says it sends from,
    // and where tcs_cmd.recv says tcspecial takes them.
    let (commands, take_at) = (bound(), free());
    let mut text = text;
    let moves = [
        (":8001\"", format!(":{}\"", port(&heater))),
        (":8002\"", format!(":{sensor}\"")),
        (":8003\"", format!(":{}\"", free())),
        (":8600\"", format!(":{uplink}\"")),
        ("127.0.0.1:8700", format!("127.0.0.1:{base}")),
        ("127.0.0.1:8510", format!("127.0.0.1:{}", free())),
        ("127.0.0.1:8500", format!("127.0.0.1:{}", free())),
        ("127.0.0.1:8300", format!("127.0.0.1:{}", free())),
        ("127.0.0.1:8310", format!("127.0.0.1:{}", free())),
        ("127.0.0.1:8410", format!("127.0.0.1:{}", free())),
        ("127.0.0.1:8400", format!("127.0.0.1:{}", free())),
        ("127.0.0.1:8200", format!("127.0.0.1:{take_at}")),
        ("127.0.0.1:8210", format!("127.0.0.1:{}", port(&commands))),
        (
            "/tmp/telemetry/tees",
            dir.path().join("telemetry").display().to_string(),
        ),
    ];
    text = moved(&text, &moves);
    let configuration = dir.path().join("tees.ytcs");
    tcsos::fs::write(&configuration, &text).expect("written");

    // Where the ground hears each tee, as the vehicle works it out: the gateway
    // node's ground_base plus the tee's node id.
    let graph = Graph::load(&configuration).expect("it reads");
    let links =
        telemetry::of(&graph).expect("its links to the ground work out");
    let ground_of = |source: &str| {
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
    };
    let echoed = ground_of("echo");
    let read = ground_of("readings");

    // Its output kept, and shown should the test fail: a tcspecial that
    // never answers is otherwise a failure with no reason given.
    let _flying = common::Flying::logged(
        &configuration,
        &dir.path().join("tcspecial.log"),
    );

    // Nothing comes down until the ground has matched the start, with a
    // CONNECT carrying the configuration's checksum.
    let take: SocketAddr =
        format!("127.0.0.1:{take_at}").parse().expect("an address");
    common::connect(&commands, take, 1, common::checksum_of(&configuration));

    // A command: to the heater, as it was going, and back to the ground.
    let ground = bound();
    let up: SocketAddr =
        format!("127.0.0.1:{uplink}").parse().expect("an address");
    assert_eq!(until_heard(&ground, up, b"on", &heater), b"on");
    // To the ground the tee's bytes go after the count of them, in groups
    // of seven bits; to the heater, an actuator, as they are.
    assert_eq!(
        heard(&echoed).as_deref(),
        Some(&b"\x02on"[..]),
        "the command should come back to the ground as device data"
    );

    // A reading: to the ground, as it was going. Its copy vehicleward goes
    // to a node that drops it, which is nothing anybody can hear.
    let thermometer = bound();
    let to: SocketAddr =
        format!("127.0.0.1:{sensor}").parse().expect("an address");
    assert_eq!(
        until_heard(&thermometer, to, b"293.15", &read),
        b"\x06293.15"
    );
}
