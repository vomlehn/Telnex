//! The ground's commands, answered on a thread of their own.
//!
//! The vehicle takes commands on two UDP links, each from the one address the
//! configuration states, and answers them from a thread that is not the thread
//! making the pass. That is the whole reason this is a module and not a branch
//! inside the loop: a command interpreter that took its turn inside a pass
//! would answer at the rate of the slowest group in the configuration, and the
//! one command that matters most -- stop that node -- would be the one waiting
//! on it.
//!
//! # The two links
//!
//! One for the spacecraft and one for commands about nodes, because what the
//! ground needs in a hurry must never be queued behind what it asked for at
//! leisure, and a RESTART waiting behind a node's statistics is a vehicle that
//! cannot be rescued while it is busy. On a space link the two become two
//! virtual channels, which is where the priority between them is really
//! decided; over IP they are two ports.
//!
//! The second link is one socket, at `device_command.dest_base` with nothing
//! added to it. The node id in the message says which node a command is about
//! -- see [`tcsprotocol::NodeId`] -- so the socket need not. A socket per
//! node would spend ports on computations and logs that nothing addresses from
//! the ground.
//!
//! A command about one node read as being about another is one end reading a
//! different configuration, and that is checked for every command without a
//! socket apiece: the ids two ends use are the same ids exactly when their
//! digests agree, and CONNECT is what establishes that.
//!
//! # One thread, waiting on both
//!
//! Both sockets are in one poll set, with the stop descriptor beside them.
//! The thread therefore waits for a command or for the stop and for nothing
//! else: it wakes when there is something to do, and a vehicle whose ground
//! station has gone quiet costs it nothing. A thread per link with a read
//! timeout would be a wakeup every two hundred milliseconds per link to ask a
//! question whose answer is almost always no.
//!
//! # On a software bus
//!
//! A vehicle that answers to cFS has no command sockets: both links are
//! message IDs on the one SBN peer of [`crate::runtime::bus`], and this
//! thread is that peer's one reader. It waits on the bus's socket and the
//! stop, and on the clock for the peer's next announcement or heartbeat, and
//! answers what the bus hands it exactly as it answers a datagram, the
//! answer published under the command's answer message ID. What differs is
//! only how a command arrives and where its answer goes: see
//! `Serving::serve`, which both transports end in.
//!
//! # What it does not do on this thread
//!
//! A node's work. Disabling a node is a store and a poke -- see
//! [`crate::runtime::node_state`] -- which is why it can be answered here and
//! at once, and that is the point: a disable must not wait for the operation
//! the node is in the middle of. Work that has to happen between stages of a
//! pass belongs to the pass, and the answer goes out when the work is done.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tcsos::net::{SocketAddr, UdpSocket};
use tcsos::thread::JoinHandle;
use tcsos::time::{Duration, Instant};

use log::{error, trace, warn};
use tcsos::wait::{Ready, Waitable, Wakeup, Watch};

use tcsprotocol::config_digest::{ConfigDigest, ConfigVersion};
use tcsprotocol::status::ErrorNumber;
use tcsprotocol::status_version::StatusVersion;
use tcsprotocol::{
    answer_to, came_from, sequence_is_before, AnswerPacker, ArmKey, CIConfig,
    Command, CommandLink, CommandStatus, ConnectTelemetry, HostPort,
    NodeTelemetry, PingTelemetry, QueryNodeSampleTelemetry, QueryNodeTelemetry,
    Reason, SetNodeTelemetry, TcsError, TcsResult, Telemetry,
};
use tcsprotocol::{QueryStatusVersionTelemetry, QueryVersionTelemetry};

use crate::beacon_send::BeaconSend;
use crate::runtime::bus::{Arrival, Bus, BusReader, Publisher, Took};
use crate::runtime::held::Held;
use crate::runtime::matched::Matched;
use crate::runtime::node_state::NodeStates;
use crate::runtime::system::{Work, Workbench};
use crate::telemetry_log::TelemetryLog;

/// The most a command datagram may be.
///
/// A whole datagram, and not the longest command,
/// `tcsprotocol::COMMAND_BYTES`: a datagram longer than any command is then
/// read whole and refused for what it is, rather than cut to a command's length
/// and read as one.
const COMMAND_BYTES: usize = 65535;

/// Says what this vehicle calls each of the two links.
///
/// [`CommandLink::spelling`] says "device command", after the link's name in
/// the protocol and the configuration. A graph has no devices to command: the
/// link carries commands about nodes, so a message from this vehicle says so.
/// The wire is unaffected -- this is the word in a log line somebody reads.
///
/// # Arguments
///
/// * `which` - The link.
///
/// # Returns
///
/// Its name, for a log line.
fn spelling(which: CommandLink) -> &'static str {
    match which {
        CommandLink::Spacecraft => "spacecraft command",
        CommandLink::Device => "node command",
    }
}

/// One of the two links, bound, with where its commands must come from.
struct Link {
    socket: UdpSocket,
    /// Which of the two this is: what decides whether a command that arrived
    /// here belongs here.
    which: CommandLink,
    /// The one address commands on it are taken from.
    ///
    /// A command is a command to restart a vehicle or stop a node; taking one
    /// from whoever sent it would be taking the ground's word from a stranger.
    from: HostPort,
    /// Where every packet on the link is a CCSDS Space Packet -- the gateway
    /// is Yamcs -- the APID commands must carry and what frames the answers;
    /// `None` where packets carry no header.
    framing: Option<LinkFraming>,
}

/// How a command link's packets are framed under Yamcs: see
/// [`tcsprotocol::ccsds`].
struct LinkFraming {
    /// The APID every command must carry as a telecommand: `tcs_cmd.apid`.
    apid: u16,
    /// What frames the answers, as telemetry under the same APID, with the
    /// link's own sequence count.
    answers: tcsprotocol::ccsds::Sender,
}

impl LinkFraming {
    /// The framing of a link whose commands and answers carry `apid`.
    ///
    /// # Arguments
    ///
    /// * `apid` - `tcs_cmd.apid`.
    ///
    /// # Returns
    ///
    /// The framing, its answers counted from nought.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` for an APID past eleven bits.
    fn of(apid: u16) -> TcsResult<LinkFraming> {
        let answers = tcsprotocol::ccsds::Sender::new(
            tcsprotocol::ccsds::PacketType::Telemetry,
            apid,
        )
        .map_err(|fault| TcsError::Config(format!("tcs_cmd.apid: {fault}")))?;
        Ok(LinkFraming { apid, answers })
    }
}

/// What this vehicle answers a CONNECT with, and what it may restart onto.
///
/// Settled when the process starts, not read when a command arrives: the
/// digest is of the file this process read, and a file edited since would
/// otherwise have the answers claiming a configuration nothing is serving.
/// The beacons carry the same two facts, from the same place.
#[derive(Debug, Clone)]
pub struct Flying {
    /// The version of this build.
    pub version: ConfigVersion,
    /// The digest of the configuration file this process read.
    pub digest: ConfigDigest,
    /// The configurations a RESTART_ARM and a RESTART may name.
    pub held: Held,
}

/// The command interpreter: two links, one thread.
///
/// Held by whatever started the vehicle, and stopped when that goes: dropping
/// this tells the thread to stop and waits for it, so the sockets are closed
/// by the time the process is.
pub struct Commands {
    /// Where the two links were bound, as the sockets report it: not what the
    /// configuration asked for, because a configuration may ask for port 0 and
    /// then the socket is the only statement of which port that is.
    spacecraft_at: SocketAddr,
    nodes_at: SocketAddr,
    /// The thread, until it is joined.
    thread: Option<JoinHandle<()>>,
    /// Down, and then a byte: what tells the thread to stop. The flag alone
    /// would not be noticed until the next command arrived, which on a quiet
    /// link is never.
    stopping: Arc<AtomicBool>,
    wakeup: Arc<Wakeup>,
    /// How many datagrams the links have not taken: see
    /// [`Commands::malformed`].
    malformed: Arc<AtomicU64>,
}

impl Commands {
    /// Binds both links and starts answering, on a thread of its own.
    ///
    /// A link that will not bind stops the start and says which it was: a
    /// vehicle that came up with no command link is a vehicle nobody can stop,
    /// and finding that out in flight is finding it out too late.
    ///
    /// # Arguments
    ///
    /// * `ci`      - The `tcspecial` section: where the links are bound,
    ///               where their commands must come from, how long an arm
    ///               lasts and the state file.
    /// * `states`  - Every node's state, which commands read and change.
    /// * `bench`   - How work a command causes is handed to the pass.
    /// * `flying`  - What this vehicle answers a CONNECT with, and what a
    ///               RESTART may name.
    /// * `beacon`  - The beacon sender, which a CONNECT slows and a RESTART
    ///               speeds up; `None` where no beacons are sent.
    /// * `log`     - Where every answer is recorded.
    /// * `matched` - Whether the ground has matched this start, which a
    ///               CONNECT carrying this configuration's checksum sets and
    ///               a RESTART taken clears.
    /// * `restart` - What an armed RESTART calls once it has been answered.
    /// * `bus`     - The software bus and its reader, for a configuration
    ///               that answers over one: its commands arrive there, and
    ///               nothing is bound here.
    ///
    /// # Returns
    ///
    /// The running interpreter, which stops its thread when dropped.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` for a link that will not bind; an I/O error where
    /// a bound socket's address or the stop descriptor cannot be had.
    //
    // Nine, each a different thing the interpreter is handed by whatever
    // started the vehicle and none of them belonging with another: a
    // structure holding them would only be these arguments again, named a
    // second time.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        ci: &CIConfig,
        states: Arc<NodeStates>,
        bench: Workbench,
        flying: Flying,
        beacon: Option<BeaconSend>,
        log: TelemetryLog,
        matched: Matched,
        restart: fn(),
        bus: Option<(Bus, BusReader)>,
    ) -> TcsResult<Commands> {
        let stopping = Arc::new(AtomicBool::new(false));
        let wakeup = Arc::new(Wakeup::new()?);
        let serving = |malformed: Arc<AtomicU64>| Serving {
            states,
            bench,
            flying,
            beacon,
            log,
            matched,
            stopping: stopping.clone(),
            wakeup: wakeup.clone(),
            malformed,
            answer: AnswerPacker::new(),
            armed: None,
            arm_valid: ci.restart_arm_valid,
            restart,
            restarting: false,
            newest: None,
            state_file: std::path::PathBuf::from(&ci.state_file),
        };

        let Some(ci) = ci.sockets() else {
            // On the bus: one socket, the bus's, which both links are
            // carried over and which this thread is the one reader of.
            let Some((bus, reader)) = bus else {
                return Err(TcsError::Config(
                    "this configuration answers over a software bus, and no \
                     bus was opened for it"
                        .to_string(),
                ));
            };
            let at = bus.local_addr()?;
            let malformed = bus.malformed();
            let serving = serving(malformed.clone());
            let answers = bus.publisher();
            let thread = crate::runtime::thread::spawn_or_end(
                tcsprotocol::ThreadRole::Commands,
                tcsprotocol::NO_NODE,
                "commands",
                move || serving.run_on_bus(reader, answers),
            );
            return Ok(Commands {
                spacecraft_at: at,
                nodes_at: at,
                thread: Some(thread),
                stopping,
                wakeup,
                malformed,
            });
        };

        // Under Yamcs, each link with a sequence count of its own for its
        // answers.
        let framing = || {
            ci.framing
                .map(|framing| LinkFraming::of(framing.cmd_apid))
                .transpose()
        };
        let spacecraft = Link {
            socket: bound(
                "the spacecraft command link",
                // Its own two fields rather than a HostPort, which is how
                // the configuration states it: `tcs_cmd.recv` becomes the
                // address and the port beside each other.
                &HostPort {
                    address: ci.address.clone(),
                    port: ci.port,
                },
            )?,
            which: CommandLink::Spacecraft,
            from: ci.moc_cmd_send.clone(),
            framing: framing()?,
        };
        let nodes = Link {
            socket: bound(
                "the node command link",
                &ci.device_command_dest_base,
            )?,
            which: CommandLink::Device,
            from: ci.device_command_source_base.clone(),
            framing: framing()?,
        };

        let spacecraft_at = spacecraft.socket.local_addr()?;
        let nodes_at = nodes.socket.local_addr()?;

        let malformed = Arc::new(AtomicU64::new(0));
        let serving = serving(malformed.clone());
        // Made here rather than in the thread: see
        // [`crate::runtime::thread::spawn`].
        let buffer = vec![0u8; COMMAND_BYTES];
        let thread = crate::runtime::thread::spawn_or_end(
            tcsprotocol::ThreadRole::Commands,
            tcsprotocol::NO_NODE,
            "commands",
            move || serving.run(spacecraft, nodes, buffer),
        );

        Ok(Commands {
            spacecraft_at,
            nodes_at,
            thread: Some(thread),
            stopping,
            wakeup,
            malformed,
        })
    }

    /// Says how many datagrams the two links have not taken, since they
    /// were bound: from an address the configuration does not say the
    /// ground sends from, of an opcode no command has, or of a length that
    /// is not exactly its opcode's layout's. None of them was answered or
    /// acted on, and each was logged.
    ///
    /// # Returns
    ///
    /// The count.
    pub fn malformed(&self) -> u64 {
        self.malformed.load(Ordering::Relaxed)
    }

    /// Where spacecraft commands are taken, as the socket was bound.
    pub fn spacecraft_address(&self) -> SocketAddr {
        self.spacecraft_at
    }

    /// Where commands about nodes are taken, as the socket was bound.
    pub fn node_address(&self) -> SocketAddr {
        self.nodes_at
    }

    /// Stops answering, and waits for the thread to finish what it is doing.
    ///
    /// The flag down and then a byte, which is the order that matters: a
    /// thread woken before the flag was down would look up, find itself still
    /// serving and wait again.
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.wakeup.poke();
        if let Some(thread) = self.thread.take() {
            // A failed join is a thread that panicked, which it has already
            // reported. Nothing here can do anything about it, and a vehicle
            // shutting down must not fail to shut down over it.
            let _ = thread.join();
        }
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Drops every command already queued on a link, unread, without waiting.
///
/// Each is read into one byte on the stack, which takes the whole datagram
/// off the queue and throws away the rest of it, so that dropping allocates
/// nothing and needs none of the thread's room. The count is logged once,
/// for the record of what the match threw away.
///
/// # Arguments
///
/// * `socket` - The link's socket.
/// * `which`  - Which link it is, for the log.
fn drop_queued(socket: &UdpSocket, which: CommandLink) {
    if let Err(e) = socket.set_nonblocking(true) {
        error!("{}: cannot be emptied: {e}", spelling(which));
        return;
    }
    let mut dropped = 0u32;
    let mut byte = [0u8; 1];
    loop {
        match socket.recv_from(&mut byte) {
            Ok(_) => dropped = dropped.saturating_add(1),
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            // WouldBlock is the queue empty; anything else is a socket that
            // has nothing more to give, and the next poll will say why.
            Err(_) => break,
        }
    }
    if let Err(e) = socket.set_nonblocking(false) {
        error!("{}: cannot wait on it again: {e}", spelling(which));
    }
    if dropped > 0 {
        // Allocates, where the log formats the line: once a start, at the
        // match, and worth it for the record of what was thrown away.
        warn!(
            "{}: {dropped} command(s) queued before the match dropped unread",
            spelling(which)
        );
    }
}

