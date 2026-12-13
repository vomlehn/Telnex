//! Starting a configuration, and stopping it.
//!
//! The program-level part of running a graph: read the file, check it, say
//! what is about to run, run it, and stop when the vehicle is asked to. It is
//! apart from [`crate::runtime::system`] on purpose -- that module is the
//! assembly and the loop and has no signals, no logging and no exit codes in
//! it, which is what lets a whole configuration be run in a test.
//!
//! # Checked before anything opens
//!
//! `Graph::check` is run here even though `tcs-verify` runs it on the ground.
//! The same code, on the same file, in both places: a configuration that
//! reached a vehicle unchecked is the one case where the ground tool cannot
//! help, and a bus opened on the strength of a file nobody checked is worse
//! than a vehicle that will not start.

use std::sync::atomic::{AtomicBool, Ordering};
use tcsos::time::Instant;

use log::{debug, error, info, warn};
use tcsprotocol::config_digest::{ConfigDigest, ConfigVersion};
use tcsprotocol::graph::Graph;
use tcsprotocol::simulate::{judge, refusals, Host, Judged, Mode};
use tcsprotocol::status::ErrorNumber;
use tcsprotocol::Links;

use crate::beacon_send::BeaconSend;
use crate::flight_checks::Checked;
use crate::runtime::bus::{Bus, BusReader};
use crate::runtime::choose;
use crate::runtime::command::{Commands, Flying};
use crate::runtime::fabric::Moved;
use crate::runtime::held::Held;
use crate::runtime::matched::Matched;
use crate::runtime::node_state::Nudge;
use crate::runtime::restart;
use crate::runtime::system::{described, System};
use crate::runtime::vehicle_status;
use crate::segsend::{self, SegSend};
use crate::telemetry_log::TelemetryLog;

/// Whether something has asked this process to stop.
static STOPPING: tcsos::local::Local<AtomicBool> =
    tcsos::local::Local::new(AtomicBool::new(false), || AtomicBool::new(false));

/// What wakes the loop to notice that it is to stop, once there is a loop:
/// it may be asleep until a device sends something, which may be never.
static LOOP: tcsos::local::Local<std::sync::Mutex<Option<Nudge>>> =
    tcsos::local::Local::new(std::sync::Mutex::new(None), || {
        std::sync::Mutex::new(None)
    });

/// Asks the loop to stop, and wakes it to notice.
fn stop() {
    // Before the poke, so that a loop it wakes finds it set.
    STOPPING.store(true, Ordering::SeqCst);
    if let Some(nudge) = LOOP.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
    {
        nudge.poke();
    }
}

/// The run's simulation mode, from its simulator file, once `run_graph` has been given
/// it: none until then, the flight setting.
///
/// Held for the process, as the quiet flag is, because it is one fact about the
/// whole run and is asked where a node is opened -- at the start and again on
/// every START_NODE -- far below anything that could be handed it: see
/// `EndpointPort::open`, where a node with a `sim_address` is reached over UDP
/// when the run simulates.
static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();

/// The run's simulation mode: see [`MODE`].
pub fn mode() -> Mode {
    MODE.get().copied().unwrap_or(Mode::None)
}

/// Whether the startup summary is left unsaid: `-q` or `--quiet`.
static QUIET: tcsos::local::Local<AtomicBool> =
    tcsos::local::Local::new(AtomicBool::new(false), || AtomicBool::new(false));

/// Leaves the startup summary unsaid, for the rest of this process.
///
/// For `main`, once, before anything starts: a program that starts tcspecial
/// to show something else -- the examples' ground stations -- has its own
/// console to keep, and the summary is for somebody watching the vehicle
/// itself start. What stops a start is said whatever this says: a vehicle
/// that will not run must say why to whoever started it.
pub fn be_quiet() {
    QUIET.store(true, Ordering::Relaxed);
}

/// Says one line of the startup summary on stderr, unless told to be quiet.
///
/// The summary is what somebody watching a vehicle start compares against
/// the file they think is flying: the shape of the graph, the build and the
/// digest, the log, the beacon and the command addresses. One place that
/// says them, so that quiet means all of them.
///
/// # Arguments
///
/// * `line` - The line, without its newline.
pub fn summary(line: impl std::fmt::Display) {
    if !QUIET.load(Ordering::Relaxed) {
        eprintln!("{line}");
    }
}

