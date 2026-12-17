//! The C/C++ ground station, built against `tcsmoc-c.h` as C and as C++,
//! run against a vehicle the Rust plays.
//!
//! What keeps the header honest. It is written by hand, so the only proof that
//! it says what the library does is a program that compiles against it and
//! works: `examples/ground.c` with gcc and `examples/ground.cpp` with g++, each
//! linked with the `libtcsmoc_c.a` this crate builds, each run against a
//! simulated vehicle that sends beacons as tcspecial serializes them, answers
//! CONNECT, PING and QUERY_NODE, takes a datum sent up to the gateway node, and
//! sends one datum down from it. The two must print the same lines, and the
//! right ones: among them that a PING and a datum sent up are refused unsent
//! before the station is matched, that it is matched for listening by the
//! vehicle's beacon and for commanding by its Connect, and what it has counted
//! of what the vehicle sent.
//!
//! The ports are free ones, found as the test starts. Where there is no gcc
//! or g++ this says so and passes: it tests the header, and a machine with no
//! C compiler has no C program to break.

use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tcsprotocol::config_digest::{digest_of_file, ConfigVersion};
use tcsprotocol::node::vehicle::ping;
// The link's command, beside std's process Command.
use tcsprotocol::status::{ErrorNumber, VehicleStatus};
use tcsprotocol::status_version::StatusVersion;
use tcsprotocol::Command as LinkCommand;
use tcsprotocol::{
    Beacon, CommandStatus, ConnectTelemetry, DHSample, NodeCounts, NodeId,
    PingTelemetry, QueryConsolidatorTelemetry, QueryNodeSampleTelemetry,
    QueryNodeTelemetry, QueryStatusTelemetry, QueryThreadsTelemetry, Reason,
    RestartArmTelemetry, RestartTelemetry, SetNodeTelemetry, Telemetry,
    ThreadRole, ThreadStack, Timestamp, NO_NODE,
};
use tcsprotocol::{QueryStatusVersionTelemetry, QueryVersionTelemetry};

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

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

/// Compiles a ground station against `tcsmoc-c.h` and the library.
///
/// # Arguments
///
/// * `compiler` - The compiler to run: "gcc" or "g++".
/// * `standard` - The language standard's flag, such as "-std=c11".
/// * `source`   - The program's file, in `examples/`.
/// * `library`  - The `libtcsmoc_c.a` to link with.
/// * `out`      - Where the program is written.
///
/// # Returns
///
/// The program's path, or `None` where there is no such compiler.
///
/// # Panics
///
/// If the compiler cannot be run for another reason, or fails.
fn compiled(
    compiler: &str,
    standard: &str,
    source: &str,
    library: &Path,
    out: &Path,
) -> Option<PathBuf> {
    let ran = Command::new(compiler)
        .args([standard, "-Wall", "-Wextra", "-Werror", "-pedantic"])
        .arg(here().join("examples").join(source))
        .arg("-I")
        .arg(here().join("include"))
        .arg(library)
        .args(["-lpthread", "-ldl", "-lm", "-o"])
        .arg(out)
        .output();
    let ran = match ran {
        Ok(ran) => ran,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("there is no {compiler}, so {source} is not built");
            return None;
        }
        Err(e) => panic!("{compiler} could not be run: {e}"),
    };
    assert!(
        ran.status.success(),
        "{compiler} {source}:\n{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    Some(out.to_path_buf())
}