/// Binds one link, saying which it was if it will not bind.
///
/// # Arguments
///
/// * `which` - The link's name, for the message.
/// * `at`    - Where to bind it.
///
/// # Returns
///
/// The bound socket.
///
/// # Errors
///
/// `TcsError::Config`, naming the link and the address, where it will not
/// bind.
fn bound(which: &str, at: &HostPort) -> TcsResult<UdpSocket> {
    UdpSocket::bind(at.to_string()).map_err(|e| {
        TcsError::Config(format!(
            "{which} cannot be bound at {at}: {e} -- a vehicle with no command \
             link is a vehicle nobody can stop"
        ))
    })
}

/// What the thread holds while it serves.
struct Serving {
    states: Arc<NodeStates>,
    /// How the work a command causes is handed to the pass: opening a device
    /// takes time and can fail, and neither belongs on this thread.
    bench: Workbench,
    flying: Flying,
    /// The beacon sender, so that a CONNECT or a RESTART retimes the one
    /// that is running.
    /// `None` for a configuration that sends no beacons.
    beacon: Option<BeaconSend>,
    /// Where every answer is recorded, which is the log the beacons use: one
    /// log holds everything that went to the ground.
    log: TelemetryLog,
    /// Whether the ground has matched this start. Until it has, every
    /// command but the three [`tcsprotocol::CommandType::taken_unmatched`]
    /// names is answered `Unmatched` and not acted on.
    matched: Matched,
    stopping: Arc<AtomicBool>,
    wakeup: Arc<Wakeup>,
    /// How many datagrams have not been taken, which [`Commands::malformed`]
    /// reads.
    malformed: Arc<AtomicU64>,
    /// What an answer is packed into before it is sent: made with the
    /// thread and reused, so that answering allocates nothing of its own.
    answer: AnswerPacker,
    /// The key and the target of the last RESTART_ARM and when it was
    /// taken, until a RESTART uses it.
    armed: Option<(ArmKey, ConfigDigest, Instant)>,
    /// How long an arm licenses a RESTART for: the configuration's
    /// `restart_arm_valid`.
    arm_valid: Duration,
    /// What an armed RESTART calls, once it has been answered: asks the
    /// vehicle to stop and run itself again. See [`crate::runtime::restart`].
    restart: fn(),
    /// The configuration's `state_file`, in which an armed RESTART says the
    /// next start is commanded before it is answered: see
    /// [`crate::state::commanded_restart`]. Empty where the configuration
    /// gave none, as a test's does, and then nothing is written.
    state_file: std::path::PathBuf,
    /// Whether the command just answered was an armed RESTART, so that the
    /// restart is asked for once its answer has gone.
    restarting: bool,
    /// The newest command sequence this start has taken, on either link, or
    /// none before the first. A command older than it is answered `Stale`
    /// and not acted on: see [`tcsprotocol::CommandType::always_taken`].
    ///
    /// Not kept across a restart, because it need not be: the link
    /// delivers in order, so a command sent before a RESTART arrives before
    /// it, and a ground station sends nothing but CONNECT, RESTART_ARM and
    /// RESTART after a RESTART until it hears the start that came back.
    newest: Option<u32>,
}

impl Serving {
    /// Waits for a command on either link, answers it, and waits again,
    /// until told to stop or the wait itself fails.
    ///
    /// # Arguments
    ///
    /// * `spacecraft` - The spacecraft command link.
    /// * `nodes`      - The link commands about nodes arrive on.
    /// * `buffer`     - Room for a datagram, [`COMMAND_BYTES`] long.
    fn run(mut self, spacecraft: Link, nodes: Link, mut buffer: Vec<u8>) {
        let mut links = [spacecraft, nodes];

        while !self.stopping.load(Ordering::SeqCst) {
            // Every source here is owned by something that outlives the
            // wait -- the two sockets by `links`, the wakeup by the Arc this
            // holds.
            //
            // On the stack, the two links and the wakeup: waiting allocates
            // nothing.
            let mut set: [Watch; 3] = [
                Watch::new(links[0].socket.source(), Ready::READ),
                Watch::new(links[1].socket.source(), Ready::READ),
                Watch::new(self.wakeup.source(), Ready::READ),
            ];

            // No timeout: the stop is in the set, so there is nothing to wake
            // up for that is not in it. A signal interrupting the wait is not
            // an error -- it is what arrives when a child of this process
            // exits -- so it waits again.
            match tcsos::wait::wait(&mut set, None) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                    continue
                }
                Err(e) => {
                    error!("the command links cannot be waited on: {e}");
                    return;
                }
            }

            if self.stopping.load(Ordering::SeqCst) {
                return;
            }