/// Chooses, checks and runs a configuration under the simulation mode
/// `mode`, until asked to stop.
///
/// Which configuration is [`choose::choose`]'s: the one the state file names,
/// the confirmed one, or the one in `path`, on tcspecial's command line. It
/// says in the log and the summary which it ran and why.
///
/// Every reason it could not start, rather than the first: a file with three
/// problems in it is one trip to a desk, where one problem at a time is three.
///
/// The mode given is the one [`mode`] says from then on.
///
/// # Arguments
///
/// * `first`   - tcsload's answer for the configuration on tcspecial's
///               command line.
/// * `mode`    - The run's simulation mode, from its simulator file.
/// * `checked` - That every check for test code has been made, which the
///               beacons say the outcome of: see `crate::flight_checks`.
///
/// # Returns
///
/// Nothing, once the vehicle has stopped and [`clean_up`] has let go of
/// everything it held.
///
/// # Errors
///
/// Every reason the configuration could not start, each a line beginning
/// with the file it is about: a file that does not load, the checks'
/// problems, types this build lacks, devices the mode refuses, and anything
/// that could not be opened, bound or started; and whether that is final.
pub fn run_graph(
    first: tcsprotocol::loaded::Loaded,
    mode: Mode,
    checked: Checked,
) -> Result<(), Failed> {
    let _ = MODE.set(mode);

    // Which configuration, before anything else: the state file and the
    // configurations kept are read, every configuration tried is checked
    // with the checks the ground tool runs, against the same code, and the
    // state file is written with the choice before the first beacon goes.
    let chosen = choose::choose(first).map_err(|refused| Failed {
        problems: refused.problems,
        final_: refused.of_the_bottom,
    })?;
    for note in &chosen.notes {
        warn!("{note}");
    }
    let digest = chosen.loaded.digest;
    let shown = chosen.loaded.path.display().to_string();
    let path = shown.as_str();
    info!("running configuration {digest}, {path}: {}", chosen.why);
    let graph = &chosen.loaded.graph;

    // What is about to run, before anything is opened: on stderr as the
    // command addresses are, because it is what somebody watching a vehicle
    // start compares against the file they think is flying.
    summary(format!("{path}: {}", shape_of(graph)));
    for (name, what) in described(graph) {
        summary(format!("  {name}: {what}"));
    }
    // Which configuration and why, and which kind of start this is, because
    // they are the first thing somebody reading a log after an unexpected
    // restart asks.
    summary(format!("configuration {digest}: {}", chosen.why));
    summary(if chosen.commanded {
        "a commanded restart"
    } else {
        "not commanded"
    });

    // Whether each device is a real, a dummy or a simulated device, judged
    // from what is at the end of its endpoint and before anything is opened,
    // and the run refused here if the mode is not met: opening is not always
    // harmless, and a check made after opening would already have done what
    // simulate: all exists to prevent. Said in the summary whatever the
    // answer, because what kind of run this is is what somebody watching it
    // start needs to know first.
    let refused = judged_against(graph, mode);
    if !refused.is_empty() {
        return Err(Failed {
            problems: refused
                .iter()
                .map(|refusal| format!("{path}: {refusal}"))
                .collect(),
            // The same at every start, devices being what they are, and
            // final where nothing is beneath to stand in.
            final_: chosen.loaded.path == chosen.boot.command_line,
        });
    }

    // What this vehicle is serving: the build and the configuration's
    // digest. The ground compares the digest in every beacon with its own,
    // which is how it knows the vehicle is running the configuration it is
    // reading -- the same ports, the same node ids, the same nodes.
    summary(format!(
        "tcspecial v{} md5 {digest}",
        ConfigVersion::of_this_build()
    ));

    // The stack each node's thread is given, before the first is made. Said
    // in the summary, because a stack too small is a vehicle that aborts,
    // and whoever reads why first asks this.
    let stack = graph
        .tcspecial
        .as_ref()
        .and_then(|section| {
            tcsprotocol::graph::parameters::ci_config_of(
                &tcsprotocol::graph::parameters::flatten(section),
            )
            .and_then(|json| json.to_ci_config())
            .ok()
        })
        .map_or(tcsprotocol::THREAD_STACK_DEFAULT, |ci| ci.thread_stack);
    crate::runtime::thread::set_stack(stack);
    summary(format!("node thread stack: {stack} bytes"));
    // Room to measure a thread for each node and each device's link to
    // the ground, which are at most as many as the nodes, and tcspecial's
    // own: see `runtime::thread`.
    crate::runtime::thread::expect(2 * graph.nodes.len() + 8);

    // What every log hands its filled segments to, found before any log is
    // opened: opening one hands over what an earlier run left in it.
    let segsend =
        segsend_for(graph).map_err(|why| vec![format!("{path}: {why}")])?;

    // Whether the ground has matched this start, which every start begins
    // without: the beacons carry the restart flag, the links to the ground
    // send nothing and the commands but three are refused until a CONNECT
    // carrying this configuration's checksum. Made before anything that
    // asks it.
    let matched = Matched::at_a_start();

    // The software bus, for a configuration that answers to cFS: every link
    // below is carried over it, so it is opened before any of them.
    let bus = open_bus(graph).map_err(|why| vec![format!("{path}: {why}")])?;
    let shared = bus.as_ref().map(|(bus, _)| bus.clone());

    let system = System::of(
        graph,
        Instant::now(),
        segsend.clone(),
        matched.clone(),
        shared.clone(),
    )?;
    // What was opened, which the line above already says the shape of: for
    // somebody looking at how the running system is put together.
    debug!("{path}: {system:?}");

    // What the vehicle sends to the ground, kept where the configuration
    // says: opened before anything that records into it, so that a log
    // directory that is not there stops the start rather than losing the
    // first beacons to it.
    let telemetry_log = telemetry_log(graph, &segsend)
        .map_err(|why| vec![format!("{path}: {why}")])?;

    // Beacons, once everything has opened: a vehicle that will not start has
    // nothing to announce. Made here and started below, once the command
    // links are open. Held until the vehicle stops.
    let beacon = beacons(
        graph,
        digest,
        checked,
        telemetry_log.clone(),
        matched.clone(),
        shared.as_ref(),
    )
    .map_err(|why| vec![format!("{path}: {why}")])?;

    // And the ground's commands, on a thread of their own. After the beacons
    // because a CONNECT or a RESTART retimes them, and after the ports
    // because the first thing the ground may do is stop a node: a command
    // link that opened before the nodes did could be asked to stop one that
    // does not exist yet.
    let flying = Flying {
        version: ConfigVersion::of_this_build(),
        digest,
        held: Held::of(digest, chosen.boot.clone()),
    };
    let commands = command_links(
        graph,
        system.states(),
        system.workbench(),
        flying,
        beacon.clone(),
        telemetry_log.clone(),
        matched,
        chosen.boot.state_file.as_deref(),
        bus,
    )
    .map_err(|why| vec![format!("{path}: {why}")])?;

    // Only now the first beacon, which tells the ground the vehicle is up:
    // a ground that answers it with a CONNECT finds the command links open.
    if let Some(beacon) = &beacon {
        beacon.start();
    }

    let mut running = Running {
        system,
        commands,
        beacon,
        telemetry_log,
    };
    // The loop's own wakeup, taken before the loop borrows the system: a pass
    // waiting for the next group to come due is woken by work the command
    // interpreter has queued, so a command is acted on between stages rather
    // than when the group is read.
    let nudge = running.system.nudge();
    // And what a stop wakes it through, before a stop is listened for.
    *LOOP.lock().unwrap_or_else(|e| e.into_inner()) = Some(nudge.clone());
    listen_for_stop();
    running
        .system
        .run(&asked_to_stop, report, move |waiting| nudge.wait(waiting));

    clean_up(running);
    info!("{path}: stopped");
    Ok(())
}

