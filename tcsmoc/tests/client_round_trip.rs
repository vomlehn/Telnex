//! The client's operations, driven against a simulated tcspecial.
//!
//! tcsmoc is what a control application is built on, so what matters is
//! that each operation sends the command it says and hands back what the
//! answering telemetry carried. Until this existed the client had one test, of
//! a builder's timeout field, and nothing exercised a command at all.
//!
//! The simulated tcspecial is a UDP socket that reads a command and answers
//! it, which is the whole of what the client needs on the other end. Nothing
//! starts tcspecial: a test that needed the flight software running could not
//! be run twice at once, and would be testing that as much as this.

use tcsos::net::UdpSocket;
use tcsos::thread;
use tcsos::time::Duration;

use tcsmoc::beacon::Stage;
use tcsmoc::matched::Matched;
use tcsmoc::{TcsClient, UdpConnection};
use tcsprotocol::consolidation::{
    ConsolidatorCounts, InputCounts, INPUTS_PER_ANSWER,
};
use tcsprotocol::status::{ErrorNumber, VehicleStatus};
use tcsprotocol::status_version::StatusVersion;
use tcsprotocol::{
    ArmKey, Command, CommandStatus, ConfigDigest, ConfigVersion,
    ConnectTelemetry, DHSample, NodeCounts, NodeId, NodeTelemetry,
    PingTelemetry, ProcessMemory, QueryConsolidatorTelemetry,
    QueryNodeSampleTelemetry, QueryNodeTelemetry, QueryStatusTelemetry,
    QueryStatusVersionTelemetry, QueryThreadsTelemetry, QueryVersionTelemetry,
    Reason, RestartArmTelemetry, RestartTelemetry, SetNodeTelemetry, Telemetry,
    ThreadRole, ThreadStack, THREADS_PER_ANSWER, UNLIMITED,
};

fn stub_sample(first: u8) -> DHSample {
    let mut sample = DHSample::new();
    sample.record(&[first, first + 1, first + 2]);
    sample
}

/// Starts a simulated spacecraft that answers commands as tcspecial would,
/// on a thread of its own, then stops.
///
/// Every answer carries the command's own sequence number, which is what lets
/// a caller match one to the other.
///
/// # Arguments
///
/// * `count` - How many commands it answers before it stops. It stops
///             sooner if nothing arrives for ten seconds.
///
/// # Returns
///
/// The `host:port` it answers at, and its thread, to be joined.
///
/// # Panics
///
/// If its socket cannot be made, or the thread does if what arrives is not
/// a valid command or the answer cannot be sent.
fn stub_spacecraft(count: usize) -> (String, thread::JoinHandle<()>) {
    stub_spacecraft_with(count, StatusVersion::CURRENT as u16)
}