/// Runs a ground station against a simulated vehicle, and checks what it
/// printed.
///
/// # Arguments
///
/// * `program` - The compiled ground station.
///
/// # Returns
///
/// What the program printed on standard output, with the configuration's
/// digest replaced by `<digest>`, which differs from run to run.
///
/// # Panics
///
/// If the program or the vehicle fails, the vehicle is not sent the
/// commands expected, or the program does not print the lines expected.
fn against_a_vehicle(program: &Path) -> String {
    // The vehicle's sockets: where beacons come from, where commands are
    // taken, where node commands are taken, where the gateway node takes a
    // ping, and where its data is sent from.
    let beacon = bound();
    let interpreter = bound();
    let nodes = bound();
    let uplink = bound();
    let sender = bound();
    for socket in [&interpreter, &nodes, &uplink] {
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .expect("a timeout");
    }
    let (beacons, ground_data, cmd_from, nodes_from) =
        (free(), free(), free(), free());

    let dir = tempfile::tempdir().expect("a directory");
    let configuration = dir.path().join("ground.ytcs");
    let state = dir.path().join("tcspecial.state").display().to_string();
    std::fs::write(
        &configuration,
        format!(
            "tcspecial:
  gateway: radio
  interface: \"f15fb48a4356b5fb0a946594c2429773\"
  beacon:
    default_interval: \"5 s\"
    recv: \"127.0.0.1:{beacons}\"
    reset_interval: \"1 s\"
    send: \"127.0.0.1:{}\"
  log:
    directory: \"{}\"
    segment_size: \"65536\"
  device_command:
    dest_base: \"127.0.0.1:{}\"
    source_base: \"127.0.0.1:{nodes_from}\"
  device_telemetry:
    dest_base: \"127.0.0.1:{}\"
    source_base: \"127.0.0.1:{}\"
  state_file: \"{state}\"
  max_consolidator_inputs: \"32\"
  tcs_cmd:
    recv: \"127.0.0.1:{}\"
    send: \"127.0.0.1:{cmd_from}\"
gateways:
  - type gateway_radio:
      - gateway: gateway
        address: \"127.0.0.1:{}\"
        ground_base: \"127.0.0.1:{}\"
        moc-out: [ping.gateway]
        world-in: [ping]
vehicle:
  - type ping:
      - compute: ping
        world-out: [gateway.ping]
        moc-in: [gateway]
",
            port(&beacon),
            dir.path().display(),
            port(&nodes),
            free(),
            free(),
            port(&interpreter),
            port(&uplink),
            // ping's name sorts after the gateway node's, so it is node
            // id 1 and its data arrives one above the base.
            ground_data - 1,
        ),
    )
    .expect("written");
    let digest = digest_of_file(&configuration).expect("it digests");
    // What the vehicle worked out of it, which the station compares with
    // what it worked out itself.
    let links = tcsprotocol::graph::link_table::digest_of(
        &tcsprotocol::graph::Graph::load(&configuration).expect("it reads"),
    )
    .expect("its links work out");
    let version = ConfigVersion::of_this_build();

    let stop = Arc::new(AtomicBool::new(false));
    let vehicle = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 65535];
            let mut sequence = 0;
            let mut answered = Vec::new();
            let mut sent_up = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                sequence += 1;
                let datagram =
                    // Locked, and without its segsend, so that the
                    // station asks its status.
                    Beacon::new(sequence, version, digest, links)
                        .memory_locked(true)
                        .ask_status(true)
                        .to_bytes();
                let _ = beacon.send_to(&datagram, ("127.0.0.1", beacons));

                // A ping, answered as the ping node answers it, down to where
                // the ground takes the ping node's data; and anything else
                // sent up, kept to say what arrived.
                if let Ok((size, _)) = uplink.recv_from(&mut buffer) {
                    match ping::reply(
                        &buffer[..size],
                        ping::now().expect("a clock"),
                    ) {
                        Ok(answer) => {
                            // A string, sent the ground after the count of
                            // its bytes, in groups of seven bits.
                            let mut counted = Vec::new();
                            tcsprotocol::link_type::counted(
                                answer.as_bytes(),
                                tcsprotocol::link_type::Count::Groups,
                                &mut counted,
                            )
                            .expect("counted");
                            sender
                                .send_to(&counted, ("127.0.0.1", ground_data))
                                .expect("the answer");
                        }
                        Err(_) => sent_up.push(buffer[..size].to_vec()),
                    }
                }

                for link in [&interpreter, &nodes] {
                    let Ok((size, from)) = link.recv_from(&mut buffer) else {
                        continue;
                    };
                    let command =
                        LinkCommand::read(&buffer[..size]).expect("a command");
                    let seq = command.sequence();
                    answered.push(command.cmd_type());
                    let answer = match &command {
                        LinkCommand::Connect(_) => Telemetry::Connect(
                            ConnectTelemetry::new(seq, version, digest, 1),
                        ),
                        LinkCommand::Ping(_) => Telemetry::Ping(
                            PingTelemetry::new(seq, CommandStatus::Success),
                        ),
                        // The fixed queries, which go before a match.
                        LinkCommand::QueryVersion(_) => {
                            Telemetry::QueryVersion(QueryVersionTelemetry::new(
                                seq,
                                CommandStatus::Success,
                                version,
                            ))
                        }
                        LinkCommand::QueryStatusVersion(_) => {
                            Telemetry::QueryStatusVersion(
                                QueryStatusVersionTelemetry::new(
                                    seq,
                                    CommandStatus::Success,
                                    StatusVersion::CURRENT as u16,
                                ),
                            )
                        }
                        // A node left stopped because its thread could
                        // not be started, which the station says.
                        LinkCommand::QueryNode(cmd) => Telemetry::QueryNode(
                            QueryNodeTelemetry::new(
                                seq,
                                CommandStatus::Success,
                                cmd.node,
                                false,
                                NodeCounts::default(),
                            )
                            .with_thread(ErrorNumber::NoThread),
                        ),
                        // Refused as the vehicle refuses one, with its
                        // reason: which the ground station prints. With a
                        // status no build yet has, as a vehicle of a later
                        // build might answer, which the station says is a
                        // refusal, by its number.
                        LinkCommand::SetNode(cmd) => Telemetry::SetNode(
                            SetNodeTelemetry::new(
                                seq,
                                CommandStatus::Unknown(42),
                                cmd.node,
                            )
                            .because(Reason::of(
                                "no command binding says the ground may set \
                                \"ping.count\"",
                            )),
                        ),
                        LinkCommand::QueryNodeSample(cmd) => {
                            // What it took: "ping", four bytes of a transfer
                            // of six; and nothing given.
                            let mut taken = DHSample::new();
                            taken.time = Some(Timestamp { micros: 1_000_000 });
                            taken.len = 4;
                            taken.total = 6;
                            taken.bytes[..4].copy_from_slice(b"ping");
                            Telemetry::QueryNodeSample(
                                QueryNodeSampleTelemetry::new(
                                    seq,
                                    CommandStatus::Success,
                                    cmd.node,
                                    taken,
                                    DHSample::new(),
                                ),
                            )
                        }
                        // Three threads: the main thread, the commands
                        // thread and the ping node's.
                        LinkCommand::QueryThreads(cmd) => {
                            assert_eq!(cmd.first, 0, "from the first");
                            let mut answer = QueryThreadsTelemetry::new(
                                seq,
                                CommandStatus::Success,
                                cmd.first,
                            );
                            answer.threads[..3].copy_from_slice(&[
                                ThreadStack {
                                    role: ThreadRole::Main,
                                    node: NO_NODE,
                                    stack: 8_388_608,
                                    deepest: 40_960,
                                    built: 0,
                                },
                                ThreadStack {
                                    role: ThreadRole::Commands,
                                    node: NO_NODE,
                                    stack: 262_144,
                                    deepest: 12_288,
                                    built: 0,
                                },
                                ThreadStack {
                                    role: ThreadRole::Node,
                                    node: NodeId(1),
                                    stack: 65_536,
                                    deepest: 8_192,
                                    built: 20_480,
                                },
                            ]);
                            answer.memory = tcsprotocol::ProcessMemory {
                                mapped: 9_437_184,
                                resident: 7_340_032,
                                locked: 9_437_184,
                                lock_limit: tcsprotocol::UNLIMITED,
                                code: 2_965_504,
                                heap_in_use: 312_320,
                                heap_free: 90_112,
                                ..tcsprotocol::ProcessMemory::default()
                            };
                            Telemetry::QueryThreads(answer.tell(3, 3))
                        }
                        LinkCommand::QueryStatus(_) => {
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
                        // The ping node is no consolidator, and is refused
                        // as tcspecial refuses it.
                        LinkCommand::QueryConsolidator(cmd) => {
                            assert_eq!(cmd.node, NodeId(1), "the ping node");
                            Telemetry::QueryConsolidator(
                                QueryConsolidatorTelemetry::new(
                                    seq,
                                    CommandStatus::InvalidParameter,
                                    cmd.node,
                                    cmd.first,
                                ),
                            )
                        }
                        // Onto the configuration the station read, which is
                        // what a NULL target says.
                        LinkCommand::RestartArm(cmd) => {
                            assert_eq!(cmd.target, digest, "a plain restart");
                            Telemetry::RestartArm(RestartArmTelemetry::new(
                                seq,
                                CommandStatus::Success,
                            ))
                        }
                        LinkCommand::Restart(cmd) => {
                            assert_eq!(cmd.target, digest, "the arm's");
                            Telemetry::Restart(RestartTelemetry::new(
                                seq,
                                CommandStatus::Success,
                            ))
                        }
                        other => panic!(
                            "the ground station sent {:?}",
                            other.cmd_type()
                        ),
                    };
                    let data = answer.to_bytes();
                    link.send_to(&data, from).expect("an answer");

                    // The query answered, data follows, so that the
                    // station has a datum to print.
                    if matches!(command, LinkCommand::QueryNode(_)) {
                        // A string, after the count of its bytes.
                        sender
                            .send_to(
                                b"\x0fhello from ping",
                                ("127.0.0.1", ground_data),
                            )
                            .expect("the datum");
                    }
                }
            }
            (answered, sent_up)
        })
    };

    let ran = Command::new(program)
        .arg("--restart")
        .arg("--send=1")
        .arg(&configuration)
        .output()
        .expect("the ground station runs");
    stop.store(true, Ordering::Relaxed);
    let (answered, sent_up) = vehicle.join().expect("the vehicle stops");

    let printed = String::from_utf8_lossy(&ran.stdout).into_owned();
    assert!(
        ran.status.success(),
        "{}: {printed}\n{}",
        program.display(),
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(
        answered,
        [
            tcsprotocol::CommandType::QueryVersion,
            tcsprotocol::CommandType::QueryStatusVersion,
            tcsprotocol::CommandType::Connect,
            tcsprotocol::CommandType::Ping,
            tcsprotocol::CommandType::QueryNode,
            tcsprotocol::CommandType::SetNode,
            tcsprotocol::CommandType::QueryNodeSample,
            tcsprotocol::CommandType::QueryThreads,
            // Asked by tcs_client_query_status, to read the answer by.
            tcsprotocol::CommandType::QueryStatusVersion,
            tcsprotocol::CommandType::QueryStatus,
            tcsprotocol::CommandType::QueryConsolidator,
            tcsprotocol::CommandType::RestartArm,
            tcsprotocol::CommandType::Restart,
        ],
        "{}: what the vehicle was asked",
        program.display()
    );
    // Once, after the match: the datum sent before it was refused unsent.
    assert_eq!(
        sent_up,
        [b"1".to_vec()],
        "{}: what was sent up",
        program.display()
    );

    // What it printed, with the digest taken out: it is the temporary
    // configuration's, which differs between the two runs.
    let expected = [
        format!("configuration: sha256 {digest}"),
        "ping before a match: refused, unsent".to_string(),
        "send before a match: refused, unsent".to_string(),
        format!("version before a match: Success, {version}"),
        format!(
            "status version before a match: Success, {}",
            StatusVersion::CURRENT as u16
        ),
        // The flight check, `test`: the run simulates.
        // The flight check, `test`: the run simulates; and the status
        // flag, set.
        format!(
            "beacon: Heard, tcspecial v{version} sha256 {digest}, TEST, ASK STATUS"
        ),
        "matched: listening yes, commanding no".to_string(),
        "connect: agrees".to_string(),
        "matched: listening yes, commanding yes".to_string(),
        "ping: answered".to_string(),
        "sent up to gateway: \"1\"".to_string(),
        "query ping (node 1): Success, stopped, thread NoThread".to_string(),
        "set ping count: refused (status 42) -- no command binding says \
        the ground may set \"ping.count\""
            .to_string(),
        "ping sends values: no".to_string(),
        "ping sends decisions: no".to_string(),
        "sample ping: took \"ping\" of 6 bytes, gave nothing".to_string(),
        "memory: 9437184 mapped, 7340032 resident, 9437184 locked".to_string(),
        "where: 2965504 code, 312320 heap in use, 90112 heap free".to_string(),
        "threads: Success, 3 of 3".to_string(),
        "thread main: 40960 of 8388608 bytes".to_string(),
        "thread commands: 12288 of 262144 bytes".to_string(),
        "thread node (node 1): 8192 of 65536 bytes, built 20480".to_string(),
        "status: Success, segsend NotFound: the program is not there"
            .to_string(),
        "status: signals NoError, nodes NoThread".to_string(),
        "consolidator ping: InvalidParameter".to_string(),
        "restart: armed done, restarted done".to_string(),
        "ping ping through gateway: sent".to_string(),
        "data from ping: hello from ping".to_string(),
        "ping ping: answered, round trip timed, up and down summing to it \
        yes"
        .to_string(),
        // Thirteen answers and two data, every one read: the vehicle
        // beacons clear and with this configuration's checksum, so nothing
        // it sends is dropped.
        "packets: 15 received = 15 processed + 0 malformed + 0 mismatched"
            .to_string(),
    ];
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines, expected, "{}", program.display());
    printed.replace(&digest.to_string(), "<digest>")
}