/// Why a configuration did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// Each reason, a line beginning with the file it is about.
    pub problems: Vec<String>,
    /// Whether it is final: the command line's configuration, which nothing
    /// is beneath, refused before anything was opened, for a reason that
    /// is the same at every start. Starting it again would only fail again,
    /// so the child exits with the fatal status. Anything that failed as it
    /// was opened may not fail the next time -- a device that was not there
    /// yet -- and is not final.
    pub final_: bool,
}

impl From<Vec<String>> for Failed {
    /// A failure that is not final: something could not be opened, bound or
    /// started.
    fn from(problems: Vec<String>) -> Failed {
        Failed {
            problems,
            final_: false,
        }
    }
}

/// What a running configuration holds, which [`clean_up`] lets go of.
struct Running {
    /// The nodes, their ports and the loop's threads.
    system: System,
    /// The two command links and their thread, where the configuration
    /// takes commands.
    commands: Option<Commands>,
    /// The beacon sender, where beacons are sent.
    beacon: Option<BeaconSend>,
    /// What the vehicle sent to the ground, kept.
    telemetry_log: TelemetryLog,
}

/// Cleans up the running configuration: tcspecial's function that lets go
/// of everything a configuration held, so that nothing it left in memory
/// survives into the next.
///
/// The command links first -- their thread joined, their sockets closed,
/// and what was queued on them dropped with the sockets -- so that nothing
/// records an answer into a log whose last page has already been written;
/// then the nodes, every port closed and every node's thread joined as the
/// system is dropped; then the log flushed, because the log is the account
/// of what the vehicle sent, and an account missing its last page is one
/// nobody can rely on. The beacon thread is left to the process: a restart
/// `exec`s, which ends it, and it holds nothing the next start reads.
///
/// A restart calls this, as a stop does, before it runs the process again:
/// see [`crate::runtime::restart`].
///
/// # Arguments
///
/// * `running` - What the configuration holds.
fn clean_up(running: Running) {
    let Running {
        system,
        commands,
        beacon,
        telemetry_log,
    } = running;
    if let Some(mut commands) = commands {
        commands.stop();
    }
    drop(beacon);
    drop(system);
    telemetry_log.flush();
}