/// Starts a simulated spacecraft as [`stub_spacecraft`] does, whose
/// QUERY_STATUS_VERSION answers `status_version`.
///
/// # Arguments
///
/// * `count`          - How many commands it answers before it stops.
/// * `status_version` - The status version it says its status has.
///
/// # Returns
///
/// The `host:port` it answers at, and its thread, to be joined.
fn stub_spacecraft_with(
    count: usize,
    status_version: u16,
) -> (String, thread::JoinHandle<()>) {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("bind");
    let addr = socket.local_addr().expect("addr").to_string();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");

    let handle = thread::spawn(move || {
        let mut buffer = vec![0u8; 65535];
        for _ in 0..count {
            let (size, from) = match socket.recv_from(&mut buffer) {
                Ok(received) => received,
                Err(_) => return,
            };
            let command = Command::read(&buffer[..size])
                .expect("the client sent a valid command");
            let seq = command.sequence();

            let answer = match command {
                Command::Ping(_) => Telemetry::Ping(PingTelemetry::new(
                    seq,
                    CommandStatus::Success,
                )),
                // The stub answers with the ground's own checksum, which is
                // a spacecraft reading the same configuration.
                Command::Connect(cmd) => {
                    Telemetry::Connect(ConnectTelemetry::new(
                        seq,
                        ConfigVersion::of_this_build(),
                        cmd.digest,
                        seq,
                    ))
                }
                Command::RestartArm(_) => Telemetry::RestartArm(
                    RestartArmTelemetry::new(seq, CommandStatus::Success),
                ),
                Command::Restart(_) => Telemetry::Restart(
                    RestartTelemetry::new(seq, CommandStatus::Success),
                ),
                Command::QueryVersion(_) => {
                    Telemetry::QueryVersion(QueryVersionTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        ConfigVersion::of_this_build(),
                    ))
                }
                Command::QueryStatusVersion(_) => {
                    Telemetry::QueryStatusVersion(
                        QueryStatusVersionTelemetry::new(
                            seq,
                            CommandStatus::Success,
                            status_version,
                        ),
                    )
                }
                // A node's commands, each answered for the node it named.
                // Every command has an answer here because the stub reads
                // whatever arrives, and a command it could not answer would
                // look like a link that had gone quiet.
                Command::StartNode(cmd) => {
                    Telemetry::StartNode(NodeTelemetry::started(
                        seq,
                        CommandStatus::Success,
                        cmd.node,
                    ))
                }
                Command::StopNode(cmd) => {
                    Telemetry::StopNode(NodeTelemetry::stopped(
                        seq,
                        CommandStatus::Success,
                        cmd.node,
                    ))
                }
                // A setpoint is taken, and anything else refused as the
                // vehicle refuses it: with a reason.
                Command::SetNode(cmd) if cmd.attribute == "setpoint" => {
                    Telemetry::SetNode(SetNodeTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        cmd.node,
                    ))
                }
                Command::SetNode(cmd) => Telemetry::SetNode(
                    SetNodeTelemetry::new(
                        seq,
                        CommandStatus::InvalidParameter,
                        cmd.node,
                    )
                    .because(Reason::of("it is spelled half_band")),
                ),
                // A node left stopped because its thread could not be
                // started.
                Command::QueryNode(cmd) => Telemetry::QueryNode(
                    QueryNodeTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        cmd.node,
                        false,
                        stub_counts(),
                    )
                    .with_thread(ErrorNumber::NoThread),
                ),
                Command::QueryNodeSample(cmd) => {
                    Telemetry::QueryNodeSample(QueryNodeSampleTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        cmd.node,
                        stub_sample(0x30),
                        stub_sample(0x40),
                    ))
                }
                // A vehicle with more threads than one answer holds, so
                // that reading them all takes more than one question.
                Command::QueryThreads(cmd) => {
                    let mut answer = QueryThreadsTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        cmd.first,
                    );
                    answer.memory = stub_memory();
                    let first = cmd.first as usize;
                    let told = STUB_THREADS
                        .saturating_sub(first)
                        .min(THREADS_PER_ANSWER);
                    for (at, slot) in
                        answer.threads[..told].iter_mut().enumerate()
                    {
                        *slot = stub_thread(first + at);
                    }
                    Telemetry::QueryThreads(answer.tell(STUB_THREADS, told))
                }
                // Node 3 is a consolidator with more inputs than one answer
                // tells of; any other node is not one.
                Command::QueryConsolidator(cmd)
                    if cmd.node == NodeId::of(3) =>
                {
                    let mut answer = QueryConsolidatorTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        cmd.node,
                        cmd.first,
                    );
                    answer.counts = stub_consolidator();
                    let first = cmd.first as usize;
                    let told = STUB_INPUTS
                        .saturating_sub(first)
                        .min(INPUTS_PER_ANSWER);
                    for (at, slot) in
                        answer.inputs[..told].iter_mut().enumerate()
                    {
                        *slot = stub_input(first + at);
                    }
                    Telemetry::QueryConsolidator(answer.tell(STUB_INPUTS, told))
                }
                Command::QueryConsolidator(cmd) => {
                    Telemetry::QueryConsolidator(
                        QueryConsolidatorTelemetry::new(
                            seq,
                            CommandStatus::InvalidParameter,
                            cmd.node,
                            cmd.first,
                        ),
                    )
                }
                // A vehicle without its segsend, and with a node whose
                // thread could not be started.
                Command::QueryStatus(_) => {
                    Telemetry::QueryStatus(QueryStatusTelemetry::new(
                        seq,
                        CommandStatus::Success,
                        VehicleStatus {
                            segsend: ErrorNumber::NotFound,
                            signals: ErrorNumber::NoError,
                            nodes: ErrorNumber::NoThread,
                        },
                    ))
                }
            };

            let data = answer.to_bytes();
            socket.send_to(&data, from).expect("answer");
        }
    });

    (addr, handle)
}