#[test]
fn the_ground_station_works_as_c_and_as_cpp_and_says_the_same() {
    let library = tcs_testing::tcsmoc_c_library();
    let dir = tempfile::tempdir().expect("a directory");
    let c = compiled(
        "gcc",
        "-std=c11",
        "ground.c",
        &library,
        &dir.path().join("ground_c"),
    );
    let cpp = compiled(
        "g++",
        "-std=c++17",
        "ground.cpp",
        &library,
        &dir.path().join("ground_cpp"),
    );

    let said: Vec<String> = [c, cpp]
        .into_iter()
        .flatten()
        .map(|program| against_a_vehicle(&program))
        .collect();
    if let [c, cpp] = said.as_slice() {
        assert_eq!(c, cpp, "the C and the C++ should say the same");
    }
}

/// `examples/consolidation.c`, built as C and as C++, takes a consolidator's
/// datum apart through the header -- each input's name and type, each
/// value, the string from the datum's end back in its place, and the whole
/// as text -- and refuses a datum its layout cannot have made: both say the
/// same, and what they say is what the layout holds.
#[test]
fn a_consolidation_is_taken_apart_from_c_and_cpp() {
    let library = tcs_testing::tcsmoc_c_library();
    let dir = tempfile::tempdir().expect("a directory");
    let fixture = here().join("../tests/consolidator/yamcs.ytcs");
    // The temperature 0x1234, the valve 1, and "hot", after a count of 3.
    let good = "1234 01 03 686f74";
    // A boolean of 2.
    let damaged = "1234 02 03 686f74";
    let mut said = Vec::new();
    for (compiler, standard) in [("gcc", "-std=c11"), ("g++", "-std=c++17")] {
        let Some(program) = compiled(
            compiler,
            standard,
            "consolidation.c",
            &library,
            &dir.path().join(format!("consolidation_{compiler}")),
        ) else {
            continue;
        };
        let run = |datum: &str| {
            let ran = Command::new(&program)
                .arg(&fixture)
                .arg("pack")
                .arg(datum)
                .output()
                .expect("it runs");
            assert!(
                ran.status.success(),
                "{compiler}: {}",
                String::from_utf8_lossy(&ran.stderr)
            );
            String::from_utf8_lossy(&ran.stdout).to_string()
        };
        let (good, damaged) = (run(good), run(damaged));
        assert_eq!(
            good,
            "inputs 3\n\
             input temp u16\n\
             input valve boolean\n\
             input name string(8)\n\
             member temp: 12 34\n\
             member valve: 01\n\
             member name: 68 6f 74\n\
             temp=4660\n\
             valve=1\n\
             name=\"hot\"\n",
            "{compiler}"
        );
        assert!(
            damaged.contains("refused: ") && damaged.contains("valve"),
            "{compiler}: {damaged}"
        );
        said.push(good + &damaged);
    }
    if let [c, cpp] = said.as_slice() {
        assert_eq!(c, cpp, "the C and the C++ should say the same");
    }
}