/// Judges each device of `graph`, says in the summary what each was found
/// to be, and gives whatever `mode` forbids of them: see
/// `tcsprotocol::simulate`.
///
/// # Arguments
///
/// * `graph` - The checked configuration.
/// * `mode`  - The run's simulation mode.
///
/// # Returns
///
/// A line for each device the mode refuses; empty when the run may go on.
fn judged_against(graph: &Graph, mode: Mode) -> Vec<String> {
    let host = Host::this();
    let judged: Vec<(&str, Judged)> = graph
        .nodes
        .iter()
        .filter_map(|node| {
            judge(&host, node, mode).map(|judged| (node.name.as_str(), judged))
        })
        .collect();
    summary(format!("simulation mode: {mode}"));
    for (name, judged) in &judged {
        summary(format!("  {name}: {}", judged.said()));
    }
    let pairs: Vec<(&str, &Judged)> =
        judged.iter().map(|(name, j)| (*name, j)).collect();
    refusals(mode, &pairs)
}

/// Says what a configuration is, in a line: how many nodes, groups and
/// logs, each counted in words -- `1 node, no groups, no logs`, `11 nodes, 1
/// group, 1 log (hkeeping)` -- and the logs named, a log being where to
/// look for what the vehicle kept.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// The line.
fn shape_of(graph: &Graph) -> String {
    let counted = |n: usize, one: &str, many: &str| match n {
        0 => format!("no {many}"),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    let logs: Vec<&str> = graph
        .nodes
        .iter()
        .filter(|node| node.node_type == "log")
        .map(|node| node.name.as_str())
        .collect();
    let mut said = format!(
        "{}, {}, {}",
        counted(graph.nodes.len(), "node", "nodes"),
        counted(graph.groups.len(), "group", "groups"),
        counted(logs.len(), "log", "logs")
    );
    if !logs.is_empty() {
        said.push_str(&format!(" ({})", logs.join(", ")));
    }
    said
}

/// Opens the telemetry log the configuration's `tcspecial` section
/// describes.
///
/// One log for everything the vehicle sends to the ground, which is what
/// makes the downlink reconstructable afterwards: the ground has only what
/// arrived, and this is what was sent. Beacons record into it here, and the
/// command interpreter's answers will when there is one.
///
/// Not the same thing as a `log` node, and not a substitute for one. A log
/// node records what is delivered to it -- the configuration draws the links
/// and decides what is kept -- where this records what leaves the vehicle on
/// a link no graph describes.
///
/// A configuration with no `tcspecial` section, or one naming no log
/// directory, records nothing: see `TelemetryLog::open`.
///
/// # Arguments
///
/// * `graph`   - The checked configuration.
/// * `segsend` - What the log hands its filled segments to.
///
/// # Returns
///
/// The log, which is a disabled one that records nothing where the
/// configuration names no log directory.
///
/// # Errors
///
/// The section's parameters not making a configuration, or the log not
/// opening, as a message.
fn telemetry_log(
    graph: &Graph,
    segsend: &SegSend,
) -> Result<TelemetryLog, String> {
    let Some(section) = graph.tcspecial.as_ref() else {
        return Ok(TelemetryLog::disabled());
    };
    let ci = tcsprotocol::graph::parameters::ci_config_of(
        &tcsprotocol::graph::parameters::flatten(section),
    )?
    .to_ci_config()?;
    let log = TelemetryLog::open(&ci, segsend).map_err(|e| e.to_string())?;
    if log.is_enabled() {
        summary(format!(
            "telemetry log: {}, {}-byte segments",
            ci.log_dir.as_deref().unwrap_or("?"),
            ci.log_segment_bytes
        ));
    }
    Ok(log)
}

/// Looks for `segsend`, and starts the thread that hands every log's filled
/// segments to it, if this configuration keeps a log.
///
/// It is looked for at every start, whether or not the configuration keeps
/// a log -- a `log.directory` in its `tcspecial` section, or a `log` node --
/// and what was found is the vehicle's status (`runtime::vehicle_status`),
/// which every beacon flags and QUERY_STATUS answers. Where it cannot be
/// run, that is said in the log and the startup summary, and the vehicle
/// runs on without it: a configuration that keeps a log leaves each filled
/// segment in its log directory for the next start that has `segsend`.
///
/// # Arguments
///
/// * `graph` - The checked configuration.
///
/// # Returns
///
/// The started handover; [`SegSend::left`] for a configuration that keeps
/// a log where `segsend` cannot be run, and [`SegSend::none`] for one that
/// keeps none.
///
/// # Errors
///
/// The section's parameters not making a configuration, as a message.
fn segsend_for(graph: &Graph) -> Result<SegSend, String> {
    let telemetry = match graph.tcspecial.as_ref() {
        Some(section) => tcsprotocol::graph::parameters::ci_config_of(
            &tcsprotocol::graph::parameters::flatten(section),
        )?
        .to_ci_config()?
        .log_dir
        .is_some(),
        None => false,
    };
    let nodes = graph.nodes.iter().any(|node| node.node_type == "log");
    let keeps = telemetry || nodes;
    let program = match segsend::beside_this_program() {
        Ok(program) => program,
        Err(unusable) => {
            vehicle_status::set_segsend(segsend::error_number(&unusable));
            error!("{unusable}");
            summary(format!(
                "filled log segments: no segsend: {unusable}{}",
                if keeps {
                    ""
                } else {
                    "; this configuration keeps no log, so none is filled"
                }
            ));
            return Ok(if keeps {
                SegSend::left()
            } else {
                SegSend::none()
            });
        }
    };
    vehicle_status::set_segsend(ErrorNumber::NoError);
    if !keeps {
        summary(format!(
            "filled log segments: none, this configuration keeping no log; \
             {} is there",
            program.display()
        ));
        return Ok(SegSend::none());
    }
    match SegSend::start(&program) {
        Ok(started) => {
            summary(format!("filled log segments: {}", program.display()));
            Ok(started)
        }
        Err((number, why)) => {
            vehicle_status::set_segsend(number);
            error!("{why}");
            summary(format!("filled log segments: not handed over: {why}"));
            Ok(SegSend::left())
        }
    }
}

/// Opens the software bus a configuration that answers to cFS is on: binds
/// `sbn.local`, and works out what tcspecial subscribes to and where each
/// command it takes goes, from every message ID the configuration uses.
///
/// # Arguments
///
/// * `graph` - The checked configuration.
///
/// # Returns
///
/// The bus and its one reader, or `None` for a configuration whose links
/// are sockets, or that has no `tcspecial` section.
///
/// # Errors
///
/// The section's parameters not making a configuration, its message IDs
/// not being sound, or `sbn.local` not binding, as a message.
fn open_bus(graph: &Graph) -> Result<Option<(Bus, BusReader)>, String> {
    let Some(section) = graph.tcspecial.as_ref() else {
        return Ok(None);
    };
    let ci = tcsprotocol::graph::parameters::ci_config_of(
        &tcsprotocol::graph::parameters::flatten(section),
    )?
    .to_ci_config()?;
    let Some(settled) = ci.bus() else {
        return Ok(None);
    };
    let used = tcsprotocol::graph::telemetry::msgids(graph)
        .map_err(|refused| refused.why)?;
    let opened = Bus::open(settled, &used)?;
    summary(format!(
        "cFS software bus: SBN {} peer at {}, from {} as processor {} of \
         spacecraft {}, message IDs {:#06x} to {:#06x}",
        settled.sbn.release.name,
        settled.sbn.peer,
        settled.sbn.local,
        settled.sbn.processor_id,
        settled.sbn.spacecraft_id,
        settled.first,
        settled.last
    ));
    Ok(Some(opened))
}

/// Starts sending beacons where the configuration's `tcspecial` section
/// says.
///
/// From `beacon.send` to `beacon.recv`, carrying this build's version, the
/// configuration's digest, the link digest of what was worked out of it
/// (`tcsprotocol::graph::link_table`) and the restart flag, which every
/// start begins with. The state file has been read and written by then, as the
/// configuration was chosen. Every
/// `beacon.reset_interval` until the MOC connects, as every start is, and
/// every `beacon.default_interval` after that: see
/// [`BeaconSend::connected`].
/// An interval of nought sends none. Recorded in the telemetry log, which is
/// the vehicle's own account of what it sent.
///
/// A `beacon.send` that cannot be bound, or a `beacon.recv` that does not
/// resolve, stops the start: a vehicle flying without beacons is one the
/// ground cannot tell from a dead one.
///
/// # Arguments
///
/// * `graph`         - The checked configuration.
/// * `digest`        - The configuration's digest, which every beacon
///                     carries.
/// * `checked`       - That every check for test code has been made, and
///                     what they found, which every beacon carries.
/// * `telemetry_log` - Where each beacon sent is recorded.
/// * `matched`       - Whether the ground has matched this start, which the
///                     restart flag says the opposite of.
/// * `bus`           - The software bus, for a configuration that answers
///                     over one: the beacon is published there, under
///                     `beacon.tlm_msgid`.
///
/// # Returns
///
/// The beacon sender, `None` where none is sent: where there is no
/// `tcspecial` section, which takes no commands either.
///
/// # Errors
///
/// The section's parameters not making a configuration, or the beacon socket
/// not binding or its destination not resolving, as a message.
fn beacons(
    graph: &Graph,
    digest: ConfigDigest,
    checked: Checked,
    telemetry_log: TelemetryLog,
    matched: Matched,
    bus: Option<&Bus>,
) -> Result<Option<BeaconSend>, String> {
    let Some(section) = graph.tcspecial.as_ref() else {
        return Ok(None);
    };
    let ci = tcsprotocol::graph::parameters::ci_config_of(
        &tcsprotocol::graph::parameters::flatten(section),
    )?
    .to_ci_config()?;
    // Worked out once, here, from the configuration the vehicle flies, as
    // the configuration's digest is: what the ground compares with its own.
    let links = tcsprotocol::graph::link_table::digest_of(graph)
        .map_err(|refused| refused.why)?;
    let timing = crate::beacon_send::BeaconTiming {
        default_interval: ci.beacon_interval,
        reset_interval: ci.reset_interval,
    };
    let (sending, way) = match (&ci.links, bus) {
        (Links::Sockets(sockets), _) => (
            BeaconSend::new(
                timing,
                sockets.beacon_send.clone(),
                sockets.beacon_recv.clone(),
                // Under Yamcs, as CCSDS telemetry under beacon.apid.
                sockets.framing.map(|framing| framing.beacon_apid),
                telemetry_log,
                ConfigVersion::of_this_build(),
                digest,
                links,
                checked,
                matched,
            )
            .map_err(|e| e.to_string())?,
            match sockets.framing {
                None => {
                    format!(
                        "{} to {}",
                        sockets.beacon_send, sockets.beacon_recv
                    )
                }
                Some(framing) => format!(
                    "{} to {}, as CCSDS APID {:#x}",
                    sockets.beacon_send,
                    sockets.beacon_recv,
                    framing.beacon_apid
                ),
            },
        ),
        (Links::Bus(settled), Some(bus)) => (
            BeaconSend::on_bus(
                timing,
                bus.publisher(),
                settled.beacon_msgid,
                telemetry_log,
                ConfigVersion::of_this_build(),
                digest,
                links,
                checked,
                matched,
            ),
            format!(
                "published on the software bus as {:#06x}",
                settled.beacon_msgid
            ),
        ),
        (Links::Bus(_), None) => {
            return Err("this configuration answers over a software bus, \
                 and no bus was opened for its beacon"
                .to_string())
        }
    };
    if sending.is_some() {
        summary(format!(
            "{} ms beacon: {way}, link digest {links}, flight check {}",
            ci.beacon_interval.as_millis(),
            checked.found()
        ));
    }
    Ok(sending)
}

/// Starts taking the ground's commands where the configuration's
/// `tcspecial` section says.
///
/// Two links: the spacecraft's at `tcs_cmd.recv`, and the one commands about
/// nodes arrive on at `device_command.dest_base`. See
/// [`crate::runtime::command`], which says why there are two and why the
/// second is one socket.
///
/// A configuration with no `tcspecial` section takes no commands, as it sends
/// no beacons: the section is where the ports are written down, and a vehicle
/// that chose its own would be a vehicle no ground station could find.
///
/// # Arguments
///
/// * `graph`         - The checked configuration.
/// * `states`        - Every node's state, which commands change.
/// * `bench`         - Where the interpreter queues work for the pass.
/// * `flying`        - What the vehicle is flying, for commands that ask.
/// * `beacon`        - The beacon sender, which a CONNECT and a RESTART
///                     retime.
/// * `telemetry_log` - Where answers to the ground are recorded.
/// * `matched`       - Whether the ground has matched this start, which a
///                     matching CONNECT sets and a RESTART clears.
/// * `state_file`    - The state file the command line's configuration
///                     names, which a matching CONNECT and a RESTART write.
/// * `bus`           - The software bus and its reader, for a configuration
///                     that answers over one.
///
/// # Returns
///
/// The running command links, or `None` for a configuration with no
/// `tcspecial` section.
///
/// # Errors
///
/// The section's parameters not making a configuration, or a link not
/// binding or its thread not starting, as a message.
//
// Eight, each a different thing the links are handed by the start, as
// `Commands::start` has: a structure holding them would only be these
// arguments again.
#[allow(clippy::too_many_arguments)]
fn command_links(
    graph: &Graph,
    states: std::sync::Arc<crate::runtime::node_state::NodeStates>,
    bench: crate::runtime::system::Workbench,
    flying: Flying,
    beacon: Option<BeaconSend>,
    telemetry_log: TelemetryLog,
    matched: Matched,
    state_file: Option<&std::path::Path>,
    bus: Option<(Bus, BusReader)>,
) -> Result<Option<Commands>, String> {
    let Some(section) = graph.tcspecial.as_ref() else {
        return Ok(None);
    };
    let mut ci = tcsprotocol::graph::parameters::ci_config_of(
        &tcsprotocol::graph::parameters::flatten(section),
    )?
    .to_ci_config()?;
    // The state file is the command line's configuration's, whichever
    // configuration runs: it is what the next start reads before it knows
    // which configuration that will be, so a configuration that named
    // another would be naming a file no start reads.
    if let Some(state_file) = state_file {
        let state_file = state_file.display().to_string();
        if ci.state_file != state_file {
            warn!(
                "this configuration's state_file is {}, and the state file \
                 is the one the configuration on the command line names, {}",
                ci.state_file, state_file
            );
            ci.state_file = state_file;
        }
    }

    let commands = Commands::start(
        &ci,
        states,
        bench,
        flying,
        beacon,
        telemetry_log,
        matched,
        restart_when_stopped,
        bus,
    )
    .map_err(|e| e.to_string())?;
    // Where they are taken, as the sockets were bound: a configuration may ask
    // for port 0, and then the socket is the only statement of which port that
    // is. On stderr as the beacon line is, because it is what somebody
    // standing at a console reads to find out where to send.
    match ci.bus() {
        None => summary(format!(
            "commands: spacecraft on {}, nodes on {}",
            commands.spacecraft_address(),
            commands.node_address()
        )),
        Some(settled) => summary(format!(
            "commands: on the software bus through {}, the spacecraft's as \
             {:#06x} and each node's from {:#06x}",
            commands.spacecraft_address(),
            settled.cmd_msgid,
            settled.cmd_base
        )),
    }
    Ok(Some(commands))
}

/// Whether the loop should stop.
pub fn asked_to_stop() -> bool {
    STOPPING.load(Ordering::Relaxed)
}

/// Stops, as a signal stops the vehicle: the pass finished, the links closed,
/// the log flushed.
///
/// For the visual window, whose close box stops the tcspecial it shows. The
/// same flag an interrupt sets, so a window closed is a vehicle stopped the
/// way a person at the console would have stopped it.
pub fn stop_as_signalled() {
    stop();
}

/// Stops, as a signal stops the vehicle, and then runs again.
///
/// What an armed RESTART asks for. The vehicle stops the way it always does
/// -- the pass finished, the links closed, the log flushed -- because a
/// restart that left a log part way through a record would lose the record
/// the restart was meant to keep going; [`run_or_report`] then runs it again.
fn restart_when_stopped() {
    restart::ask();
    stop();
}

/// Logs what a pass did, where anything went wrong with it.
///
/// Every refusal, named, as a warning. A pass that delivered everything says
/// nothing: a vehicle reading three sensors every three seconds would
/// otherwise fill a log with the news that it is working.
///
/// # Arguments
///
/// * `moved` - What the pass moved and what it was refused.
fn report(moved: &Moved) {
    for (node, why) in &moved.refused {
        // The node once. A refusal from a port already opens with the node's
        // name -- it is the one fact every complaint in this program carries
        // -- and a line that said it twice reads as though two things went
        // wrong.
        if why.starts_with(&format!("{node}: ")) {
            warn!("{why}");
        } else {
            warn!("{node}: {why}");
        }
    }
}

/// Asks the kernel to tell us about an interrupt and a termination.
///
/// Both of them, because the two ways a vehicle is stopped are a person at a
/// console and a service manager: a loop that answered only one of them would
/// be killed outright by the other, with a log part way through a record.
fn listen_for_stop() {
    // Taken by the signal thread where `main` started one, which from now
    // stops the loop rather than ending the process.
    if crate::runtime::signals::listening() {
        return;
    }
    // Where none was started, as in a program that runs a configuration by
    // another road than `main`, it is started now: a handler could set the
    // flag and not wake the loop, which may be asleep for as long as its
    // devices are quiet. The loop finishes the pass it is making and flushes
    // its logs. Stopping inside a pass would leave a log part way through a
    // record and a heater in a state nothing decided.
    crate::runtime::signals::start(stop);
    crate::runtime::signals::listening();
}

/// Runs the configuration in `path` under `mode` and says what to exit
/// with.
///
/// For `main`, which has one more thing to do than report: a vehicle that
/// could not start must not look as though it is running. Every reason it
/// could not start is logged and said on stderr.
///
/// # Arguments
///
/// * `first`   - tcsload's answer for the configuration on tcspecial's
///               command line.
/// * `mode`    - The run's simulation mode, from its simulator file.
/// * `checked` - That every check for test code has been made.
///
/// # Returns
///
/// The exit status, one of [`crate::runtime::supervisor`]'s: `GOOD` for a
/// vehicle that ran and stopped, `RESTART` for one that stopped for a
/// RESTART, `BAD` for one that could not start, and `FATAL` for one whose
/// failure is final (see [`Failed::final_`]).
pub fn run_or_report(
    first: tcsprotocol::loaded::Loaded,
    mode: Mode,
    checked: Checked,
) -> i32 {
    match run_graph(first, mode, checked) {
        // The restart status where a RESTART asked for one, for the
        // supervisor to start a child on what it pushed.
        Ok(()) => restart::status(),
        Err(Failed { problems, final_ }) => {
            for problem in &problems {
                error!("{problem}");
            }
            // On stderr too, because a vehicle that will not start is read by
            // whoever is standing there and not through RUST_LOG.
            for problem in &problems {
                eprintln!("{problem}");
            }
            if final_ {
                crate::runtime::supervisor::FATAL
            } else {
                crate::runtime::supervisor::BAD
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration with a problem in it does not open anything.
    ///
    /// Every problem, and before any port: the point of checking here is that
    /// a file nobody checked does not get as far as a bus.
    #[test]
    fn a_configuration_with_problems_is_refused_before_it_opens() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("wrong.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type i2c:
      - manufacturer unknown:
          - part unk-3:
              - device: a
                address: \"0x48\"
                path: /dev/i2c-1
                world-out: [nobody.a]
vehicle:
  - type compute:
      - compute: b
        function: mean
        world-out: [b.b]
        world-in: [b]
",
        )
        .expect("the file is written");

        let failed = run_graph(
            crate::runtime::load::command_line(&path, false).expect("read"),
            Mode::All,
            Checked::for_a_test(),
        )
        .expect_err("a configuration with faults");
        assert!(failed.final_, "the command line's, refused before opening");
        let problems = failed.problems;
        assert!(
            problems.len() >= 2,
            "every problem should be given: {problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("linked to itself")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("nobody")),
            "{problems:?}"
        );
    }

    /// The shipped example is a graph, and is checked without complaint.
    #[test]
    fn the_shipped_example_is_a_checked_graph() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let path = root.join("tests/manual/thermostat.ytcs");
        let path = path.to_str().expect("a path");

        let graph = Graph::load(path).expect("it reads");
        assert!(graph.check().is_empty(), "{:?}", graph.check());
    }

    /// A stop is noticed, and is not noticed before it happens, and wakes a
    /// loop that is asleep until a device sends something.
    #[test]
    fn a_stop_is_noticed() {
        assert!(!asked_to_stop(), "nothing has asked yet");
        STOPPING.store(true, Ordering::Relaxed);
        assert!(asked_to_stop());
        STOPPING.store(false, Ordering::Relaxed);

        let nudge = Nudge::new().expect("a wakeup");
        *LOOP.lock().expect("the loop's") = Some(nudge.clone());
        stop_as_signalled();
        // For ever, if the stop did not wake it.
        nudge.wait(None);
        assert!(asked_to_stop());
        *LOOP.lock().expect("the loop's") = None;
        // Left as it was found, this being a flag the whole process shares.
        STOPPING.store(false, Ordering::Relaxed);
    }
}
