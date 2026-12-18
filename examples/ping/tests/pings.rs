//! The ground station, run against a vehicle the Rust plays.
//!
//! This test is tcspecial, as far as the ground station can tell: it sends
//! beacons serialized as tcspecial serializes them, from where the
//! configuration says they come from, and it answers each ping with
//! `tcsprotocol::node::vehicle::ping::reply`, the function the `ping` node
//! answers with. So what the ground station prints is what it makes of the
//! vehicle's own bytes, and a change to either -- the beacon's layout, the ping
//! format -- that the Python has not followed fails here.
//!
//! The ports are free ones, found as the test starts, so this runs beside
//! anything else, the example itself included.

use std::io::{BufRead, BufReader, Read};
use std::net::UdpSocket;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tcsprotocol::config_digest::{digest_of_file, ConfigVersion};
use tcsprotocol::node::vehicle::ping;
use tcsprotocol::Beacon;

// What the Python is built on, built before it is run.
#[path = "../../python-common/bridges.rs"]
mod bridges;

/// A socket on a port nothing holds, and no test here has been given.
fn bound() -> UdpSocket {
    tcs_testing::bound()
}

/// The port a socket is bound to.
fn port(socket: &UdpSocket) -> u16 {
    tcs_testing::port(socket)
}

/// A port nothing holds, for a program to bind, never given twice in this
/// test's process: see `tcs_testing`, which says why a port let go is not
/// enough.
fn free() -> u16 {
    tcs_testing::free()
}