/// Makes a client whose links all go to the one stub: the spacecraft's link
/// and the one link every node is commanded on.
///
/// The stub answers whatever arrives, so one socket takes the place of every
/// link here. What the links are for is tested where they are served; this is
/// about every operation reaching the far end and coming back. The one
/// device is DH2, which is the device the operations below ask about.
///
/// # Arguments
///
/// * `addr` - The `host:port` the stub answers at.
///
/// # Returns
///
/// The client, with a ten-second timeout, matched for commanding.
///
/// # Panics
///
/// If a connection cannot be made.
fn client_to(addr: &str) -> TcsClient {
    let spacecraft =
        UdpConnection::new("127.0.0.1:0", addr).expect("connection");
    let nodes = UdpConnection::new("127.0.0.1:0", addr).expect("the node link");
    let mut client = TcsClient::of_a_graph(
        Box::new(spacecraft),
        Box::new(nodes),
        listening(),
    );
    client.set_timeout(Duration::from_secs(10));
    // A station that has connected, so that it is matched for commanding,
    // and its node commands are sent rather than refused unsent.
    client.connect(ConfigDigest([0x5A; 16])).expect("connected");
    client
}

/// The checksum of the configuration these stations use, which the simulated
/// spacecraft answers a CONNECT with.
const DIGEST: ConfigDigest = ConfigDigest([0x5A; 16]);

/// A station matched for listening: it has heard a clear beacon carrying
/// its checksum, as it would from a vehicle another station has matched. A
/// CONNECT answered with the checksum then matches it for commanding.
///
/// # Returns
///
/// The station's state.
fn listening() -> Matched {
    let matched = Matched::for_configuration(DIGEST);
    matched.beacon(false, Some(DIGEST), Stage::Heard, false);
    matched
}

/// Makes the counts a simulated vehicle says a node has moved.
///
/// # Returns
///
/// The same counts each time, none of them zero but one.
fn stub_counts() -> NodeCounts {
    NodeCounts {
        taken_bytes: 480,
        reads: 40,
        reads_failed: 1,
        given_bytes: 96,
        writes: 8,
        writes_failed: 0,
        dropped: 2,
        asks: 40,
        asks_failed: 3,
        strangers: 4,
        last_moved: Some(tcsprotocol::Timestamp {
            micros: 1_700_000_000_000_000,
        }),
    }
}

/// How many threads the simulated vehicle has: more than one answer to
/// QUERY_THREADS tells of.
const STUB_THREADS: usize = THREADS_PER_ANSWER + 8;

/// The thread a simulated vehicle has at a position.
///
/// # Arguments
///
/// * `at` - The thread's position, in the order they started.
///
/// # Returns
///
/// The thread: a node's, unlike every other.
fn stub_thread(at: usize) -> ThreadStack {
    ThreadStack {
        role: ThreadRole::Node,
        node: NodeId::of(at),
        stack: 65_536,
        deepest: 4_096 + at as u32,
        built: 8_192 + at as u32,
    }
}