            // By index, because taking a command counts its answer on the
            // link it arrived on.
            for (which, watched) in set.iter().take(links.len()).enumerate() {
                let ready = watched.got.read;
                let (first, second) = links.split_at_mut(1);
                let (link, other) = match which {
                    0 => (&mut first[0], &second[0]),
                    _ => (&mut second[0], &first[0]),
                };
                if ready && self.take_one(link, other, &mut buffer) {
                    // A CONNECT has just matched this start, and the node
                    // link was emptied before its answer went. Then the poll
                    // again, rather than the rest of this one's answers: the
                    // node link it said was readable may be empty now.
                    break;
                }
            }
        }
    }

    /// Waits for what arrives on the bus, and for the peer's next
    /// announcement, heartbeat or disconnect to come due, and does each,
    /// until told to stop or the wait itself fails.
    ///
    /// # Arguments
    ///
    /// * `reader`  - The bus's one reader.
    /// * `answers` - What answers are published with.
    fn run_on_bus(mut self, mut reader: BusReader, mut answers: Publisher) {
        while !self.stopping.load(Ordering::SeqCst) {
            let now = Instant::now();
            reader.tick(now);
            // Rounded up, so that a wait does not end just short of what it
            // waits for and spin until it comes.
            let until = reader.until_due(now);
            let timeout =
                i32::try_from(until.as_millis() + 1).unwrap_or(i32::MAX);

            // The bus's socket is owned by the reader and the wakeup by the
            // Arc this holds, both of which outlive the wait.
            //
            // On the stack, as the UDP links' set is: waiting allocates
            // nothing.
            let mut set: [Watch; 2] = [
                Watch::new(reader.source(), Ready::READ),
                Watch::new(self.wakeup.source(), Ready::READ),
            ];
            match tcsos::wait::wait_ms(&mut set, timeout) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                    continue
                }
                Err(e) => {
                    error!("the software bus cannot be waited on: {e}");
                    return;
                }
            }
            if self.stopping.load(Ordering::SeqCst) {
                return;
            }
            if !set[0].got.read {
                continue;
            }
            if let Took::Command(arrival) = reader.take(Instant::now()) {
                // A CONNECT that matches empties what was queued before it,
                // in take_from_bus, before its answer is published.
                let _ = self.take_from_bus(&mut reader, &arrival, &mut answers);
            }
        }
    }

    /// Answers a command the bus has taken, publishing the answer under its
    /// answer message ID.
    ///
    /// One that is not a command, or whose function code is not its
    /// command's code, is not answered and not acted on, and is logged and
    /// counted as malformed, as a datagram on the UDP links is. One about a
    /// node published under another node's message ID is answered
    /// `InvalidCommand`, as a command on the wrong UDP link is: one end is
    /// not reading the configuration the other is. A CONNECT that matches
    /// this start empties the bus before its answer is published.
    ///
    /// # Arguments
    ///
    /// * `reader`  - The bus's reader, which holds the command's data.
    /// * `arrival` - The command, as it arrived.
    /// * `answers` - What answers are published with.
    ///
    /// # Returns
    ///
    /// Whether the command was a CONNECT that matched this start, which it
    /// had not been before.
    fn take_from_bus(
        &mut self,
        reader: &mut BusReader,
        arrival: &Arrival,
        answers: &mut Publisher,
    ) -> bool {
        let data = reader.data(arrival);
        let command = match Command::read(data) {
            Ok(command) => command,
            Err(why) => {
                let count = self.malformed.fetch_add(1, Ordering::Relaxed) + 1;
                error!(
                    "{}: {} bytes from the software bus that are not a \
                     command ({why}) -- not answered, not acted on, and \
                     counted as malformed ({count})",
                    spelling(arrival.link),
                    data.len()
                );
                return false;
            }
        };
        let code = command.cmd_type().to_u8();
        if arrival.function_code != code {
            let count = self.malformed.fetch_add(1, Ordering::Relaxed) + 1;
            error!(
                "{}: a {:?} whose cFS function code is {:#04x}, and over the \
                 bus a command's function code is its code, {code:#04x} -- \
                 not answered, not acted on, and counted as malformed \
                 ({count})",
                spelling(arrival.link),
                command.cmd_type(),
                arrival.function_code
            );
            return false;
        }
        trace!("{} on the bus: {command:?}", spelling(arrival.link));
        let msgid = reader.answer_msgid(arrival);
        let publish = |answers: &mut Publisher, data: &[u8]| {
            if let Err(why) = answers.publish(msgid, data) {
                error!("an answer cannot be published as {msgid:#06x}: {why}");
            }
        };

        // A node command under another node's message ID.
        if let (Some(id), Some(named)) = (arrival.node, command.node_id()) {
            if named.0 as usize != id {
                error!(
                    "{:?} about node {} was published under the message ID of \
                     node {id}: the two ends are not reading the same \
                     configuration",
                    command.cmd_type(),
                    named.0
                );
                let answer = answer_to(&command, CommandStatus::InvalidCommand);
                let data = self.answer.pack(&answer);
                self.log.record(data);
                publish(answers, data);
                return false;
            }
        }
        let (answer, matched_now) = self.serve(arrival.link, &command);
        if matched_now {
            // Before the answer, so that a command the ground sends on
            // hearing it is not among what is emptied.
            self.drop_queued_on_bus(reader, answers);
        }
        self.send_answer(&answer, |data| publish(answers, data));
        matched_now
    }

    /// Takes everything already queued on the bus when a CONNECT has
    /// matched this start, before its answer is published, dropping the
    /// node commands among it unread.
    ///
    /// Everything queued was sent before the ground knew it was matched, and
    /// it sends nothing but the three fixed commands until it is, as over
    /// the UDP links; on the bus the two links share one socket, so what is
    /// not a node command is still taken, and answered ahead of the
    /// CONNECT. A node command the ground sends on hearing the CONNECT's
    /// answer comes after the emptying, and is taken.
    ///
    /// # Arguments
    ///
    /// * `reader`  - The bus's reader.
    /// * `answers` - What answers are published with.
    fn drop_queued_on_bus(
        &mut self,
        reader: &mut BusReader,
        answers: &mut Publisher,
    ) {
        let mut dropped = 0u32;
        loop {
            match reader.take(Instant::now()) {
                Took::Empty => break,
                Took::Done => {}
                Took::Command(arrival)
                    if arrival.link == CommandLink::Device =>
                {
                    dropped = dropped.saturating_add(1)
                }
                Took::Command(arrival) => {
                    let _ = self.take_from_bus(reader, &arrival, answers);
                }
            }
        }
        if dropped > 0 {
            // Allocates, where the log formats the line: once a start, at the
            // match, as on the UDP links.
            warn!(
                "node commands: {dropped} queued on the bus before the match \
                 dropped unread"
            );
        }
    }

    /// Takes one datagram from this link and answers it.
    ///
    /// A datagram from anywhere but the link's one address, or one that is
    /// not a command -- of an opcode no command has, or of a length that is
    /// not exactly its opcode's layout's -- is not answered and not acted
    /// on, and is logged and counted as malformed. So, on a link whose
    /// packets are CCSDS Space Packets, is one whose header is not a
    /// telecommand under the link's APID; the header is taken off one that
    /// is, and put on its answer. An armed RESTART is carried out once its
    /// answer has gone.
    ///
    /// A CONNECT that matches this start empties the node link before its
    /// answer goes: everything queued there was sent before the ground knew
    /// it was matched -- it sends nothing but the three commands until it
    /// is -- so none of it is read, while a node command sent on hearing
    /// the answer arrives after the emptying and is taken.
    ///
    /// # Arguments
    ///
    /// * `link`   - The link the poll said is readable.
    /// * `other`  - The other link, which is the node link when `link` is
    ///              the spacecraft one.
    /// * `buffer` - Room for the datagram, as long as the longest one, and
    ///              where a framed answer is made once the command is
    ///              read.
    ///
    /// # Returns
    ///
    /// Whether the command was a CONNECT that matched this start, which it
    /// had not been before.
    fn take_one(
        &mut self,
        link: &mut Link,
        other: &Link,
        buffer: &mut [u8],
    ) -> bool {
        let (size, from) = match link.socket.recv_from(buffer) {
            Ok(got) => got,
            // Nothing there after all, which a poll can say: another reader
            // does not exist here, but a spurious readiness is cheaper to
            // tolerate than to rule out.
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                return false
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {
                return false
            }
            Err(e) => {
                error!("{}: cannot be read: {e}", spelling(link.which));
                return false;
            }
        };
        // Only from where the configuration says the ground commands from, and
        // nothing is sent back to anywhere else: an answer would tell whoever
        // sent it that something is listening here.
        if !came_from(&link.from, &from) {
            let count = self.malformed.fetch_add(1, Ordering::Relaxed) + 1;
            warn!(
                "a {} came from {from} and not from {}, which is where the \
                 configuration says the ground sends it from -- not \
                 answered, not acted on, and counted as malformed ({count})",
                spelling(link.which),
                link.from
            );
            return false;
        }

        // Read without allocating, a SET_NODE's attribute and value
        // included: they are read into room the command holds. A packet that
        // is not one of the link's is refused here, so nothing it says is
        // acted on and it does not count as the MOC being heard.
        //
        // Under Yamcs the command is what is under a header that must be a
        // telecommand under the link's APID, and one that is not is refused
        // as a datagram that is not a command is: the header is all that
        // says it is the ground's.
        let start = match &link.framing {
            None => 0,
            Some(framing) => match tcsprotocol::ccsds::read_header(
                &buffer[..size],
                tcsprotocol::ccsds::PacketType::Telecommand,
                framing.apid,
            ) {
                Ok(_) => tcsprotocol::ccsds::HEADER_BYTES,
                Err(fault) => {
                    let count =
                        self.malformed.fetch_add(1, Ordering::Relaxed) + 1;
                    error!(
                        "{}: {size} bytes from {from} that are not a CCSDS \
                         telecommand under APID {:#x} ({fault}) -- not \
                         answered, not acted on, and counted as malformed \
                         ({count})",
                        spelling(link.which),
                        framing.apid
                    );
                    return false;
                }
            },
        };
        let command = match Command::read(&buffer[start..size]) {
            Ok(command) => command,
            // Not a command. Nothing to answer and nobody to answer it to: the
            // sender is whatever sent this.
            Err(why) => {
                let count = self.malformed.fetch_add(1, Ordering::Relaxed) + 1;
                error!(
                    "{}: {size} bytes from {from} that are not a command \
                     ({why}) -- not answered, not acted on, and counted as \
                     malformed ({count})",
                    spelling(link.which)
                );
                return false;
            }
        };

        trace!("{}: {command:?}", spelling(link.which));
        // Back to the address it came from, because a datagram's sender is
        // the only statement of where the ground is, and a configuration
        // that stated it as well would be a second answer that can disagree.
        //
        // Under Yamcs as telemetry under the link's APID, made in `buffer`,
        // which the command has been read out of: answering allocates
        // nothing.
        let which = link.which;
        let socket = &link.socket;
        let framing = &mut link.framing;
        let nodes = match which {
            CommandLink::Device => &link.socket,
            CommandLink::Spacecraft => &other.socket,
        };
        let (answer, matched_now) = self.serve(which, &command);
        if matched_now {
            drop_queued(nodes, CommandLink::Device);
        }
        self.send_answer(&answer, |data| match framing {
            None => {
                let _ = socket.send_to(data, from);
            }
            Some(framing) => match framing.answers.frame(buffer, data) {
                Ok(packet) => {
                    let _ = socket.send_to(packet, from);
                }
                Err(fault) => {
                    error!("{}: an answer not sent: {fault}", spelling(which))
                }
            },
        });
        matched_now
    }

    /// Answers a command that has been taken, saying whether it was a
    /// CONNECT that has just matched this start.
    ///
    /// What either transport does once it has a command: the UDP links and
    /// the software bus differ in how a command arrives and where its answer
    /// goes, and in nothing about what it is answered. The answer is not
    /// sent here: on a match the caller first empties what was queued before
    /// it, and then sends it with [`Serving::send_answer`].
    ///
    /// # Arguments
    ///
    /// * `which`   - The link the command arrived on.
    /// * `command` - The command.
    ///
    /// # Returns
    ///
    /// The answer, and whether the command was a CONNECT that matched this
    /// start, which it had not been before.
    fn serve(
        &mut self,
        which: CommandLink,
        command: &Command,
    ) -> (Telemetry, bool) {
        let was_matched = self.matched.is_matched();
        let answer = self.answer(which, command);
        (answer, !was_matched && self.matched.is_matched())
    }

    /// Records an answer, hands it to `send`, and carries out an armed
    /// RESTART once it has gone.
    ///
    /// # Arguments
    ///
    /// * `answer` - The answer [`Serving::serve`] gave.
    /// * `send`   - What sends the packed answer.
    fn send_answer(&mut self, answer: &Telemetry, send: impl FnOnce(&[u8])) {
        // Into the thread's own packer, which keeps its buffer.
        let data = self.answer.pack(answer);
        // Recorded before it is sent, as a beacon is, so that an answer the
        // send fails on is still known to have been produced.
        self.log.record(data);
        send(data);

        // After the answer has gone, so that the ground hears the RESTART was
        // taken before the links close under it.
        if self.restarting {
            self.restarting = false;
            // Initiated now: the beacons carry the restart flag, which the
            // RESTART set as it was taken, fast from here, starting with one
            // at once, until the process ends.
            if let Some(beacon) = self.beacon.as_ref() {
                beacon.restart_initiated();
            }
            (self.restart)();
        }
    }

    /// Acts on a command and says what this vehicle answers it with.
    ///
    /// A match over every kind rather than a rule with an exception, so that a
    /// command added later is answered deliberately -- by someone who had to
    /// decide -- rather than by whichever side of a default it fell on.
    ///
    /// A command on the wrong link, one sent before the ground has matched
    /// this start, or one older than one already taken is refused before
    /// anything in it is acted on.
    ///
    /// # Arguments
    ///
    /// * `arrived` - The link the command arrived on.
    /// * `command` - The command.
    ///
    /// # Returns
    ///
    /// The answer.
    fn answer(&mut self, arrived: CommandLink, command: &Command) -> Telemetry {
        let sequence = command.sequence();

        // On the wrong link. Refused rather than served: it reached the
        // vehicle, so something can be said about it, and what has gone wrong
        // is that one end is not reading the configuration the other is.
        // Serving it would hide that in the one place the split is supposed to
        // be reliable.
        if !command.cmd_type().may_arrive_on(arrived) {
            error!(
                "{:?} arrived on the {} link and belongs on the {} one: the \
                 two ends are not reading the same configuration",
                command.cmd_type(),
                spelling(arrived),
                spelling(command.link())
            );
            return answer_to(command, CommandStatus::InvalidCommand);
        }

        // Before the ground has matched this start, or once a RESTART has
        // been taken: the command may have been made with another
        // configuration, whose node ids and attributes mean something else
        // here. Answered, so that a station that does not watch the beacons
        // learns why nothing happened rather than sending it again, and not
        // acted on. Before the sequence is looked at, because nothing in it
        // is taken.
        if !command.cmd_type().taken_unmatched() && !self.matched.is_matched() {
            warn!(
                "{:?} {sequence} came before a CONNECT carrying this \
                 configuration's checksum, {}: answered Unmatched, and \
                 nothing in it acted on",
                command.cmd_type(),
                self.flying.digest
            );
            return answer_to(command, CommandStatus::Unmatched);
        }

        // Older than one already taken: overtaken on the link by a later
        // command, which is what the ground meant last, or sent by a station
        // whose count has gone back. Answered, so that the station hears why
        // nothing happened, and not acted on.
        let always = command.cmd_type().always_taken();
        match self.newest {
            Some(newest) if !always && sequence_is_before(sequence, newest) => {
                warn!(
                    "{:?} {sequence} is older than {newest}, which this \
                     start has already taken: answered Stale, and nothing \
                     in it acted on",
                    command.cmd_type()
                );
                return answer_to(command, CommandStatus::Stale);
            }
            Some(newest) if !sequence_is_before(newest, sequence) => {}
            _ => self.newest = Some(sequence),
        }

        match command {
            Command::Ping(_) => Telemetry::Ping(PingTelemetry::new(
                sequence,
                CommandStatus::Success,
            )),

            // What this vehicle is flying, which is what licenses every
            // command that carries a node id: a ground station whose digest
            // does not match does not send them.
            // And the newest command taken, which is where a station whose
            // count has gone back starts it again.
            // Where the CONNECT carries the running configuration's
            // checksum the ground has matched this start: the restart flag
            // clears, the beacons go back to their interval and the downlink
            // and the other commands open. One carrying another checksum is
            // answered the same and changes nothing else. After a RESTART
            // is taken every CONNECT is refused Unmatched, below.
            Command::Connect(cmd) => {
                let answer = ConnectTelemetry::new(
                    sequence,
                    self.flying.version,
                    self.flying.digest,
                    self.newest.unwrap_or(sequence),
                );
                // A start that has taken a RESTART is going, and a station
                // that took this answer for a match would be matched with
                // it. Refused, so that no station counts it, and still
                // saying what is flying. The station hears of the start
                // that comes back from its beacons.
                if self.matched.is_ending() {
                    warn!(
                        "a CONNECT came after a RESTART was taken: answered \
                         Unmatched, since this start is ending, and nothing \
                         else changed"
                    );
                    return Telemetry::Connect(
                        answer.refused(CommandStatus::Unmatched),
                    );
                }
                if cmd.digest == self.flying.digest {
                    // Newly matched: the running configuration is the
                    // confirmed one, and its trials go back to nought, so
                    // that the next start loads it and never gives it up
                    // for having been started. Once a start, at its match:
                    // a CONNECT repeated changes nothing aboard.
                    if self.matched.connected() {
                        self.say_confirmed();
                    }
                    if let Some(beacon) = self.beacon.as_ref() {
                        beacon.connected();
                    }
                } else {
                    warn!(
                        "a CONNECT carried configuration {}, and this start \
                         runs {}: answered, and nothing else changed",
                        cmd.digest, self.flying.digest
                    );
                }
                Telemetry::Connect(answer)
            }

            // What the vehicle is and how its status is laid out: read
            // whatever either end runs, matched or not, and after a RESTART
            // is taken too, since asking changes nothing aboard.
            Command::QueryVersion(_) => {
                Telemetry::QueryVersion(QueryVersionTelemetry::new(
                    sequence,
                    CommandStatus::Success,
                    self.flying.version,
                ))
            }
            Command::QueryStatusVersion(_) => {
                Telemetry::QueryStatusVersion(QueryStatusVersionTelemetry::new(
                    sequence,
                    CommandStatus::Success,
                    StatusVersion::CURRENT as u16,
                ))
            }

            Command::StartNode(cmd) => {
                let status = self.set_state(cmd.node, true);
                Telemetry::StartNode(NodeTelemetry::started(
                    sequence, status, cmd.node,
                ))
            }
            Command::StopNode(cmd) => {
                let status = self.set_state(cmd.node, false);
                Telemetry::StopNode(NodeTelemetry::stopped(
                    sequence, status, cmd.node,
                ))
            }

            Command::SetNode(cmd) => {
                let (status, reason) =
                    self.set_attribute(cmd.node, cmd.attribute, cmd.value);
                Telemetry::SetNode(
                    SetNodeTelemetry::new(sequence, status, cmd.node)
                        .because(reason),
                )
            }

            // The two queries are answered on this thread and hand nothing
            // over. What they ask for is the node's own -- atomics it writes
            // as it moves data, and a sample behind a lock this takes only if
            // it is free -- so neither waits for a pass, and a query cannot
            // be what stalls the loop.
            Command::QueryNode(cmd) => match self.states.at(cmd.node) {
                Some(state) => Telemetry::QueryNode(
                    QueryNodeTelemetry::new(
                        sequence,
                        CommandStatus::Success,
                        cmd.node,
                        state.is_enabled(),
                        state.counts(),
                    )
                    .with_thread(
                        if state.is_threadless() {
                            ErrorNumber::NoThread
                        } else {
                            ErrorNumber::NoError
                        },
                    ),
                ),
                None => {
                    self.no_such_node(cmd.node);
                    Telemetry::QueryNode(QueryNodeTelemetry::refused(
                        sequence,
                        CommandStatus::NotFound,
                        cmd.node,
                    ))
                }
            },

            Command::QueryNodeSample(cmd) => match self.states.at(cmd.node) {
                Some(state) => {
                    let samples = state.samples();
                    Telemetry::QueryNodeSample(QueryNodeSampleTelemetry::new(
                        sequence,
                        CommandStatus::Success,
                        cmd.node,
                        samples.taken,
                        samples.given,
                    ))
                }
                None => {
                    self.no_such_node(cmd.node);
                    Telemetry::QueryNodeSample(QueryNodeSampleTelemetry::new(
                        sequence,
                        CommandStatus::NotFound,
                        cmd.node,
                        tcsprotocol::DHSample::new(),
                        tcsprotocol::DHSample::new(),
                    ))
                }
            },

            // The process's memory and each thread's stack, measured now,
            // into the answer itself, so that nothing is allocated: see
            // `runtime::memory` and `runtime::thread`.
            Command::QueryThreads(cmd) => {
                let mut answer = tcsprotocol::QueryThreadsTelemetry::new(
                    sequence,
                    CommandStatus::Success,
                    cmd.first,
                );
                answer.memory = crate::runtime::memory::now();
                let (total, told) = crate::runtime::thread::stacks(
                    cmd.first as usize,
                    &mut answer.threads,
                );
                Telemetry::QueryThreads(answer.tell(total, told))
            }

            // The vehicle's status, read from the atomics it is kept in:
            // nothing waits and nothing is allocated. See
            // `runtime::vehicle_status`.
            Command::QueryStatus(_) => {
                Telemetry::QueryStatus(tcsprotocol::QueryStatusTelemetry::new(
                    sequence,
                    CommandStatus::Success,
                    crate::runtime::vehicle_status::now(),
                ))
            }

            // A consolidator's counters, which its port writes as atomics
            // in the pass, read into the answer itself: as the queries
            // above, nothing waits for a pass and nothing is allocated. A
            // node that is not a consolidator has none, and is refused
            // InvalidParameter, so that the operator is told the node is
            // there and is the wrong kind.
            Command::QueryConsolidator(cmd) => {
                let answer = |status| {
                    tcsprotocol::QueryConsolidatorTelemetry::new(
                        sequence, status, cmd.node, cmd.first,
                    )
                };
                let Some(state) = self.states.at(cmd.node) else {
                    self.no_such_node(cmd.node);
                    return Telemetry::QueryConsolidator(answer(
                        CommandStatus::NotFound,
                    ));
                };
                let Some(counters) = state.consolidator() else {
                    warn!(
                        "QUERY_CONSOLIDATOR named \"{}\", which is not a \
                         consolidator: refused",
                        state.name()
                    );
                    return Telemetry::QueryConsolidator(answer(
                        CommandStatus::InvalidParameter,
                    ));
                };
                let mut answer = answer(CommandStatus::Success);
                answer.counts = counters.counts();
                let (total, told) =
                    counters.inputs(cmd.first as usize, &mut answer.inputs);
                Telemetry::QueryConsolidator(answer.tell(total, told))
            }

            // Armed for the next restart_arm_valid, with this key, onto this
            // target, which the vehicle must hold: one it does not is
            // refused NotFound and arms nothing, so that an arm cannot stand
            // ready to restart onto nothing. A second arm with another key
            // or target replaces the first, so the arm that counts is the
            // one the operator gave last. One with the same key and target,
            // while that arm stands, is a repeat -- the ground sends a
            // command again when its answer is lost -- and leaves the arm as
            // it was: a repeat changes nothing aboard, and one that started
            // the arm's time again would hold the vehicle open to a RESTART
            // for longer than anybody asked.
            Command::RestartArm(cmd) => {
                if !self.flying.held.holds(cmd.target) {
                    warn!(
                        "a RESTART_ARM named configuration {}, which this \
                         vehicle does not hold: refused NotFound, and \
                         nothing armed",
                        cmd.target
                    );
                    return answer_to(command, CommandStatus::NotFound);
                }
                let standing = matches!(
                    self.armed,
                    Some((key, target, taken))
                        if key == cmd.arm_key
                            && target == cmd.target
                            && taken.elapsed() < self.arm_valid
                );
                if !standing {
                    self.armed =
                        Some((cmd.arm_key, cmd.target, Instant::now()));
                }
                answer_to(command, CommandStatus::Success)
            }

            // Only with the key and the target of an arm taken within
            // restart_arm_valid, and the arm is used up: one lost or
            // repeated datagram must not be able to restart the flight
            // software. A key or a target that does not match leaves the arm
            // as it was, so an operator who mistyped it can send the RESTART
            // again without arming again. The target is checked again as it
            // would be loaded, because storage can change between the arm
            // and the restart, and one that would not load is refused
            // NotFound and restarts nothing.
            Command::Restart(cmd) => match self.armed {
                Some((key, target, taken))
                    if key == cmd.arm_key
                        && target == cmd.target
                        && taken.elapsed() < self.arm_valid =>
                {
                    // Allocates, in the command loop: the configuration is
                    // read as a start would read it. Once, for a RESTART,
                    // after which the process ends.
                    if let Err(why) = self.flying.held.check(cmd.target) {
                        error!(
                            "a RESTART named configuration {}, which cannot \
                             be loaded: {why} -- refused NotFound, and \
                             nothing restarts",
                            cmd.target
                        );
                        return answer_to(command, CommandStatus::NotFound);
                    }
                    // The next start is said to be commanded before
                    // anything else, so that it says so in its beacons; a
                    // vehicle that cannot say it does not restart, and the
                    // arm stands for a RESTART that can.
                    if let Err(why) = self.say_next_start_commanded(cmd.target)
                    {
                        error!("a RESTART was refused: {why}");
                        return answer_to(command, CommandStatus::Failure);
                    }
                    self.armed = None;
                    self.restarting = true;
                    // Unmatched from this moment: nothing the old
                    // configuration makes goes down after the RESTART, and
                    // no command but the three is acted on.
                    self.matched.restart_taken();
                    answer_to(command, CommandStatus::Success)
                }
                Some((key, target, _))
                    if key != cmd.arm_key || target != cmd.target =>
                {
                    warn!(
                        "a RESTART came with a key or a target that is not \
                         the arm's: refused"
                    );
                    answer_to(command, CommandStatus::NotArmed)
                }
                _ => {
                    warn!(
                        "a RESTART came with no RESTART_ARM in the last {:?}, \
                         which is how long restart_arm_valid says an arm \
                         lasts: refused",
                        self.arm_valid
                    );
                    answer_to(command, CommandStatus::NotArmed)
                }
            },
        }
    }

    /// Says in the state file that the next start is one the ground
    /// commanded, onto the configuration `target` names. See
    /// [`crate::state::commanded_restart`], which says why it allocates,
    /// here in the loop.
    ///
    /// Nothing is written where the configuration gave no state file.
    ///
    /// # Arguments
    ///
    /// * `target` - The checksum the RESTART named.
    ///
    /// # Returns
    ///
    /// Nothing, once the state file says it.
    ///
    /// # Errors
    ///
    /// Why the state file could not be written, as a message.
    fn say_next_start_commanded(
        &self,
        target: ConfigDigest,
    ) -> Result<(), String> {
        if self.state_file.as_os_str().is_empty() {
            return Ok(());
        }
        crate::state::commanded_restart(&self.state_file, target)
    }

    /// Says in the state file that the running configuration is confirmed:
    /// see [`crate::state::confirmed`], which says why it allocates, here in
    /// the loop. A state file that cannot be written is logged and the
    /// CONNECT answered all the same: the match is the ground's, and a
    /// vehicle refusing it would be one nobody could command; what is lost
    /// is that the next start may load another configuration, which the
    /// beacon's checksum then says.
    ///
    /// Nothing is written where the configuration gave no state file.
    fn say_confirmed(&self) {
        if self.state_file.as_os_str().is_empty() {
            return;
        }
        if let Err(why) =
            crate::state::confirmed(&self.state_file, self.flying.digest)
        {
            error!(
                "configuration {} is matched and could not be kept as the \
                 confirmed one: {why}",
                self.flying.digest
            );
        }
    }

    /// Logs that the ground named a node this configuration has not got.
    ///
    /// One wording, because the news is the same whichever command carried
    /// the id: the ground is reading a configuration this vehicle is not
    /// flying, and the id it sent means a node of that one.
    ///
    /// # Arguments
    ///
    /// * `node` - The id the ground sent.
    fn no_such_node(&self, node: tcsprotocol::NodeId) {
        error!(
            "there is no node {node} in this configuration, which has {}: the \
             ground is reading a configuration this vehicle is not flying",
            self.states.len()
        );
    }

    /// Enables or disables the node with that id, and says how it went.
    ///
    /// An id the configuration does not have is `NotFound` and says which id
    /// and how many nodes there are: a fixed-length field holds any number, so
    /// a command carrying one is a thing to answer rather than a thing to
    /// parse, and the range check is the whole of what the vehicle can say
    /// about it.
    ///
    /// A node already in the state asked for is success. A command that
    /// arrives twice, or whose answer was lost, is the ordinary case on a link
    /// with latency, and an operator who presses Disable twice has asked for a
    /// state and not for an action.
    ///
    /// Allocates nothing of its own: the work is handed over by the node's
    /// shared name. What starting the node again takes is the pass's -- see
    /// `System::reopen` -- and a failure is logged in words, which are made.
    ///
    /// # Arguments
    ///
    /// * `node`    - The node's id, as the command gave it.
    /// * `enabled` - `true` to start the node, `false` to stop it.
    ///
    /// # Returns
    ///
    /// `Success`; `NotFound` for an id the configuration has not got;
    /// `InvalidCommand` for a node the ground may not start or stop;
    /// `Failure` where the pass could not do the work.
    fn set_state(
        &self,
        node: tcsprotocol::NodeId,
        enabled: bool,
    ) -> CommandStatus {
        let Some(state) = self.states.at(node) else {
            self.no_such_node(node);
            return CommandStatus::NotFound;
        };
        let name = state.shared_name();

        // A node the ground may not start or stop -- a ping node, which is how
        // the ground knows the vehicle is there -- is refused and left as it
        // was: see `tcsprotocol::graph::starts_and_stops`. Before anything
        // below, because stopping begins the moment this is asked.
        if !state.is_switchable() {
            warn!(
                "\"{name}\" may not be {} from the ground, and is left as it \
                 was",
                if enabled { "started" } else { "stopped" }
            );
            return CommandStatus::InvalidCommand;
        }

        // Stopping takes effect here and now, before anything is handed over:
        // a node the ground has disabled must stop, not stop after the
        // operation it is in the middle of. The flag goes down and the node's
        // wakeup is poked, so a wait inside an operation ends at once.
        if !enabled {
            state.disable();
        }

        // And then the work that belongs to the pass: releasing what a
        // stopped node held, or opening a node again. The answer waits for it,
        // so a success means the device is free or the node is running --
        // which is what a ground station about to hand the device to something
        // else needs to know.
        let work = if enabled {
            Work::Enable(Arc::clone(&name))
        } else {
            Work::Disable(Arc::clone(&name))
        };
        match self.bench.ask(work) {
            Ok(()) => CommandStatus::Success,
            Err(why) => {
                error!(
                    "\"{name}\" could not be {}: {why}",
                    if enabled { "started" } else { "released" }
                );
                CommandStatus::Failure
            }
        }
    }

    /// Sets an attribute of the node with that id, and says how it went.
    ///
    /// The work is the pass's, as enabling and releasing are: what this
    /// changes is the node's configuration, and a node whose setpoint moved
    /// in the middle of a computation would be a node doing half of one thing
    /// and half of another. The answer waits for it, so a success means the
    /// node is running on the new value.
    ///
    /// Applied whether or not the node is disabled: what it sets is the
    /// node's configuration rather than its traffic, so a device the ground
    /// stopped can be reconfigured before it is started again.
    ///
    /// `InvalidParameter` for an attribute no binding mentions and for a
    /// value the node will not take: both are the ground asking for something
    /// the configuration does not allow, and the status an operator acts on
    /// is the same. Which it was is the reason, which the answer carries as
    /// well as the log, so that the operator is told what to change without
    /// reading a log aboard.
    ///
    /// Allocates nothing of its own: the node goes by its shared name, the
    /// attribute and the value in the room the SET_NODE was read into, and
    /// the reason is written into room the answer holds. What says why a
    /// node refused is the node's own message, made where it refused.
    ///
    /// # Arguments
    ///
    /// * `node`      - The node's id, as the command gave it.
    /// * `attribute` - The attribute to set.
    /// * `value`     - What to set it to.
    ///
    /// # Returns
    ///
    /// The status -- `Success`, `NotFound` or `InvalidParameter` -- and the
    /// reason for a refusal, empty on success.
    fn set_attribute(
        &self,
        node: tcsprotocol::NodeId,
        attribute: tcsprotocol::Attribute,
        value: tcsprotocol::Value,
    ) -> (CommandStatus, Reason) {
        let Some(state) = self.states.at(node) else {
            self.no_such_node(node);
            let mut reason = Reason::default();
            let _ = write!(
                reason,
                "there is no node {node} in this configuration, which has {}",
                self.states.len()
            );
            return (CommandStatus::NotFound, reason);
        };
        let name = state.shared_name();

        match self.bench.ask(Work::Set {
            node: Arc::clone(&name),
            attribute,
            value,
        }) {
            Ok(()) => (CommandStatus::Success, Reason::default()),
            Err(why) => {
                error!("\"{name}\".{attribute} could not be set: {why}");
                (CommandStatus::InvalidParameter, Reason::of(&why))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsprotocol::graph::Graph;
    use tcsprotocol::{Command, NodeCommand, NodeId};

    /// A configuration whose command links are on loopback ports the system
    /// chooses, and whose ground is this test.
    ///
    /// Port 0 throughout: a test that named ports would fail whenever anything
    /// else on the machine held them, and the sockets say where they landed.
    ///
    /// # Arguments
    ///
    /// * `ground` - The test's socket, which both links take commands from.
    ///
    /// # Returns
    ///
    /// The configuration, with no log directory and no state file.
    ///
    /// # Panics
    ///
    /// If `ground` has no local address.
    fn links_for(ground: &UdpSocket) -> CIConfig {
        let at = ground.local_addr().expect("where the ground is");
        let here = |port| HostPort {
            address: "127.0.0.1".to_string(),
            port,
        };
        CIConfig {
            links: tcsprotocol::Links::Sockets(tcsprotocol::Sockets {
                address: "127.0.0.1".to_string(),
                port: 0,
                // Both links take commands from the one socket this test
                // sends from, which is what a ground station is here.
                moc_cmd_send: here(at.port()),
                device_command_source_base: here(at.port()),
                device_command_dest_base: here(0),
                device_source_base: here(0),
                device_dest_base: here(0),
                beacon_send: here(0),
                beacon_recv: here(0),
                framing: None,
            }),
            beacon_interval: Duration::from_secs(5),
            reset_interval: Duration::from_secs(1),
            // Nothing to write: what is being tested is what goes out.
            log_dir: None,
            log_segment_bytes: 65_536,
            restart_arm_valid: tcsprotocol::RESTART_ARM_VALID_DEFAULT,
            gateway: tcsprotocol::gateway::GatewayKind::Radio,
            interface: tcsprotocol::InterfaceDigest::of_this_build(),
            configurations: None,
            configurations_kept: tcsprotocol::CONFIGURATIONS_KEPT_DEFAULT,
            load_trials: tcsprotocol::LOAD_TRIALS_DEFAULT,
            thread_stack: tcsprotocol::THREAD_STACK_DEFAULT,
            max_consolidator_inputs: 32,
            // Nothing reads it: the state file is counted where beacons
            // start, which this does not.
            state_file: String::new(),
        }
    }

    /// A test's count of the restarts asked for, which the test can sleep
    /// on until it reaches a number.
    ///
    /// The interpreter asks for a restart only once its answer has gone, so
    /// the answer can reach the test before the asking is counted: reading
    /// the count the moment the answer arrives is a race the test would
    /// sometimes lose, and [`Asked::reaches`] waits for the asking instead.
    struct Asked {
        /// How many have been asked for.
        count: tcsos::sync::Mutex<u32>,
        /// Told each time one is.
        changed: tcsos::sync::Condvar,
    }

    impl Asked {
        /// None asked for yet.
        ///
        /// # Returns
        ///
        /// The count.
        const fn new() -> Asked {
            Asked {
                count: tcsos::sync::Mutex::new(0),
                changed: tcsos::sync::Condvar::new(),
            }
        }

        /// Counts one more.
        fn add(&self) {
            *self.count.lock().unwrap() += 1;
            self.changed.notify_all();
        }

        /// The count now.
        ///
        /// # Returns
        ///
        /// It.
        fn now(&self) -> u32 {
            *self.count.lock().unwrap()
        }

        /// Sleeps until the count reaches `want`, for two seconds at most,
        /// far longer than the asking takes.
        ///
        /// # Arguments
        ///
        /// * `want` - The count to wait for.
        ///
        /// # Returns
        ///
        /// The count: `want` once reached, or whatever it is when the wait
        /// ends.
        fn reaches(&self, want: u32) -> u32 {
            let count = self.count.lock().unwrap();
            let (count, _) = self
                .changed
                .wait_timeout_while(count, Duration::from_secs(2), |count| {
                    *count < want
                })
                .unwrap();
            *count
        }
    }

    /// Makes a graph of two nodes, so that an id can be right and an id can
    /// be out of range.
    ///
    /// # Returns
    ///
    /// The graph: an I2C device, `inside`, feeding a computation,
    /// `average`.
    ///
    /// # Panics
    ///
    /// If the configuration cannot be written to a temporary file or read
    /// back.
    fn two_nodes() -> Graph {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("two.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type i2c:
      - manufacturer unknown:
          - part unk-2:
              - device: inside
                address: \"0x48\"
                path: /dev/i2c-1
                polling_interval: \"1 s\"
                world-out: [average.inside]
vehicle:
  - type compute:
      - compute: average
        function: mean
        world-in: [inside]
",
        )
        .expect("written");
        Graph::load(&path).expect("it reads")
    }

    /// Says what the vehicle in these tests is flying.
    ///
    /// # Returns
    ///
    /// This build's version and a made-up digest, which is the one
    /// configuration it holds.
    fn flying() -> Flying {
        let digest = ConfigDigest([0x5Au8; 16]);
        Flying {
            version: ConfigVersion::of_this_build(),
            digest,
            held: Held::running_only(digest),
        }
    }

    /// Asks on a link and reads the answer, or says nothing came.
    ///
    /// # Arguments
    ///
    /// * `ground`  - The test's socket, which sends and receives.
    /// * `at`      - The link's address.
    /// * `command` - What to send.
    ///
    /// # Returns
    ///
    /// The answer, or `None` where none came before the socket's timeout.
    ///
    /// # Panics
    ///
    /// If the command cannot be sent or the answer is not telemetry.
    fn ask(
        ground: &UdpSocket,
        at: SocketAddr,
        command: &Command,
    ) -> Option<Telemetry> {
        let asked = command.to_bytes();
        ground.send_to(&asked, at).expect("it is sent");
        let mut buffer = [0u8; COMMAND_BYTES];
        loop {
            match ground.recv_from(&mut buffer) {
                Ok((size, _)) => {
                    return Some(
                        Telemetry::read(&buffer[..size]).expect("telemetry"),
                    )
                }
                // A child of this test binary exiting interrupts a blocking
                // receive; the links' own loops wait again for the same
                // reason.
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {
                    continue
                }
                Err(_) => return None,
            }
        }
    }

    /// Simulates the pass, doing whatever work the interpreter hands over, on
    /// a thread of its own.
    ///
    /// `how` says what each job comes to, so a test can have an opening fail
    /// with no device to fail on. The work is recorded as well as answered,
    /// because a test wants to say that a command caused the right work and
    /// not only that it got the right answer back.
    ///
    /// # Arguments
    ///
    /// * `how` - What each job comes to: its answer to the interpreter.
    ///
    /// # Returns
    ///
    /// The workbench to give the interpreter, and the record of every job
    /// done, in order.
    ///
    /// # Panics
    ///
    /// If the workbench cannot be made.
    fn a_pass_answering(
        how: impl Fn(&Work) -> Result<(), String> + Send + 'static,
    ) -> (Workbench, Arc<std::sync::Mutex<Vec<Work>>>) {
        let (bench, desk) = Workbench::in_two().expect("a workbench");
        let done = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = done.clone();
        tcsos::thread::spawn(move || {
            while let Some(job) = desk.wait() {
                kept.lock().expect("the record").push(job.work.clone());
                desk.answer(&job, how(&job.work));
            }
        });
        (bench, done)
    }

    fn started(states: Arc<NodeStates>) -> (UdpSocket, Commands) {
        let (bench, _) = a_pass_answering(|_| Ok(()));
        started_with(states, bench)
    }

    /// Starts the command interpreter with links on loopback, and a ground
    /// socket to command it from, on a start the ground has already
    /// matched: what most of these tests are about comes after the match.
    ///
    /// # Arguments
    ///
    /// * `states` - Every node's state.
    /// * `bench`  - How the interpreter hands work to the pass.
    ///
    /// # Returns
    ///
    /// The ground's socket, with a five-second read timeout, and the
    /// running interpreter.
    ///
    /// # Panics
    ///
    /// If either socket cannot be bound.
    fn started_with(
        states: Arc<NodeStates>,
        bench: Workbench,
    ) -> (UdpSocket, Commands) {
        let matched = Matched::at_a_start();
        matched.connected();
        started_matching(states, bench, matched)
    }

    /// [`started_with`], with whether the ground has matched the start
    /// given rather than settled.
    ///
    /// # Arguments
    ///
    /// * `states`  - Every node's state.
    /// * `bench`   - How the interpreter hands work to the pass.
    /// * `matched` - Whether the ground has matched this start, which the
    ///               test may go on reading.
    ///
    /// # Returns
    ///
    /// The ground's socket, with a five-second read timeout, and the
    /// running interpreter.
    ///
    /// # Panics
    ///
    /// If either socket cannot be bound.
    fn started_matching(
        states: Arc<NodeStates>,
        bench: Workbench,
        matched: Matched,
    ) -> (UdpSocket, Commands) {
        let ground = UdpSocket::bind("127.0.0.1:0").expect("a ground socket");
        ground
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let commands = Commands::start(
            &links_for(&ground),
            states,
            bench,
            flying(),
            None,
            TelemetryLog::disabled(),
            matched,
            || {},
            None,
        )
        .expect("both links bind");
        (ground, commands)
    }

    /// Under Yamcs a command is taken only as a CCSDS telecommand under
    /// `tcs_cmd.apid`, on either link, and its answer goes back as CCSDS
    /// telemetry under the same APID, each link counting its own answers;
    /// an unframed command, one under another APID and one that says it is
    /// telemetry are not answered and are counted as malformed.
    #[test]
    fn under_yamcs_commands_and_answers_are_framed() {
        use tcsprotocol::ccsds::{read_header, PacketType, Sender};
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (bench, _) = a_pass_answering(|_| Ok(()));
        let matched = Matched::at_a_start();
        matched.connected();
        let ground = UdpSocket::bind("127.0.0.1:0").expect("a ground socket");
        ground
            .set_read_timeout(Some(Duration::from_millis(500)))
            .expect("a timeout");
        let mut ci = links_for(&ground);
        if let tcsprotocol::Links::Sockets(sockets) = &mut ci.links {
            sockets.framing = Some(tcsprotocol::CcsdsFraming {
                beacon_apid: 0x100,
                cmd_apid: 0x101,
                device_apid_base: 0x300,
            });
        }
        let commands = Commands::start(
            &ci,
            states,
            bench,
            flying(),
            None,
            TelemetryLog::disabled(),
            matched,
            || {},
            None,
        )
        .expect("both links bind");

        // What came back, if anything did.
        let send = |sender: &mut Sender, at: SocketAddr, command: &Command| {
            let mut room = vec![0u8; COMMAND_BYTES];
            let packet = sender
                .frame(&mut room, &command.to_bytes())
                .expect("framed");
            ground.send_to(packet, at).expect("sent");
            let mut answer = vec![0u8; COMMAND_BYTES];
            let (size, _) = ground.recv_from(&mut answer).ok()?;
            answer.truncate(size);
            Some(answer)
        };
        let ping =
            |sequence| Command::Ping(tcsprotocol::PingCommand::new(sequence));
        let mut tc = Sender::new(PacketType::Telecommand, 0x101).unwrap();
        let at = commands.spacecraft_address();

        // Framed: answered, framed, its count the link's own.
        for count in 0..2u8 {
            let answer = send(&mut tc, at, &ping(u32::from(count) + 1))
                .expect("an answer");
            let data = read_header(&answer, PacketType::Telemetry, 0x101)
                .expect("a framed answer");
            assert_eq!(answer[3], count, "the answers' sequence count");
            let said = Telemetry::read(data).expect("telemetry");
            assert_eq!(said.status(), CommandStatus::Success);
        }
        // The node link counts its answers from nought.
        let node = Command::StartNode(NodeCommand::start(3, NodeId::of(1)));
        let answer =
            send(&mut tc, commands.node_address(), &node).expect("an answer");
        read_header(&answer, PacketType::Telemetry, 0x101)
            .expect("a framed answer");
        assert_eq!(answer[3], 0, "the node link's own count");

        // Unframed, under another APID, and telemetry: none answered.
        ground.send_to(&ping(4).to_bytes(), at).expect("sent");
        let mut answer = [0u8; 64];
        assert!(ground.recv_from(&mut answer).is_err(), "unframed");
        let mut other = Sender::new(PacketType::Telecommand, 0x102).unwrap();
        assert_eq!(send(&mut other, at, &ping(5)), None, "another APID");
        let mut tm = Sender::new(PacketType::Telemetry, 0x101).unwrap();
        assert_eq!(send(&mut tm, at, &ping(6)), None, "telemetry");
        assert_eq!(commands.malformed(), 3);
    }

    /// From a start, every command but CONNECT, RESTART_ARM and RESTART --
    /// PING among them -- is answered `Unmatched` and not acted on. A
    /// CONNECT carrying another configuration's checksum is answered with
    /// this one's and changes nothing; one carrying this one's matches the
    /// start, and the node is started.
    #[test]
    fn nothing_but_the_three_is_acted_on_until_a_matching_connect() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (bench, done) = a_pass_answering(|_| Ok(()));
        let matched = Matched::at_a_start();
        let (ground, commands) =
            started_matching(states, bench, matched.clone());
        let at = commands.spacecraft_address();
        let node_at = commands.node_address();
        let status =
            |answer: Option<Telemetry>| answer.expect("an answer").status();
        let start = |sequence| {
            Command::StartNode(NodeCommand::start(sequence, NodeId::of(1)))
        };
        let connect = |sequence, digest| {
            Command::Connect(tcsprotocol::ConnectCommand::new(sequence, digest))
        };

        assert_eq!(
            status(ask(&ground, node_at, &start(1))),
            CommandStatus::Unmatched
        );
        assert_eq!(
            status(ask(
                &ground,
                at,
                &Command::Ping(tcsprotocol::PingCommand::new(2))
            )),
            CommandStatus::Unmatched
        );
        assert!(
            done.lock().expect("the record").is_empty(),
            "nothing was handed to the pass"
        );

        // Another configuration: answered, with this one's checksum, and
        // nothing else changes.
        match ask(&ground, at, &connect(3, ConfigDigest([0x11; 16]))) {
            Some(Telemetry::Connect(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Success);
                assert_eq!(tm.digest, flying().digest, "the running one's");
            }
            other => panic!("expected a connect answer, got {other:?}"),
        }
        assert!(
            !matched.is_matched(),
            "a mismatched CONNECT matches nothing"
        );
        assert_eq!(
            status(ask(&ground, node_at, &start(4))),
            CommandStatus::Unmatched
        );

        // This configuration: matched, and the node is started.
        assert_eq!(
            status(ask(&ground, at, &connect(5, flying().digest))),
            CommandStatus::Success
        );
        assert!(matched.is_matched(), "a matching CONNECT matches the start");
        assert_eq!(
            status(ask(&ground, node_at, &start(6))),
            CommandStatus::Success
        );
        assert_eq!(done.lock().expect("the record").len(), 1);
    }

    /// Dropping what is queued on a link at a match reads every datagram
    /// waiting there and leaves the link waiting for the next as before.
    #[test]
    fn what_is_queued_at_a_match_is_dropped_and_the_link_still_waits() {
        let link = UdpSocket::bind("127.0.0.1:0").expect("a link");
        let at = link.local_addr().expect("where it is");
        let ground = UdpSocket::bind("127.0.0.1:0").expect("a ground socket");
        for queued in [&b"one"[..], b"two", b"three"] {
            ground.send_to(queued, at).expect("sent");
        }
        // On loopback a datagram is queued at the receiver by the time its
        // send returns, so all three are waiting now.

        drop_queued(&link, CommandLink::Device);

        // Nothing left of what was queued, and the link blocks again: a read
        // with a short timeout times out rather than failing at once.
        link.set_read_timeout(Some(Duration::from_millis(100)))
            .expect("a timeout");
        let mut buffer = [0u8; 64];
        let left = link.recv_from(&mut buffer);
        assert!(
            matches!(&left, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
                || e.kind() == std::io::ErrorKind::TimedOut),
            "{left:?}"
        );
        // Whole, though each dropped one was read a byte at a time.
        ground.send_to(b"after", at).expect("sent");
        let (size, _) = link.recv_from(&mut buffer).expect("the next");
        assert_eq!(&buffer[..size], b"after");
    }

    /// A PING is answered, and a CONNECT says what this vehicle is flying.
    ///
    /// On the spacecraft link, which is where both belong: a CONNECT is about
    /// having a connection to the vehicle at all, and a ground station with no
    /// connection has nothing to ask a node.
    #[test]
    fn the_spacecraft_link_answers_a_ping_and_says_what_it_flies() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (ground, commands) = started(states);
        let at = commands.spacecraft_address();

        match ask(
            &ground,
            at,
            &Command::Ping(tcsprotocol::PingCommand::new(7)),
        ) {
            Some(Telemetry::Ping(tm)) => {
                assert_eq!(
                    tm.header.sequence, 7,
                    "the answer carries the command's"
                );
                assert_eq!(tm.header.status, CommandStatus::Success);
            }
            other => panic!("expected a ping answer, got {other:?}"),
        }

        let connect = Command::Connect(tcsprotocol::ConnectCommand::new(
            8,
            ConfigDigest([0x5Au8; 16]),
        ));
        match ask(&ground, at, &connect) {
            Some(Telemetry::Connect(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Success);
                assert_eq!(
                    tm.digest,
                    ConfigDigest([0x5Au8; 16]),
                    "the file it read"
                );
                assert_eq!(
                    tm.version,
                    ConfigVersion::of_this_build(),
                    "this build"
                );
            }
            other => panic!("expected a connect answer, got {other:?}"),
        }
    }

    /// A command older than one already taken is answered `Stale` and not
    /// acted on, whichever link either came on, but a PING and a CONNECT are
    /// answered however old they are, and a CONNECT says the newest taken:
    /// which is where a station whose count has gone back starts again.
    #[test]
    fn a_command_older_than_one_taken_is_stale() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        let inside = NodeId::of(ids["inside"]);
        let (bench, done) = a_pass_answering(|_| Ok(()));
        let (ground, commands) = started_with(states.clone(), bench);
        let node_at = commands.node_address();
        let at = commands.spacecraft_address();
        let handed_over = || done.lock().expect("the record").clone();
        let status =
            |answer: Option<Telemetry>| answer.expect("an answer").status();

        let stop = Command::StopNode(NodeCommand::stop(10, inside));
        assert_eq!(
            status(ask(&ground, node_at, &stop)),
            CommandStatus::Success
        );
        assert!(!states.is_enabled("inside"));

        // Sent before the STOP_NODE and delivered after it: the STOP_NODE
        // is what the ground meant last, so the node stays stopped.
        let start = Command::StartNode(NodeCommand::start(9, inside));
        assert_eq!(status(ask(&ground, node_at, &start)), CommandStatus::Stale);
        assert!(!states.is_enabled("inside"), "a stale start starts nothing");
        assert_eq!(
            handed_over(),
            vec![Work::Disable("inside".into())],
            "and asks the pass for nothing"
        );

        // The same sequence again is a repeat, not an older command, and a
        // repeat is safe to take.
        assert_eq!(
            status(ask(&ground, node_at, &stop)),
            CommandStatus::Success
        );

        let ping = Command::Ping(tcsprotocol::PingCommand::new(3));
        assert_eq!(status(ask(&ground, at, &ping)), CommandStatus::Success);
        let connect = Command::Connect(tcsprotocol::ConnectCommand::new(
            2,
            ConfigDigest([0x5Au8; 16]),
        ));
        match ask(&ground, at, &connect) {
            Some(Telemetry::Connect(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Success);
                assert_eq!(tm.newest_taken, 10, "the STOP_NODE's");
            }
            other => panic!("expected a connect answer, got {other:?}"),
        }

        // And a later command is taken as ever.
        let start = Command::StartNode(NodeCommand::start(11, inside));
        assert_eq!(
            status(ask(&ground, node_at, &start)),
            CommandStatus::Success
        );
        assert_eq!(
            handed_over().last(),
            Some(&Work::Enable("inside".into())),
            "the pass is asked to open it again"
        );
    }

    /// A STOP_NODE stops that node at once and has the pass release what it
    /// held; a START_NODE has the pass open it again.
    ///
    /// The two halves of stopping a node are both tested here because they
    /// happen in different places and the division is the point. The flag goes
    /// down on this thread, so the node stops without waiting for anything;
    /// releasing what it held is work for the pass, because a port must not be
    /// closed under an operation using it. The answer waits for the pass, so a
    /// success means the device is free -- which is what a ground station
    /// about to hand that device to something else needs to know.
    ///
    /// Enabling is the pass's throughout: the node is let back in only once
    /// its port is open, since a node marked enabled over a port that is not
    /// there would be read by the next pass and refused by it.
    #[test]
    fn a_node_is_stopped_and_started_by_its_id() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        let inside = NodeId::of(ids["inside"]);

        let (bench, done) = a_pass_answering(|_| Ok(()));
        let (ground, commands) = started_with(states.clone(), bench);
        let at = commands.node_address();
        let handed_over = || done.lock().expect("the record").clone();

        match ask(
            &ground,
            at,
            &Command::StopNode(NodeCommand::stop(1, inside)),
        ) {
            Some(Telemetry::StopNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Success);
                assert_eq!(tm.node, inside, "the answer says which node");
            }
            other => panic!("expected a stop answer, got {other:?}"),
        }
        assert!(
            !states.is_enabled("inside"),
            "it stops where the command arrives, not when the pass gets to it"
        );
        assert!(states.is_enabled("average"), "and only the one named");
        assert_eq!(
            handed_over(),
            vec![Work::Disable("inside".into())],
            "and the pass is asked to release what it held"
        );

        // Twice is a state and not an action.
        match ask(
            &ground,
            at,
            &Command::StopNode(NodeCommand::stop(2, inside)),
        ) {
            Some(Telemetry::StopNode(tm)) => {
                assert_eq!(
                    tm.header.status,
                    CommandStatus::Success,
                    "asked twice"
                )
            }
            other => panic!("expected a stop answer, got {other:?}"),
        }

        match ask(
            &ground,
            at,
            &Command::StartNode(NodeCommand::start(3, inside)),
        ) {
            Some(Telemetry::StartNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Success);
                assert_eq!(tm.node, inside);
            }
            other => panic!("expected a start answer, got {other:?}"),
        }
        assert_eq!(
            handed_over().last(),
            Some(&Work::Enable("inside".into())),
            "opening a node is the pass's work, and the flag goes up with it"
        );
    }

    /// A consolidator's counts are answered from the counters its port
    /// shares, its inputs' from the one asked for; a node that is not a
    /// consolidator is refused, and an id the configuration has not got is
    /// not found.
    #[test]
    fn a_consolidators_counters_are_answered_from_its_port() {
        use crate::node::vehicle::compute::consolidator::Fresh;
        use crate::runtime::node_state::ConsolidatorCounters;
        use tcsprotocol::consolidation::InputCounts;
        use tcsprotocol::node::vehicle::compute::Triggers;
        use tcsprotocol::ConsolidatorCommand;

        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        let average = NodeId::of(ids["average"]);
        let inside = NodeId::of(ids["inside"]);

        // Three inputs; two datums sent, the first with the interval and
        // the ground both firing and the last input not yet arrived, the
        // second with every input new.
        let counters = Arc::new(ConsolidatorCounters::new(3));
        counters.sent(
            Triggers {
                all_new: false,
                interval: true,
                moc: true,
            },
            [Fresh::New, Fresh::Held, Fresh::Default].into_iter(),
        );
        counters.sent(
            Triggers {
                all_new: true,
                interval: false,
                moc: false,
            },
            [Fresh::New; 3].into_iter(),
        );
        counters.refused();
        states
            .named("average")
            .expect("a state")
            .consolidates(counters);

        let (ground, commands) = started(states);
        let at = commands.node_address();
        let query = |sequence, node, first| match ask(
            &ground,
            at,
            &Command::QueryConsolidator(ConsolidatorCommand::new(
                sequence, node, first,
            )),
        ) {
            Some(Telemetry::QueryConsolidator(tm)) => tm,
            other => panic!("expected its answer, got {other:?}"),
        };

        let tm = query(1, average, 0);
        assert_eq!(tm.header.status, CommandStatus::Success);
        assert_eq!(tm.node, average);
        assert_eq!(
            (
                tm.counts.sent,
                tm.counts.sent_all_new,
                tm.counts.sent_interval,
                tm.counts.sent_moc,
                tm.counts.refused
            ),
            (2, 1, 1, 1, 1),
            "a datum two triggers sent counts once, and under each"
        );
        assert_eq!((tm.first, tm.total), (0, 3));
        assert_eq!(
            tm.told(),
            [
                InputCounts { held: 0, none: 0 },
                InputCounts { held: 1, none: 0 },
                InputCounts { held: 0, none: 1 },
            ]
        );

        // From the last input, and from past it.
        let tm = query(2, average, 2);
        assert_eq!(tm.told(), [InputCounts { held: 0, none: 1 }]);
        let tm = query(3, average, 3);
        assert_eq!(tm.header.status, CommandStatus::Success);
        assert!(tm.told().is_empty(), "{tm:?}");
        assert_eq!(tm.total, 3, "and how many there are, still");

        let tm = query(4, inside, 0);
        assert_eq!(tm.header.status, CommandStatus::InvalidParameter);
        assert_eq!(tm.counts, Default::default(), "and nothing counted");
        let tm = query(5, NodeId::of(ids.len() + 4), 0);
        assert_eq!(tm.header.status, CommandStatus::NotFound);
    }

    /// A ping node is neither stopped nor started: both are answered with a
    /// bad status, and the node is left running with nothing handed over.
    #[test]
    fn a_ping_node_is_neither_stopped_nor_started() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("ping.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        address: \"127.0.0.1:5000\"
        ground_base: \"127.0.0.1:5100\"
        moc-out: [pinger.ground]
        world-in: [pinger]
vehicle:
  - type ping:
      - compute: pinger
        world-out: [ground.pinger]
        moc-in: [ground]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let pinger =
            NodeId::of(tcsprotocol::graph::telemetry::ids(&graph)["pinger"]);

        let (bench, done) = a_pass_answering(|_| Ok(()));
        let (ground, commands) = started_with(states.clone(), bench);
        let at = commands.node_address();

        match ask(
            &ground,
            at,
            &Command::StopNode(NodeCommand::stop(1, pinger)),
        ) {
            Some(Telemetry::StopNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::InvalidCommand);
                assert_eq!(tm.node, pinger, "the answer says which node");
            }
            other => panic!("expected a stop answer, got {other:?}"),
        }
        assert!(states.is_enabled("pinger"), "a refused stop stops nothing");

        match ask(
            &ground,
            at,
            &Command::StartNode(NodeCommand::start(2, pinger)),
        ) {
            Some(Telemetry::StartNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::InvalidCommand);
                assert_eq!(tm.node, pinger);
            }
            other => panic!("expected a start answer, got {other:?}"),
        }
        assert!(states.is_enabled("pinger"));
        assert_eq!(
            *done.lock().expect("the record"),
            Vec::<Work>::new(),
            "and the pass is asked to do nothing"
        );
    }

    /// An attribute the configuration binds is set, and one it does not is
    /// refused.
    ///
    /// The work goes to the pass, as enabling and releasing do: what a
    /// SET_NODE changes is a node's configuration, and a node whose setpoint
    /// moved in the middle of a computation would be doing half of one thing
    /// and half of another. The answer waits for it, so a success means the
    /// node is running on the new value.
    ///
    /// Both ways of being refused come back as `InvalidParameter` -- an
    /// attribute no binding mentions and a value the node will not take --
    /// because from the ground's side they are the same thing: the
    /// configuration does not allow what was asked. The log tells them apart.
    #[test]
    fn an_attribute_the_configuration_binds_is_set() {
        use tcsprotocol::SetNodeCommand;

        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        let average = NodeId::of(ids["average"]);

        // The pass is simulated, and refuses what a fabric would refuse: an
        // attribute no binding mentions.
        let (bench, done) = a_pass_answering(|work| match work {
            Work::Set { attribute, .. } if attribute == "setpoint" => Ok(()),
            Work::Set {
                node, attribute, ..
            } => Err(format!(
                "no command binding says the ground may set \
                 \"{node}.{attribute}\""
            )),
            _ => Ok(()),
        });
        let (ground, commands) = started_with(states, bench);
        let at = commands.node_address();

        let set = |sequence, attribute: &str, value: &[u8]| {
            Command::SetNode(
                SetNodeCommand::new(sequence, average, attribute, value)
                    .expect("it fits"),
            )
        };

        match ask(&ground, at, &set(1, "setpoint", b"295.0")) {
            Some(Telemetry::SetNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Success);
                assert_eq!(tm.node, average, "the answer says which node");
                assert!(
                    tm.reason.is_empty(),
                    "a SET_NODE done says nothing of why"
                );
            }
            other => panic!("expected a set answer, got {other:?}"),
        }
        assert_eq!(
            done.lock().expect("the record").last(),
            Some(&Work::Set {
                node: "average".into(),
                attribute: tcsprotocol::Attribute::of("setpoint")
                    .expect("a name"),
                value: tcsprotocol::Value::of(b"295.0").expect("a value"),
            }),
            "the pass is asked to set it, and told what to"
        );

        match ask(&ground, at, &set(2, "address", b"0x49")) {
            Some(Telemetry::SetNode(tm)) => {
                assert_eq!(
                    tm.header.status,
                    CommandStatus::InvalidParameter,
                    "an attribute no binding mentions"
                );
                assert_eq!(tm.node, average);
                // And why, as the pass said it: the ground is told which word
                // to change, not only that something was refused.
                assert_eq!(
                    tm.reason.as_str(),
                    "no command binding says the ground may set \
                     \"average.address\""
                );
            }
            other => panic!("expected a set answer, got {other:?}"),
        }

        // And an id the configuration does not have, which is answered
        // before any work is handed over.
        let nowhere = NodeId::of(99);
        match ask(
            &ground,
            at,
            &Command::SetNode(
                SetNodeCommand::new(3, nowhere, "setpoint", b"295.0")
                    .expect("it fits"),
            ),
        ) {
            Some(Telemetry::SetNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::NotFound);
                assert_eq!(tm.node, nowhere, "the id the command carried");
                assert!(
                    tm.reason.as_str().contains("no node #99"),
                    "the reason names the id: {}",
                    tm.reason
                );
            }
            other => panic!("expected a set answer, got {other:?}"),
        }
        assert_eq!(
            done.lock().expect("the record").len(),
            2,
            "nothing is handed over for a node that is not there"
        );
    }

    /// A node that will not open is answered with the failure and left
    /// stopped.
    ///
    /// Enabling a node is the same work as starting it at startup and can fail
    /// the same ways: a device that is gone, an address already taken, a
    /// program that will not execute. What must not happen is a node reported
    /// started that is not running.
    #[test]
    fn a_node_that_will_not_open_is_answered_with_the_failure() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        let inside = NodeId::of(ids["inside"]);

        let (bench, _) = a_pass_answering(|work| match work {
            Work::Enable(_) => Err("/dev/i2c-1 is not there".to_string()),
            _ => Ok(()),
        });
        let (ground, commands) = started_with(states.clone(), bench);
        let at = commands.node_address();

        // Stopped first, so that starting it is a real opening.
        ask(
            &ground,
            at,
            &Command::StopNode(NodeCommand::stop(1, inside)),
        );
        assert!(!states.is_enabled("inside"));

        match ask(
            &ground,
            at,
            &Command::StartNode(NodeCommand::start(2, inside)),
        ) {
            Some(Telemetry::StartNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Failure);
                assert_eq!(tm.node, inside);
            }
            other => panic!("expected a start answer, got {other:?}"),
        }
        assert!(
            !states.is_enabled("inside"),
            "a node that would not open stays stopped"
        );
    }

    /// An id the configuration does not have is answered, with the id it
    /// carried.
    ///
    /// Answered rather than ignored: a fixed-length field holds any number, so
    /// this is a thing to say something about, and what the ground needs to
    /// see is which id it sent.
    #[test]
    fn an_id_this_configuration_does_not_have_is_answered() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (ground, commands) = started(states);
        let at = commands.node_address();

        let nowhere = NodeId::of(99);
        match ask(
            &ground,
            at,
            &Command::StopNode(NodeCommand::stop(4, nowhere)),
        ) {
            Some(Telemetry::StopNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::NotFound);
                assert_eq!(tm.node, nowhere, "the id the command carried");
            }
            other => panic!("expected a stop answer, got {other:?}"),
        }
    }

    /// A command on the wrong link is refused, and refused as the kind it is.
    ///
    /// The telemetry type has to match the command, because that is how the
    /// ground pairs an answer with what it asked: a refusal of the wrong type
    /// is an answer the ground cannot place, and the command then looks
    /// unanswered.
    #[test]
    fn a_command_on_the_wrong_link_is_refused() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (ground, commands) = started(states.clone());

        // A node command on the spacecraft link.
        let node = NodeId::of(0);
        match ask(
            &ground,
            commands.spacecraft_address(),
            &Command::StopNode(NodeCommand::stop(5, node)),
        ) {
            Some(Telemetry::StopNode(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::InvalidCommand);
                assert_eq!(tm.node, node);
            }
            other => panic!("expected a stop answer, got {other:?}"),
        }
        assert!(
            states.is_enabled("inside"),
            "a refused command must not have done the thing"
        );

        // And a spacecraft command on the node link.
        match ask(
            &ground,
            commands.node_address(),
            &Command::Ping(tcsprotocol::PingCommand::new(6)),
        ) {
            Some(Telemetry::Ping(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::InvalidCommand)
            }
            other => panic!("expected a ping answer, got {other:?}"),
        }
    }

    /// A command from anywhere but the stated address is ignored, and nothing
    /// is sent back.
    ///
    /// Nothing back on purpose: an answer would tell whoever sent it that
    /// something is listening here.
    #[test]
    fn a_command_from_a_stranger_is_ignored() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (_ground, commands) = started(states.clone());

        let stranger = UdpSocket::bind("127.0.0.1:0").expect("another socket");
        stranger
            .set_read_timeout(Some(Duration::from_millis(300)))
            .expect("a timeout");

        let asked =
            Command::StopNode(NodeCommand::stop(9, NodeId::of(0))).to_bytes();
        stranger
            .send_to(&asked, commands.node_address())
            .expect("it is sent");

        let mut buffer = [0u8; 64];
        assert!(
            stranger.recv_from(&mut buffer).is_err(),
            "nothing is sent back to a stranger"
        );
        assert!(
            states.is_enabled("inside"),
            "and the command is not acted on"
        );
        assert_eq!(commands.malformed(), 1, "and it is counted as malformed");
    }

    /// A datagram from the ground whose opcode no command has, or whose
    /// length is not exactly its opcode's layout's, is not answered and not
    /// acted on, and is counted as malformed; the next good command is
    /// answered as ever.
    #[test]
    fn a_datagram_of_the_wrong_length_or_opcode_is_not_taken() {
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (ground, commands) = started(states.clone());
        ground
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let node_at = commands.node_address();

        let stop =
            Command::StopNode(NodeCommand::stop(9, NodeId::of(0))).to_bytes();
        let mut long = stop.clone();
        long.push(0);
        let mut unknown = stop.clone();
        unknown[0] = 0x2f;
        for (count, wrong) in
            [long, stop[..stop.len() - 1].to_vec(), unknown, vec![]]
                .into_iter()
                .enumerate()
        {
            ground.send_to(&wrong, node_at).expect("it is sent");
            // The interpreter takes datagrams in the order they arrive, so
            // the first answer after the wrong one is a question's asked
            // behind it only if the wrong one went unanswered, and by then
            // it has been counted: no wait for a silence to end, which a
            // loaded machine can outlast.
            let sequence = 100 + count as u32;
            let behind = Command::QueryVersion(
                tcsprotocol::FixedQueryCommand::version(sequence),
            );
            let answer = ask(&ground, node_at, &behind).expect("answered");
            assert!(
                matches!(&answer, Telemetry::QueryVersion(_))
                    && answer.sequence() == sequence,
                "{wrong:02x?} is not answered, and so the question behind \
                 it is the first answered: {answer:?}"
            );
            assert_eq!(commands.malformed(), count as u64 + 1, "{wrong:02x?}");
        }
        assert!(states.is_enabled("inside"), "and none is acted on");

        let stop = Command::StopNode(NodeCommand::stop(10, NodeId::of(0)));
        assert_eq!(
            ask(&ground, node_at, &stop).expect("answered").status(),
            CommandStatus::Success
        );
        assert_eq!(commands.malformed(), 4, "a good command is not counted");
    }

    /// A RESTART is taken with the key of the last RESTART_ARM, and only
    /// with it, and is asked for only once its answer has gone.
    ///
    /// Through the links, as the ground sends them, with a restart that
    /// counts rather than restarts: what is tested is when the interpreter
    /// asks for one, and running a test binary again is not that.
    #[test]
    fn a_restart_is_taken_only_with_the_arms_key() {
        static ASKED: Asked = Asked::new();
        fn counted() {
            ASKED.add();
        }

        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ground = UdpSocket::bind("127.0.0.1:0").expect("a ground socket");
        ground
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let (bench, _) = a_pass_answering(|_| Ok(()));
        // Unmatched, as a start is: the two RESTART commands go whether or
        // not the ground has matched it.
        let commands = Commands::start(
            &links_for(&ground),
            states,
            bench,
            flying(),
            None,
            TelemetryLog::disabled(),
            Matched::at_a_start(),
            counted,
            None,
        )
        .expect("both links bind");
        let at = commands.spacecraft_address();
        let running = flying().digest;
        let elsewhere = ConfigDigest([0x77; 16]);
        let restart = |sequence, key, target| match ask(
            &ground,
            at,
            &Command::Restart(tcsprotocol::RestartCommand::new(
                sequence,
                ArmKey(key),
                target,
            )),
        ) {
            Some(Telemetry::Restart(tm)) => tm.header.status,
            other => panic!("expected a restart answer, got {other:?}"),
        };
        let arm = |sequence, key, target| match ask(
            &ground,
            at,
            &Command::RestartArm(tcsprotocol::RestartArmCommand::new(
                sequence,
                ArmKey(key),
                target,
            )),
        ) {
            Some(Telemetry::RestartArm(tm)) => tm.header.status,
            other => panic!("expected an arm answer, got {other:?}"),
        };

        // Not armed.
        assert_eq!(restart(1, 42, running), CommandStatus::NotArmed);

        // An arm onto a configuration this vehicle does not hold is refused
        // NotFound, and arms nothing.
        assert_eq!(arm(2, 42, elsewhere), CommandStatus::NotFound);
        assert_eq!(restart(3, 42, elsewhere), CommandStatus::NotArmed);

        assert_eq!(arm(4, 42, running), CommandStatus::Success);

        // Armed, and the wrong key or another target: refused, and the arm
        // stands.
        assert_eq!(restart(5, 41, running), CommandStatus::NotArmed);
        assert_eq!(restart(6, 42, elsewhere), CommandStatus::NotArmed);
        assert_eq!(ASKED.now(), 0, "a refused RESTART restarts nothing");

        // The right key and the arm's target, the running configuration:
        // taken, once, which is a plain restart.
        assert_eq!(restart(7, 42, running), CommandStatus::Success);
        assert_eq!(ASKED.reaches(1), 1, "the restart was asked for");

        // And the arm is used up.
        assert_eq!(restart(8, 42, running), CommandStatus::NotArmed);
        assert_eq!(ASKED.now(), 1);

        // A CONNECT carrying the running configuration's checksum, to a
        // start that is ending, is refused Unmatched: a station that took
        // its answer for a match would be matched with a start that is
        // going. It still says what is flying.
        match ask(
            &ground,
            at,
            &Command::Connect(tcsprotocol::ConnectCommand::new(9, running)),
        ) {
            Some(Telemetry::Connect(tm)) => {
                assert_eq!(tm.header.status, CommandStatus::Unmatched);
                assert_eq!(tm.digest, running);
            }
            other => panic!("expected a connect answer, got {other:?}"),
        }
    }

    /// A RESTART is taken only onto the target its arm named, even where
    /// the vehicle holds the other configuration it names: the arm, not
    /// what is held, decides. With a vehicle that held only one, a RESTART
    /// onto another would be refused for not being held, and a missing
    /// comparison of targets would go unseen.
    ///
    /// Through the links, as [`a_restart_is_taken_only_with_the_arms_key`]
    /// is, onto two configurations kept in a store of the test's.
    #[test]
    fn a_restart_is_taken_only_onto_the_arms_target() {
        static ASKED: Asked = Asked::new();
        fn counted() {
            ASKED.add();
        }

        let desk = crate::runtime::choose::tests::Desk::new(3);
        let armed_onto = desk.keep(1);
        let other = desk.keep(2);
        let (boot, _) =
            crate::runtime::choose::Boot::of_command_line(desk.first())
                .expect("the desk's configuration loads");
        let running = flying().digest;
        let holding_both = Flying {
            held: Held::of(running, boot),
            ..flying()
        };
        assert!(holding_both.held.check(armed_onto).is_ok());
        assert!(holding_both.held.check(other).is_ok());

        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let ground = UdpSocket::bind("127.0.0.1:0").expect("a ground socket");
        ground
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let (bench, _) = a_pass_answering(|_| Ok(()));
        let commands = Commands::start(
            &links_for(&ground),
            states,
            bench,
            holding_both,
            None,
            TelemetryLog::disabled(),
            Matched::at_a_start(),
            counted,
            None,
        )
        .expect("both links bind");
        let at = commands.spacecraft_address();
        let restart = |sequence, target| match ask(
            &ground,
            at,
            &Command::Restart(tcsprotocol::RestartCommand::new(
                sequence,
                ArmKey(42),
                target,
            )),
        ) {
            Some(Telemetry::Restart(tm)) => tm.header.status,
            other => panic!("expected a restart answer, got {other:?}"),
        };
        let arm = match ask(
            &ground,
            at,
            &Command::RestartArm(tcsprotocol::RestartArmCommand::new(
                1,
                ArmKey(42),
                armed_onto,
            )),
        ) {
            Some(Telemetry::RestartArm(tm)) => tm.header.status,
            other => panic!("expected an arm answer, got {other:?}"),
        };
        assert_eq!(arm, CommandStatus::Success);

        // Onto another the vehicle holds, with the arm's key: refused, and
        // the arm stands.
        assert_eq!(restart(2, other), CommandStatus::NotArmed);
        assert_eq!(restart(3, running), CommandStatus::NotArmed);
        assert_eq!(
            ASKED.now(),
            0,
            "a RESTART onto another target restarts nothing"
        );

        // Onto the arm's own: taken.
        assert_eq!(restart(4, armed_onto), CommandStatus::Success);
        assert_eq!(ASKED.reaches(1), 1);
    }

    /// QUERY_VERSION and QUERY_STATUS_VERSION are answered before any
    /// CONNECT has matched the station -- they are fixed commands -- with
    /// this build's version and the status version its QUERY_STATUS
    /// answers in.
    #[test]
    fn the_fixed_queries_are_answered_before_a_match() {
        use tcsprotocol::FixedQueryCommand;
        let graph = two_nodes();
        let (bench, _) = a_pass_answering(|_| Ok(()));
        let mut serving = Serving {
            states: Arc::new(NodeStates::of(&graph).expect("states")),
            bench,
            flying: flying(),
            beacon: None,
            log: TelemetryLog::disabled(),
            matched: Matched::at_a_start(),
            stopping: Arc::new(AtomicBool::new(false)),
            wakeup: Arc::new(Wakeup::new().expect("a wakeup")),
            malformed: Arc::new(AtomicU64::new(0)),
            answer: AnswerPacker::new(),
            armed: None,
            arm_valid: Duration::from_secs(60),
            restart: || {},
            restarting: false,
            newest: None,
            state_file: std::path::PathBuf::new(),
        };
        assert!(!serving.matched.is_matched());

        match serving.answer(
            CommandLink::Spacecraft,
            &Command::QueryVersion(FixedQueryCommand::version(1)),
        ) {
            Telemetry::QueryVersion(t) => {
                assert_eq!(t.header.status, CommandStatus::Success);
                assert_eq!(t.version, flying().version);
            }
            other => panic!("answered {other:?}"),
        }
        match serving.answer(
            CommandLink::Spacecraft,
            &Command::QueryStatusVersion(FixedQueryCommand::status_version(2)),
        ) {
            Telemetry::QueryStatusVersion(t) => {
                assert_eq!(t.header.status, CommandStatus::Success);
                assert_eq!(t.status_version, StatusVersion::CURRENT as u16);
            }
            other => panic!("answered {other:?}"),
        }
    }

    /// QUERY_NODE says why a node nobody stopped is stopped: its thread
    /// could not be started. A node with its thread says nothing is wrong
    /// with it.
    #[test]
    fn query_node_says_a_node_is_without_its_thread() {
        use tcsprotocol::{NodeCommand, NodeId};
        let graph = two_nodes();
        let states = Arc::new(NodeStates::of(&graph).expect("states"));
        let (bench, _) = a_pass_answering(|_| Ok(()));
        let mut serving = Serving {
            states: states.clone(),
            bench,
            flying: flying(),
            beacon: None,
            log: TelemetryLog::disabled(),
            matched: Matched::at_a_start(),
            stopping: Arc::new(AtomicBool::new(false)),
            wakeup: Arc::new(Wakeup::new().expect("a wakeup")),
            malformed: Arc::new(AtomicU64::new(0)),
            answer: AnswerPacker::new(),
            armed: None,
            arm_valid: Duration::from_secs(60),
            restart: || {},
            restarting: false,
            newest: None,
            state_file: std::path::PathBuf::new(),
        };
        serving.matched.connected();
        let inside = states.named("inside").expect("the node");
        inside.set_threadless(true);
        inside.disable();

        let mut ask = |node: NodeId| match serving.answer(
            CommandLink::Device,
            &Command::QueryNode(NodeCommand::query(1, node)),
        ) {
            Telemetry::QueryNode(t) => t,
            other => panic!("answered {other:?}"),
        };
        let threadless = ask(inside.id());
        assert_eq!(threadless.header.status, CommandStatus::Success);
        assert!(!threadless.enabled);
        assert_eq!(threadless.thread, ErrorNumber::NoThread);

        let average = states.named("average").expect("the node").id();
        assert_eq!(ask(average).thread, ErrorNumber::NoError);
    }

    /// An arm lasts as long as the configuration's `restart_arm_valid` and
    /// no longer: within it a RESTART is taken, after it refused.
    ///
    /// Asked of the interpreter directly, with arms taken a known while ago,
    /// against a length the test chooses: a test that waited twenty minutes
    /// would not be run.
    #[test]
    fn an_arm_lasts_as_long_as_the_configuration_says() {
        let graph = two_nodes();
        let serving = |valid: Duration| {
            let (bench, _) = a_pass_answering(|_| Ok(()));
            Serving {
                states: Arc::new(NodeStates::of(&graph).expect("states")),
                bench,
                flying: flying(),
                beacon: None,
                log: TelemetryLog::disabled(),
                matched: Matched::at_a_start(),
                stopping: Arc::new(AtomicBool::new(false)),
                wakeup: Arc::new(Wakeup::new().expect("a wakeup")),
                malformed: Arc::new(AtomicU64::new(0)),
                answer: AnswerPacker::new(),
                armed: None,
                arm_valid: valid,
                restart: || {},
                restarting: false,
                newest: None,
                state_file: std::path::PathBuf::new(),
            }
        };
        let running = flying().digest;
        let restart = |serving: &mut Serving, ago: Duration| {
            let taken = Instant::now()
                .checked_sub(ago)
                .expect("a machine up longer than a few seconds");
            serving.armed = Some((ArmKey(7), running, taken));
            serving
                .answer(
                    CommandLink::Spacecraft,
                    &Command::Restart(tcsprotocol::RestartCommand::new(
                        1,
                        ArmKey(7),
                        running,
                    )),
                )
                .status()
        };

        // Two seconds ago, against an arm that lasts one: lapsed.
        let mut short = serving(Duration::from_secs(1));
        assert_eq!(
            restart(&mut short, Duration::from_secs(2)),
            CommandStatus::NotArmed
        );
        assert!(!short.restarting, "a lapsed arm restarts nothing");

        // The same two seconds, against one that lasts a minute: taken.
        let mut long = serving(Duration::from_secs(60));
        assert_eq!(
            restart(&mut long, Duration::from_secs(2)),
            CommandStatus::Success
        );
        assert!(long.restarting, "an arm within its time restarts");

        // A RESTART taken says in the state file that the next start is
        // commanded; one that cannot say it is refused, restarts nothing,
        // and leaves the arm for a RESTART that can.
        let dir = tempfile::tempdir().expect("a directory");
        let mut said = serving(Duration::from_secs(60));
        said.state_file = dir.path().join("tcspecial.state");
        assert_eq!(
            restart(&mut said, Duration::from_secs(2)),
            CommandStatus::Success
        );
        let kept =
            tcsos::fs::read_to_string(&said.state_file).expect("written");
        assert!(kept.contains("\nnext_start commanded\n"), "{kept}");

        let mut unsaid = serving(Duration::from_secs(60));
        unsaid.state_file = "/nonexistent/directory/tcspecial.state".into();
        assert_eq!(
            restart(&mut unsaid, Duration::from_secs(2)),
            CommandStatus::Failure
        );
        assert!(!unsaid.restarting, "nothing restarts");
        assert!(unsaid.armed.is_some(), "and the arm stands");

        // A RESTART_ARM sent again with the same key, as the ground sends a
        // command whose answer was lost, leaves the arm's time where it was;
        // one with another key replaces it.
        let arm = |serving: &mut Serving, sequence, key| {
            serving
                .answer(
                    CommandLink::Spacecraft,
                    &Command::RestartArm(tcsprotocol::RestartArmCommand::new(
                        sequence,
                        ArmKey(key),
                        running,
                    )),
                )
                .status()
        };
        let mut repeated = serving(Duration::from_secs(60));
        let taken = Instant::now()
            .checked_sub(Duration::from_secs(50))
            .expect("a machine up longer than a minute");
        repeated.armed = Some((ArmKey(7), running, taken));
        assert_eq!(arm(&mut repeated, 2, 7), CommandStatus::Success);
        assert_eq!(
            repeated.armed,
            Some((ArmKey(7), running, taken)),
            "a repeat changes nothing aboard"
        );
        assert_eq!(arm(&mut repeated, 3, 8), CommandStatus::Success);
        match repeated.armed {
            Some((ArmKey(8), _, now)) => {
                assert!(now.elapsed() < Duration::from_secs(10))
            }
            other => panic!("expected the new arm, got {other:?}"),
        }
    }
}