#[test]
fn each_ping_is_answered_and_timed_and_the_beacon_is_heard() {
    // The vehicle's two sockets: where pings arrive, and where beacons are
    // sent from -- which the configuration names, as tcspecial's does.
    let uplink = bound();
    uplink
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let beacon = bound();
    // And where it takes commands, from where the ground sends them: the
    // ground station sends a CONNECT before its first ping.
    let commands = bound();
    commands
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a timeout");
    let (answers, beacons, ground_commands) = (free(), free(), free());
    // Where nodes take commands and where untouched devices report: this
    // configuration has none of either, but every one says where they
    // would be, as tcspecial reads it.
    let (node_commands, device_telemetry, device_sources) =
        (free(), free(), free());

    let dir = tempfile::tempdir().expect("a directory");
    let configuration = dir.path().join("ping.xtcs");
    std::fs::write(
        &configuration,
        format!(
            "<configuration>
    <tcspecial>
        <gateway>radio</gateway>
        <interface>f15fb48a4356b5fb0a946594c2429773</interface>
        <beacon>
            <default_interval>5 s</default_interval>
            <reset_interval>1 s</reset_interval>
            <recv>127.0.0.1:{beacons}</recv>
            <send>127.0.0.1:{}</send>
        </beacon>
        <log>
            <directory>/tmp/telemetry</directory>
            <segment_size>65536</segment_size>
        </log>
        <max_consolidator_inputs>32</max_consolidator_inputs>
        <device_command>
            <dest_base>127.0.0.1:{node_commands}</dest_base>
            <source_base>127.0.0.1:0</source_base>
        </device_command>
        <device_telemetry>
            <dest_base>127.0.0.1:{device_telemetry}</dest_base>
            <source_base>0.0.0.0:{device_sources}</source_base>
        </device_telemetry>
        <state_file>/tmp/tcspecial-ping-example-test.state</state_file>
        <tcs_cmd>
            <recv>127.0.0.1:{}</recv>
            <send>127.0.0.1:{ground_commands}</send>
        </tcs_cmd>
    </tcspecial>
    <gateways>
        <type name=\"gateway_radio\">
            <gateway name=\"gateway\">
                <address>127.0.0.1:{}</address>
                <ground_base>127.0.0.1:{}</ground_base>
                <moc-out>ping.gateway</moc-out>
                <world-in>ping</world-in>
            </gateway>
        </type>
    </gateways>
    <vehicle>
        <type name=\"ping\">
            <compute name=\"ping\">
                <world-out>gateway.ping</world-out>
                <moc-in>gateway</moc-in>
            </compute>
        </type>
    </vehicle>
</configuration>
",
            port(&beacon),
            port(&commands),
            port(&uplink),
            answers - 1,
        ),
    )
    .expect("written");

    // The digest the vehicle announces is the configuration's own, so the
    // ground, which digests it too, finds they agree -- and says so by saying
    // nothing about it.
    let digest = digest_of_file(&configuration).expect("it digests");
    // And what it works out of the configuration, which the ground works
    // out too and compares.
    let links = tcsprotocol::graph::link_table::digest_of(
        &tcsprotocol::graph::Graph::load(&configuration).expect("it reads"),
    )
    .expect("its links work out");

    bridges::build();
    let mut ground = Command::new("python3")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/ping_gateway.py"))
        .arg(&configuration)
        // This test is the vehicle, so the ground station starts none.
        // Verbose, because it is the line saying it is listening that this
        // waits for.
        .args(["--pings", "2", "--no-vehicle", "--verbose"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the ground station starts");

    // Once it says it is listening, and not before: a beacon sent before the
    // ground has its socket is one nobody will ever read.
    let mut said = String::new();
    let mut complaints =
        BufReader::new(ground.stderr.take().expect("its complaints"));
    complaints.read_line(&mut said).expect("what it said");
    // The rest of what it says read too, as a terminal would, and kept: it
    // says when the vehicle has matched it, which is asked below, and a
    // ground station whose standard error had been closed under it would be
    // a ground station run as nobody runs one.
    let complained = std::thread::spawn(move || {
        let mut rest = String::new();
        let _ = complaints.read_to_string(&mut rest);
        rest
    });
    // A ground station that cannot digest its configuration says so first,
    // and the usual reason is that nothing has built tcs-verify: this test's
    // own package does not, a program of another package being nothing cargo
    // builds for it.
    assert!(
        said.contains("Listening for beacons"),
        "{said}{}",
        if said.contains("not built") {
            "build the workspace's programs first: cargo build --workspace"
        } else {
            ""
        }
    );

    // The beacons, until the ground has had enough of them.
    let stop = Arc::new(AtomicBool::new(false));
    let beaconing = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let version = ConfigVersion::of_this_build();
            let mut sequence = 0;
            while !stop.load(Ordering::Relaxed) {
                sequence += 1;
                let datagram =
                    Beacon::new(sequence, version, digest, links).to_bytes();
                let _ = beacon.send_to(&datagram, ("127.0.0.1", beacons));
                std::thread::sleep(Duration::from_millis(100));
            }
        })
    };

    // The vehicle's command link: the CONNECT answered with the
    // configuration's checksum, which matches the vehicle and opens its
    // downlink. Before it, nothing would come down.
    {
        let mut buffer = [0u8; 256];
        let (size, from) = commands.recv_from(&mut buffer).expect("a CONNECT");
        let Ok(tcsprotocol::Command::Connect(cmd)) =
            tcsprotocol::Command::read(&buffer[..size])
        else {
            panic!("a CONNECT first");
        };
        assert_eq!(cmd.digest, digest, "carrying the station's checksum");
        let answer = tcsprotocol::Telemetry::Connect(
            tcsprotocol::ConnectTelemetry::new(
                cmd.header.sequence,
                ConfigVersion::of_this_build(),
                digest,
                cmd.header.sequence,
            ),
        );
        commands
            .send_to(&answer.to_bytes(), from)
            .expect("the answer");
    }

    // The vehicle: each ping answered with the vehicle's time, as the node
    // answers it, at ground_base plus the ping node's node id.
    for count in 1..=2u64 {
        let mut buffer = [0u8; ping::REPLY_BYTES];
        let (got, _) = uplink.recv_from(&mut buffer).expect("a ping arrives");
        let had = ping::read_message(&buffer[..got]).expect("it is a ping");
        assert_eq!(had.count, count);
        let answer = ping::reply(&buffer[..got], ping::now().expect("a clock"))
            .expect("answered");
        // A ping node sends a string, and the vehicle sends a string down
        // after a count of its bytes, as it is counted on a link that no
        // XTCE describes: see tcsprotocol::graph::telemetry's count.
        let mut down = Vec::new();
        tcsprotocol::link_type::counted(
            answer.as_bytes(),
            tcsprotocol::link_type::Count::Groups,
            &mut down,
        )
        .expect("counted");
        uplink
            .send_to(&down, ("127.0.0.1", answers))
            .expect("sent down");
    }

    let mut printed = String::new();
    ground
        .stdout
        .take()
        .expect("its output")
        .read_to_string(&mut printed)
        .expect("what it printed");
    let status = ground.wait().expect("it ends");
    stop.store(true, Ordering::Relaxed);
    beaconing.join().expect("the beacons stop");

    let complained = complained.join().expect("what it said");
    assert!(status.success(), "{printed}{complained}");
    assert!(complained.contains("matched: "), "{complained}");
    // The beacon, read from the vehicle's own bytes.
    assert!(
        printed.contains(&format!(
            "tcspecial v{0} sha256 {digest}",
            ConfigVersion::of_this_build(),
        )),
        "{printed}"
    );
    // And each ping, its answer, and the three times.
    for count in 1..=2 {
        assert!(
            printed.contains(&format!("sent: ping #{count} ")),
            "{printed}"
        );
        assert!(
            printed.contains(&format!("received: ping #{count} ")),
            "{printed}"
        );
    }
    assert_eq!(
        printed.matches("times: round trip ").count(),
        2,
        "{printed}"
    );
}