/// The memory a simulated vehicle says it has.
///
/// # Returns
///
/// Its sizes, all of what is mapped locked, and no limit on the lock.
fn stub_memory() -> ProcessMemory {
    ProcessMemory {
        mapped: 9_437_184,
        resident: 7_340_032,
        locked: 9_437_184,
        lock_limit: UNLIMITED,
        code: 2_965_504,
        libraries: 2_543_616,
        main_stack: 274_432,
        heap_in_use: 312_320,
        heap_free: 90_112,
        large_blocks: 266_240,
    }
}

/// How many inputs the simulated vehicle's consolidator has: more than one
/// answer to QUERY_CONSOLIDATOR tells of.
const STUB_INPUTS: usize = INPUTS_PER_ANSWER + 3;

/// The counts of a simulated vehicle's consolidator, each unlike the
/// others.
///
/// # Returns
///
/// The counts, each its own number.
fn stub_consolidator() -> ConsolidatorCounts {
    ConsolidatorCounts {
        sent: 900,
        sent_all_new: 300,
        sent_interval: 650,
        sent_moc: 7,
        refused: 2,
    }
}

/// One input of a simulated vehicle's consolidator.
///
/// # Arguments
///
/// * `at` - The input's position, in the order of its `world-in`.
///
/// # Returns
///
/// Its counts, unlike every other input's.
fn stub_input(at: usize) -> InputCounts {
    InputCounts {
        held: 100 + at as u64,
        none: at as u64,
    }
}

/// A consolidator's counts come back with every input's, though it has
/// more than one answer tells of, and a node that is not one is refused.
#[test]
fn a_consolidators_counts_come_back_across_answers() {
    // The CONNECT that matches the client, two questions, and one about a
    // node that is not a consolidator.
    let (addr, stub) = stub_spacecraft(4);
    let mut client = client_to(&addr);

    let (counts, inputs) =
        client.consolidator(NodeId::of(3)).expect("the counts");
    assert_eq!(counts, stub_consolidator());
    let expected: Vec<InputCounts> = (0..STUB_INPUTS).map(stub_input).collect();
    assert_eq!(inputs, expected);

    let refused = client.consolidator(NodeId::of(2));
    assert!(
        matches!(&refused, Err(tcsprotocol::TcsError::Protocol(why))
            if why.contains("InvalidParameter")),
        "{refused:?}"
    );

    stub.join()
        .expect("the simulated spacecraft answered all four");
}

/// Every thread comes back, though the vehicle has more than one answer
/// tells of, in the order the vehicle has them.
#[test]
fn every_thread_comes_back_across_answers() {
    // The CONNECT that matches the client, and two questions.
    let (addr, stub) = stub_spacecraft(3);
    let mut client = client_to(&addr);

    let (threads, memory) = client.threads().expect("the threads");
    assert_eq!(memory, stub_memory(), "and the process's memory");
    let expected: Vec<ThreadStack> =
        (0..STUB_THREADS).map(stub_thread).collect();
    assert_eq!(threads, expected);

    stub.join()
        .expect("the simulated spacecraft answered all three");
}

/// The vehicle's status comes back, each error number as it was sent.
#[test]
fn the_vehicles_status_comes_back() {
    // The CONNECT that matches the client, the status version, and the
    // question.
    let (addr, stub) = stub_spacecraft(3);
    let mut client = client_to(&addr);

    let (status, vehicle) = client.query_status().expect("the status");
    assert_eq!(status, CommandStatus::Success);
    assert_eq!(vehicle.segsend, ErrorNumber::NotFound);
    assert_eq!(vehicle.signals, ErrorNumber::NoError);
    assert_eq!(vehicle.nodes, ErrorNumber::NoThread);
    assert!(vehicle.any_error());

    stub.join()
        .expect("the simulated spacecraft answered all three");
}