/// The header alone, included first, compiles as old C and old C++: nothing
/// in it needs more than C99 or C++11. It compiles as C++17 too, where its
/// C++ section, `tcs::config`, comes in.
#[test]
fn the_header_stands_alone_in_c_and_in_cpp() {
    let dir = tempfile::tempdir().expect("a directory");
    let source = dir.path().join("only.c");
    std::fs::write(
        &source,
        "#include \"tcsmoc-c.h\"\nint main(void) { return 0; }\n",
    )
    .expect("written");
    for (compiler, language, standard) in [
        ("gcc", "c", "-std=c99"),
        ("g++", "c++", "-std=c++11"),
        ("g++", "c++", "-std=c++17"),
    ] {
        let ran = Command::new(compiler)
            .args([
                "-x",
                language,
                standard,
                "-Wall",
                "-Wextra",
                "-Werror",
                "-pedantic",
                "-c",
            ])
            .arg("-I")
            .arg(here().join("include"))
            .arg(&source)
            .arg("-o")
            .arg(dir.path().join("only.o"))
            .output();
        match ran {
            Ok(ran) => assert!(
                ran.status.success(),
                "{compiler} {standard}:\n{}",
                String::from_utf8_lossy(&ran.stderr)
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                eprintln!(
                    "there is no {compiler}, so the header is not compiled \
                    as {language}"
                )
            }
            Err(e) => panic!("{compiler} could not be run: {e}"),
        }
    }
}