/// The vehicle's build version and status version come back, before any
/// CONNECT: both are fixed commands.
#[test]
fn the_vehicles_versions_come_back() {
    let (addr, stub) = stub_spacecraft_with(2, 7);
    let spacecraft =
        UdpConnection::new("127.0.0.1:0", &addr).expect("connection");
    let nodes =
        UdpConnection::new("127.0.0.1:0", &addr).expect("the node link");
    let mut client = TcsClient::of_a_graph(
        Box::new(spacecraft),
        Box::new(nodes),
        listening(),
    );
    client.set_timeout(Duration::from_secs(10));

    let (status, version) = client.query_version().expect("the version");
    assert_eq!(status, CommandStatus::Success);
    assert_eq!(version, ConfigVersion::of_this_build());
    let (status, number) =
        client.query_status_version().expect("the status version");
    assert_eq!(status, CommandStatus::Success);
    assert_eq!(number, 7);

    stub.join().expect("the simulated spacecraft answered both");
}

/// A status version this station cannot read is refused, saying which, and
/// QUERY_STATUS is never sent: the vehicle answers only the CONNECT and the
/// QUERY_STATUS_VERSION.
#[test]
fn a_status_this_station_cannot_read_is_not_asked() {
    let unknown = StatusVersion::CURRENT as u16 + 1;
    let (addr, stub) = stub_spacecraft_with(2, unknown);
    let mut client = client_to(&addr);

    let refused = client.query_status();
    assert!(
        matches!(&refused, Err(tcsprotocol::TcsError::Protocol(why))
            if why.contains(&format!("status version is {unknown}"))),
        "{refused:?}"
    );
    stub.join().expect("the simulated spacecraft answered both");
}

/// What a node has moved comes back whole, and so does what it last moved.
#[test]
fn what_a_node_has_moved_comes_back() {
    let (addr, stub) = stub_spacecraft(3);
    let mut client = client_to(&addr);

    let (status, answer) = client.query_node(NodeId::of(2)).expect("an answer");
    assert!(status.is_success());
    assert!(
        !answer.enabled,
        "and whether it is running, which is read with them"
    );
    assert_eq!(
        answer.counts,
        stub_counts(),
        "every count, not some of them"
    );
    assert_eq!(answer.thread, ErrorNumber::NoThread, "and why it is not");

    // And the bytes, which are a separate command: asking for them every
    // poll would spend downlink on data nobody reads.
    let (status, taken, given) =
        client.query_node_sample(NodeId::of(2)).expect("an answer");
    assert!(status.is_success());
    assert_eq!(taken.data(), stub_sample(0x30).data());
    assert_eq!(given.data(), stub_sample(0x40).data());

    stub.join().expect("the simulated spacecraft answered both");
}

/// A node's attribute is set by the node's id and the attribute's name.
#[test]
fn a_nodes_attribute_is_set_by_id_and_name() {
    let (addr, stub) = stub_spacecraft(3);
    let mut client = client_to(&addr);

    let (status, node, reason) = client
        .set_node(NodeId::of(4), "setpoint", b"295.0")
        .expect("an answer");
    assert!(status.is_success());
    assert_eq!(node, NodeId::of(4));
    assert!(
        reason.is_empty(),
        "a SET_NODE done says nothing of why: {reason}"
    );

    // And one refused says why, so that the operator is told which word to
    // change.
    let (status, _, reason) = client
        .set_node(NodeId::of(4), "half-band", b"1.0")
        .expect("an answer");
    assert_eq!(status, CommandStatus::InvalidParameter);
    assert_eq!(reason.as_str(), "it is spelled half_band");

    stub.join().expect("the simulated spacecraft answered");
}