/// Runs `examples/configuration-nodes.c`, built, on a file.
///
/// # Arguments
///
/// * `program` - The program.
/// * `file`    - The configuration.
/// * `refused` - The node it is to refuse, if any.
///
/// # Returns
///
/// What it printed.
///
/// # Panics
///
/// If it does not run, or fails.
fn nodes_read(program: &Path, file: &Path, refused: Option<&str>) -> String {
    let ran = Command::new(program)
        .arg(file)
        .args(refused)
        .output()
        .expect("it runs");
    assert!(
        ran.status.success(),
        "{}: {}",
        program.display(),
        String::from_utf8_lossy(&ran.stderr)
    );
    String::from_utf8_lossy(&ran.stdout).to_string()
}

/// A configuration read through callbacks written in C, and in C++, is
/// given every node the Rust tree holds, in the same order, with each XML
/// node's line; what the C made of one callback is handed to the next; and
/// a node the C refuses stops the reading there, with the place said and
/// everything made freed, by the program or by its drop.
#[test]
fn a_configuration_is_read_through_callbacks_from_c_and_cpp() {
    let library = tcs_testing::tcsmoc_c_library();
    let dir = tempfile::tempdir().expect("a directory");
    let base = here().join("../examples/thermostat-common/thermostat");
    let (ytcs, xtcs) =
        (base.with_extension("ytcs"), base.with_extension("xtcs"));
    let graph = tcsprotocol::graph::handler::parse(
        tcsprotocol::format::ConfigFormat::Yaml,
        &tcsos::fs::read_to_string(&ytcs).expect("the example"),
    )
    .expect("the tree");
    let mut expected = String::new();
    for (section, types) in [
        ("gateways", &graph.gateways),
        ("vehicle", &graph.vehicle),
        ("devices", &graph.devices),
    ] {
        for typed in types {
            for node in &typed.nodes {
                // A device is printed with the maker and part it is under.
                let part = node.part.as_ref().map_or(String::new(), |p| {
                    format!(" {}/{}", p.manufacturer, p.part)
                });
                expected += &format!(
                    "node {section} {}{part} {}\n",
                    typed.node_type, node.node.name
                );
            }
        }
    }
    let counted = |said: &str| {
        let last = said.lines().last().expect("a count");
        let words: Vec<&str> = last.split(' ').collect();
        assert_eq!(words.len(), 4, "{last}");
        assert_eq!(words[1], words[3], "everything made is freed: {last}");
        words[1].parse::<usize>().expect("a count")
    };
    let refused = graph.devices[0].nodes[0].node.name.clone();
    let mut said = Vec::new();
    for (compiler, standard) in [("gcc", "-std=c11"), ("g++", "-std=c++17")] {
        let Some(program) = compiled(
            compiler,
            standard,
            "configuration-nodes.c",
            &library,
            &dir.path().join(format!("nodes_{compiler}")),
        ) else {
            continue;
        };
        let from_yaml = nodes_read(&program, &ytcs, None);
        let from_xml = nodes_read(&program, &xtcs, None);
        assert!(counted(&from_yaml) > 0, "{compiler}: {from_yaml}");
        counted(&from_xml);
        let yaml_nodes: String = from_yaml
            .lines()
            .filter(|l| l.starts_with("node "))
            .map(|l| l.to_string() + "\n")
            .collect();
        assert_eq!(yaml_nodes, expected, "{compiler}");
        // The XML says the same, and the line each node's element is on.
        let text = tcsos::fs::read_to_string(&xtcs).expect("the example");
        let lines: Vec<&str> = text.lines().collect();
        let mut xml_nodes = String::new();
        for line in from_xml.lines().filter(|l| l.starts_with("node ")) {
            let (node, at) = line.split_once(" line ").expect("a line");
            let at: usize = at.parse().expect("a number");
            let name = node.rsplit(' ').next().expect("a name");
            assert!(
                lines[at - 1].contains(&format!("name=\"{name}\"")),
                "{compiler}: {line}: {}",
                lines[at - 1]
            );
            xml_nodes += &format!("{node}\n");
        }
        assert_eq!(xml_nodes, expected, "{compiler}");

        for file in [&ytcs, &xtcs] {
            let stopped = nodes_read(&program, file, Some(&refused));
            assert!(
                stopped.contains("refused: ")
                    && stopped.contains("this node is the one refused"),
                "{compiler}: {stopped}"
            );
            assert!(
                !stopped.lines().any(|l| l.starts_with("node ")),
                "{compiler}: {stopped}"
            );
            counted(&stopped);
            said.push(stopped);
        }
        said.push(from_yaml + &from_xml);
    }
    if let [a, b, c, d, e, f] = said.as_slice() {
        assert_eq!((a, b, c), (d, e, f), "C and C++ should say the same");
    }
}

/// A simulator file read through callbacks written in C, and in C++, is
/// given every simulated device and physical component the Rust tree
/// holds, in YAML, and each XML device with its line; and a device the C
/// refuses stops the reading there, with everything made freed.
#[test]
fn a_simulator_file_is_read_through_callbacks_from_c_and_cpp() {
    let library = tcs_testing::tcsmoc_c_library();
    let dir = tempfile::tempdir().expect("a directory");
    let yaml = here().join("../examples/thermostat-common/thermostat-sim.yaml");
    let xml = dir.path().join("two-sim.xml");
    std::fs::write(
        &xml,
        "<simulator>\n<simulated_devices>\n<type name=\"network\">\n\
         <device name=\"a\"><protocol>udp</protocol></device>\n\
         <device name=\"b\"><protocol>udp</protocol></device>\n\
         </type>\n</simulated_devices>\n</simulator>\n",
    )
    .expect("written");
    let tree = tcsprotocol::sim_config::SimConfigFile::load(&yaml)
        .expect("the example");
    let mut expected: Vec<String> = tree
        .simulated_devices
        .iter()
        .map(|p| {
            // A device is printed with the maker and part it is under.
            let part = p.settings.part.as_ref().map_or(String::new(), |p| {
                format!(" {}/{}", p.manufacturer, p.part)
            });
            format!(
                "device {}{part} {}",
                p.settings.dh_type.as_deref().unwrap_or(""),
                p.name
            )
        })
        .chain(
            tree.world
                .iter()
                .flat_map(|w| w.physical.components.iter())
                .map(|c| format!("component {} {}", c.type_name(), c.name())),
        )
        .collect();
    expected.sort();
    let counted = |said: &str| {
        let last = said.lines().last().expect("a count");
        let words: Vec<&str> = last.split(' ').collect();
        assert_eq!(words.len(), 4, "{last}");
        assert_eq!(words[1], words[3], "everything made is freed: {last}");
    };
    let refused = tree.simulated_devices[0].name.clone();
    let mut said = Vec::new();
    for (compiler, standard) in [("gcc", "-std=c11"), ("g++", "-std=c++17")] {
        let Some(program) = compiled(
            compiler,
            standard,
            "simulator-devices.c",
            &library,
            &dir.path().join(format!("sim_{compiler}")),
        ) else {
            continue;
        };
        let from_yaml = nodes_read(&program, &yaml, None);
        counted(&from_yaml);
        let mut lines: Vec<String> = from_yaml
            .lines()
            .filter(|l| l.starts_with("device ") || l.starts_with("component "))
            .map(str::to_string)
            .collect();
        lines.sort();
        assert_eq!(lines, expected, "{compiler}");

        let from_xml = nodes_read(&program, &xml, None);
        counted(&from_xml);
        assert!(
            from_xml.starts_with(
                "device network a line 4\ndevice network b line 5\n"
            ),
            "{compiler}: {from_xml}"
        );
        let stopped = nodes_read(&program, &yaml, Some(&refused));
        assert!(
            stopped.contains("refused: ")
                && stopped.contains("this is the one refused")
                && stopped.contains("line "),
            "{compiler}: {stopped}"
        );
        counted(&stopped);
        said.push(from_yaml + &from_xml + &stopped);
    }
    if let [c, cpp] = said.as_slice() {
        assert_eq!(c, cpp, "the C and the C++ should say the same");
    }
}