/// A node is started and stopped by its id, and the answer says which node.
///
/// The id as well as the status, because that is what an answer is placed by
/// when two overtake one another on a link: the sequence pairs the answer
/// with the command and the id says which node the pair was about.
#[test]
fn a_node_is_commanded_by_its_id_and_the_answer_says_which() {
    let (addr, stub) = stub_spacecraft(3);
    let mut client = client_to(&addr);

    let (status, node) = client.start_node(NodeId::of(3)).expect("an answer");
    assert!(status.is_success());
    assert_eq!(node, NodeId::of(3));

    let (status, node) = client.stop_node(NodeId::of(3)).expect("an answer");
    assert!(status.is_success());
    assert_eq!(node, NodeId::of(3));

    stub.join().expect("the simulated spacecraft answered both");
}

/// A client with no node link refuses a node command rather than sending it.
///
/// The link is what a node command goes on, and a client may be built with
/// the spacecraft's alone -- a program that only pings, or watches beacons.
/// Refused before anything is sent: a command on the wrong socket means the
/// two ends are not reading the same configuration, and the spacecraft is
/// right to refuse one.
#[test]
fn a_client_with_no_node_link_refuses_a_node_command() {
    // Nothing is listening: the refusal happens before anything is sent, so
    // there is nothing for a far end to do.
    let spacecraft =
        UdpConnection::new("127.0.0.1:0", "127.0.0.1:1").expect("connection");
    let mut client =
        TcsClient::spacecraft_only(Box::new(spacecraft), listening());
    let said =
        format!("{}", client.start_node(NodeId::of(0)).expect_err("refused"));
    assert!(
        said.contains("node") && said.contains("link"),
        "the refusal should say why: {said}"
    );
}

#[test]
fn every_operation_reaches_the_spacecraft_and_comes_back() {
    let (addr, stub) = stub_spacecraft(10);
    let mut client = client_to(&addr);

    assert!(client.ping().unwrap().header.status.is_success());

    // What each end read, which is the first thing a link says. Both come
    // back, so that the caller can tell a version difference from a
    // configuration difference rather than being handed a verdict.
    let version = ConfigVersion::of_this_build();
    let digest = ConfigDigest([0x5A; 16]);
    assert_eq!(client.connect(digest).unwrap(), (version, digest));
    assert_eq!(
        client.restart_arm(ArmKey(0x1234), digest).unwrap(),
        CommandStatus::Success
    );
    assert_eq!(
        client.restart(ArmKey(0x1234), digest).unwrap(),
        CommandStatus::Success
    );

    // Nothing is held back after a RESTART: the vehicle is what refuses a
    // command that follows it, answering it Unmatched until the start that
    // comes back is matched. The simulated spacecraft answers everything, so
    // these all succeed, a PING among them.
    assert_eq!(
        client
            .start_node(NodeId::of(2))
            .map(|(status, _)| status)
            .unwrap(),
        CommandStatus::Success
    );
    assert!(client.ping().unwrap().header.status.is_success());
    // And the three go again, as they go at any time.
    assert_eq!(client.connect(digest).unwrap(), (version, digest));
    assert_eq!(
        client.restart_arm(ArmKey(0x5678), digest).unwrap(),
        CommandStatus::Success
    );
    assert_eq!(
        client.restart(ArmKey(0x5678), digest).unwrap(),
        CommandStatus::Success
    );

    stub.join()
        .expect("the simulated spacecraft answered every command");
}

#[test]
fn a_spacecraft_that_does_not_answer_times_out() {
    // Nothing is listening, so this is what a control application sees when
    // the link is down: an error rather than a wait with no end.
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap().to_string();
    drop(socket);

    let connection = UdpConnection::new("127.0.0.1:0", &addr).unwrap();
    let nodes = UdpConnection::new("127.0.0.1:0", &addr).unwrap();
    let mut client = TcsClient::of_a_graph(
        Box::new(connection),
        Box::new(nodes),
        listening(),
    );
    client.set_timeout(Duration::from_millis(250));
    // Matched for commanding, so that a PING goes and is not refused unsent.
    let mark = client.matched().before_connect();
    client.matched().connect_answered(DIGEST, mark);

    assert!(client.ping().is_err(), "a silent link should be an error");
}
