//! Commands and answers, as they go on the link.
//!
//! What the MOC sends tcspecial and what tcspecial sends back, with no header:
//! a command is its opcode, its sequence and what it carries, and an answer the
//! opcode and sequence of the command it answers, a status, a time and what it
//! carries. The layouts are stated once, in XTCE: the fixed commands --
//! CONNECT, RESTART_ARM and RESTART -- in
//! `tcsprotocol/xtce/fixed-sha256.xtce`, and QUERY_VERSION and
//! QUERY_STATUS_VERSION in `tcsprotocol/xtce/fixed-queries.xtce`, whose
//! layouts never change, and every other command in
//! `tcsprotocol/xtce/link.xtce`. Each is packed and unpacked by the code
//! tcs-xtce generates from it, `fixed_sha256_packet.rs`,
//! `fixed_queries_packet.rs` and `link_packet.rs`, which allocates nothing. This module is the one place that turns those packets
//! into the [`Command`] and [`Telemetry`] the rest of the software works with,
//! and back:
//!
//! * [`Command::read`] and [`Telemetry::read`], which refuse a datagram whose
//!   opcode no command has or whose length is not exactly its opcode's
//!   layout's;
//! * [`CommandPacker`] and [`AnswerPacker`], which pack into a buffer they
//!   keep, so that a loop that sends allocates nothing.
//!
//! Which way a packet goes is said by who sends it and who receives it: the
//! vehicle reads only commands and a ground station only answers, so nothing
//! in a packet says which it is. A packet carries no CRC of its own: the
//! transport under it checks it, as UDP's checksum does on this link, and a
//! damaged datagram is refused there before it reaches this.
//!
//! It replaced CCSDS Space Packets, whose header said what the link already
//! did, and before them JSON. See "The link without a header" in
//! `docs/tcspecial-design.rst`.

use std::fmt;

use tcsxtce::packet::{
    self as pk, Codec, FixedBytes, FixedString, Packet, PacketError,
};

use crate::commands::{
    Attribute, Command, CommandHeader, CommandType, ConnectCommand,
    ConsolidatorCommand, FixedQueryCommand, NodeCommand, PingCommand,
    RestartArmCommand, RestartCommand, SetNodeCommand, StatusCommand,
    ThreadsCommand, Value,
};
use crate::config_digest::{ConfigDigest, ConfigVersion, DIGEST_BYTES};
use crate::consolidation::{
    ConsolidatorCounts, InputCounts, INPUTS_PER_ANSWER,
};
use crate::fixed_queries_packet as queries;
use crate::fixed_sha256_packet as fixed;
use crate::link_packet as packet;
use crate::status::{ErrorNumber, VehicleStatus};
use crate::telemetry::{
    ConnectTelemetry, NodeTelemetry, PingTelemetry, QueryConsolidatorTelemetry,
    QueryNodeSampleTelemetry, QueryNodeTelemetry, QueryStatusTelemetry,
    QueryStatusVersionTelemetry, QueryThreadsTelemetry, QueryVersionTelemetry,
    Reason, RestartArmTelemetry, RestartTelemetry, SetNodeTelemetry, Telemetry,
    TelemetryHeader, TelemetryType,
};
use crate::threads::{
    ProcessMemory, ThreadRole, ThreadStack, THREADS_PER_ANSWER,
};
use crate::types::{
    ArmKey, CommandStatus, DHSample, NodeCounts, NodeId, Timestamp,
    DH_SAMPLE_BYTES,
};

/// The larger of two lengths, for the constants below.
///
/// # Arguments
///
/// * `a` - One length.
/// * `b` - The other.
///
/// # Returns
///
/// Whichever is larger.
const fn larger(a: usize, b: usize) -> usize {
    if a > b {
        a
    } else {
        b
    }
}

/// The longest command there is, in bytes: a SET_NODE with the longest
/// attribute and value.
pub const COMMAND_BYTES: usize = larger(
    packet::TcsCommandKind::MAX_BYTES,
    larger(
        fixed::FixedCommandKind::MAX_BYTES,
        queries::FixedQueryKind::MAX_BYTES,
    ),
);

/// The longest answer there is, in bytes: a SET_NODE's with the longest
/// reason.
pub const ANSWER_BYTES: usize = larger(
    packet::AnswerLayoutKind::MAX_BYTES,
    larger(
        fixed::FixedAnswerKind::MAX_BYTES,
        queries::FixedQueryAnswerKind::MAX_BYTES,
    ),
);

/// Why a datagram is not a command or an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// It holds nothing, so not even an opcode.
    Empty,
    /// Its first byte is an opcode no command has.
    Opcode(u8),
    /// Its first byte is the opcode of a fixed command that was replaced,
    /// one of [`crate::commands::RETIRED_OPCODES`]: a CONNECT, RESTART_ARM
    /// or RESTART carrying a 128-bit checksum, from a build older than
    /// 2026-12-17.
    Retired(u8),
    /// It holds one packet of its opcode's layout and then more bytes, which
    /// no sender of these writes.
    Trailing { length: usize, packet: usize },
    /// It is not a packet of its opcode's layout: too short, or a field out
    /// of the layout's range.
    Packet(PacketError),
    /// It is a packet of the layout and says something the software cannot
    /// hold: an attribute that is not text, a sample longer than one is
    /// shown.
    Value(&'static str),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::Empty => write!(
                f,
                "an empty datagram, which holds no opcode: something other \
                 than tcspecial or its ground is sending here"
            ),
            LinkError::Opcode(opcode) => write!(
                f,
                "opcode {opcode:#04x}, which no command of this interface \
                 has: something other than tcspecial or its ground, or one \
                 built from another interface, is sending here"
            ),
            LinkError::Retired(opcode) => write!(
                f,
                "opcode {opcode:#04x}, a {} with a 128-bit checksum, which \
                 this build no longer reads: the sender was built before \
                 configurations were checksummed with SHA-256, on \
                 2026-12-17. Build the ground station, or the vehicle, from \
                 the same release as the other end",
                retired_name(*opcode)
            ),
            LinkError::Trailing { length, packet } => write!(
                f,
                "{length} bytes, where its opcode's layout is {packet}: \
                 something other than tcspecial or its ground, or one built \
                 from another interface, is sending here"
            ),
            LinkError::Packet(why) => write!(
                f,
                "not a packet of its opcode's layout ({why}): something \
                 other than tcspecial or its ground, or one built from \
                 another interface, is sending here"
            ),
            LinkError::Value(why) => write!(f, "a packet that says {why}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// Names the fixed command a retired opcode was.
///
/// # Arguments
///
/// * `opcode` - One of [`crate::commands::RETIRED_OPCODES`].
///
/// # Returns
///
/// The command's name, or "command" for any other opcode.
fn retired_name(opcode: u8) -> &'static str {
    match opcode {
        0x02 => "RESTART_ARM",
        0x03 => "RESTART",
        0x04 => "CONNECT",
        _ => "command",
    }
}

/// Says whether a kind is one of the two fixed queries, which
/// `xtce/fixed-queries.xtce` states, rather than one of the fixed commands
/// `xtce/fixed-sha256.xtce` states.
///
/// # Arguments
///
/// * `kind` - The kind the opcode names.
///
/// # Returns
///
/// `true` for QUERY_VERSION and QUERY_STATUS_VERSION.
fn is_fixed_query(kind: CommandType) -> bool {
    matches!(
        kind,
        CommandType::QueryVersion | CommandType::QueryStatusVersion
    )
}

/// Reads which command a datagram is, or answers, by its opcode. The kinds
/// [`CommandType::taken_unmatched`] names are the fixed commands, which
/// `xtce/fixed-sha256.xtce` and `xtce/fixed-queries.xtce` state; every other
/// opcode is read by `xtce/link.xtce`'s layouts.
///
/// # Arguments
///
/// * `datagram` - The datagram received.
///
/// # Returns
///
/// The kind of command the opcode names, whose
/// [`CommandType::taken_unmatched`] says which document's layout it has.
///
/// # Errors
///
/// [`LinkError::Empty`] for an empty datagram, [`LinkError::Retired`] for
/// the opcode of a fixed command that was replaced, and
/// [`LinkError::Opcode`] for any other opcode no command has.
fn opcode_of(datagram: &[u8]) -> Result<CommandType, LinkError> {
    let opcode = *datagram.first().ok_or(LinkError::Empty)?;
    if crate::commands::RETIRED_OPCODES.contains(&opcode) {
        return Err(LinkError::Retired(opcode));
    }
    CommandType::from_u8(opcode).ok_or(LinkError::Opcode(opcode))
}

/// Unpacks the one packet a datagram holds, as `P` unpacks it.
///
/// # Arguments
///
/// * `datagram` - The datagram received.
///
/// # Returns
///
/// The packet.
///
/// # Errors
///
/// [`LinkError::Packet`] if it does not start with a packet of the layout,
/// and [`LinkError::Trailing`] if there are bytes after the packet.
fn whole<P: Packet>(datagram: &[u8]) -> Result<P, LinkError> {
    let (read, used) = P::decode_prefix(datagram).map_err(LinkError::Packet)?;
    if used != datagram.len() {
        return Err(LinkError::Trailing {
            length: datagram.len(),
            packet: used,
        });
    }
    Ok(read)
}

/// Makes the header of a command read from the link.
///
/// # Arguments
///
/// * `sequence` - The command's sequence number.
/// * `cmd_type` - Which kind of command it is.
///
/// # Returns
///
/// The header.
fn header(sequence: u32, cmd_type: CommandType) -> CommandHeader {
    CommandHeader { sequence, cmd_type }
}

/// Reads a configuration's checksum from the field a fixed command or its
/// answer carries it in, which is exactly [`DIGEST_BYTES`] long.
///
/// # Arguments
///
/// * `bytes` - The field.
///
/// # Returns
///
/// The checksum.
fn digest_of(bytes: &[u8]) -> ConfigDigest {
    let mut digest = [0u8; DIGEST_BYTES];
    digest.copy_from_slice(bytes);
    ConfigDigest(digest)
}

/// Bytes into a buffer at least as long, which cannot fail.
fn fixed_bytes<const N: usize>(bytes: &[u8]) -> FixedBytes<N> {
    let mut out = FixedBytes::new();
    let _ = out.extend_from_slice(&bytes[..bytes.len().min(N)]);
    out
}

/// Text into a buffer at least as long as any the type allows, which cannot
/// fail either: the types it is called for are no longer than the buffers.
fn text<const N: usize>(said: &str) -> FixedString<N> {
    FixedString::try_from(said).unwrap_or_default()
}

impl Command {
    /// Reads the command a datagram holds.
    ///
    /// Allocates nothing: the packet is unpacked into fixed buffers, and the
    /// attribute and value of a SET_NODE are copied into the room the command
    /// holds for them.
    ///
    /// # Arguments
    ///
    /// * `datagram` - The datagram received.
    ///
    /// # Returns
    ///
    /// The command.
    ///
    /// # Errors
    ///
    /// What `opcode_of` and `whole` refuse -- an opcode no command has,
    /// or a length that is not exactly its layout's -- and
    /// [`LinkError::Value`] for a SET_NODE attribute or value too long for
    /// the command to hold.
    pub fn read(datagram: &[u8]) -> Result<Command, LinkError> {
        let kind = opcode_of(datagram)?;
        if is_fixed_query(kind) {
            use queries::FixedQueryKind as Q;
            return Ok(match whole::<Q>(datagram)? {
                Q::QueryVersion(p) => Command::QueryVersion(
                    FixedQueryCommand::version(p.sequence),
                ),
                Q::QueryStatusVersion(p) => Command::QueryStatusVersion(
                    FixedQueryCommand::status_version(p.sequence),
                ),
            });
        }
        if kind.taken_unmatched() {
            use fixed::FixedCommandKind as F;
            return Ok(match whole::<F>(datagram)? {
                F::RestartArm(p) => Command::RestartArm(RestartArmCommand {
                    header: header(p.sequence, CommandType::RestartArm),
                    arm_key: ArmKey(p.arm_key),
                    target: digest_of(&p.target),
                }),
                F::Restart(p) => Command::Restart(RestartCommand {
                    header: header(p.sequence, CommandType::Restart),
                    arm_key: ArmKey(p.arm_key),
                    target: digest_of(&p.target),
                }),
                F::Connect(p) => Command::Connect(ConnectCommand {
                    header: header(p.sequence, CommandType::Connect),
                    digest: digest_of(&p.checksum),
                }),
            });
        }
        use packet::TcsCommandKind as K;
        Ok(match whole::<K>(datagram)? {
            K::Ping(p) => Command::Ping(PingCommand {
                header: header(p.sequence, CommandType::Ping),
            }),
            K::StartNode(p) => Command::StartNode(NodeCommand {
                header: header(p.sequence, CommandType::StartNode),
                node: NodeId(p.node),
            }),
            K::StopNode(p) => Command::StopNode(NodeCommand {
                header: header(p.sequence, CommandType::StopNode),
                node: NodeId(p.node),
            }),
            K::QueryNode(p) => Command::QueryNode(NodeCommand {
                header: header(p.sequence, CommandType::QueryNode),
                node: NodeId(p.node),
            }),
            K::QueryNodeSample(p) => Command::QueryNodeSample(NodeCommand {
                header: header(p.sequence, CommandType::QueryNodeSample),
                node: NodeId(p.node),
            }),
            K::QueryThreads(p) => {
                Command::QueryThreads(ThreadsCommand::new(p.sequence, p.first))
            }
            K::QueryConsolidator(p) => Command::QueryConsolidator(
                ConsolidatorCommand::new(p.sequence, NodeId(p.node), p.first),
            ),
            K::QueryStatus(p) => {
                Command::QueryStatus(StatusCommand::new(p.sequence))
            }
            K::SetNode(p) => Command::SetNode(SetNodeCommand {
                header: header(p.sequence, CommandType::SetNode),
                node: NodeId(p.node),
                // Both fit: the XTCE's capacities are the command's.
                attribute: Attribute::of(&p.attribute)
                    .map_err(|_| LinkError::Value("an attribute too long"))?,
                value: Value::of(&p.value_)
                    .map_err(|_| LinkError::Value("a value too long"))?,
            }),
        })
    }

    /// This command as it goes on the link, in a vector of its own.
    ///
    /// For a command sent once, as a test sends one. Something that sends
    /// commands in a loop packs them with a [`CommandPacker`].
    pub fn to_bytes(&self) -> Vec<u8> {
        CommandPacker::new().pack(self).to_vec()
    }
}

/// Packs commands into a buffer it keeps, for a loop that sends them.
///
/// Two codecs, one for each document, each with a buffer of its own, made
/// when the packer is: packing allocates nothing after that.
pub struct CommandPacker {
    fixed: Codec,
    queries: Codec,
    ordinary: Codec,
}

impl CommandPacker {
    /// Makes a packer, with a buffer for the longest command of each
    /// document.
    ///
    /// # Returns
    ///
    /// The packer.
    pub fn new() -> Self {
        Self {
            fixed: Codec::for_packet::<fixed::FixedCommandKind>(),
            queries: Codec::for_packet::<queries::FixedQueryKind>(),
            ordinary: Codec::for_packet::<packet::TcsCommandKind>(),
        }
    }

    /// Packs a command, in the packer's own buffer.
    ///
    /// # Arguments
    ///
    /// * `command` - The command.
    ///
    /// # Returns
    ///
    /// Its bytes on the link, good until the next pack.
    pub fn pack(&mut self, command: &Command) -> &[u8] {
        use fixed::FixedCommandKind as F;
        use packet::TcsCommandKind as K;
        let sequence = command.sequence();
        let ordinary = match command {
            Command::RestartArm(c) => {
                return encoded(
                    &mut self.fixed,
                    &F::RestartArm(fixed::RestartArm {
                        sequence,
                        arm_key: c.arm_key.0,
                        target: fixed_bytes(&c.target.0),
                    }),
                )
            }
            Command::Restart(c) => {
                return encoded(
                    &mut self.fixed,
                    &F::Restart(fixed::Restart {
                        sequence,
                        arm_key: c.arm_key.0,
                        target: fixed_bytes(&c.target.0),
                    }),
                )
            }
            Command::Connect(c) => {
                return encoded(
                    &mut self.fixed,
                    &F::Connect(fixed::Connect {
                        sequence,
                        checksum: fixed_bytes(&c.digest.0),
                    }),
                )
            }
            Command::QueryVersion(_) => {
                return encoded(
                    &mut self.queries,
                    &queries::FixedQueryKind::QueryVersion(
                        queries::QueryVersion { sequence },
                    ),
                )
            }
            Command::QueryStatusVersion(_) => {
                return encoded(
                    &mut self.queries,
                    &queries::FixedQueryKind::QueryStatusVersion(
                        queries::QueryStatusVersion { sequence },
                    ),
                )
            }
            Command::Ping(_) => K::Ping(packet::Ping { sequence }),
            Command::StartNode(c) => K::StartNode(packet::StartNode {
                sequence,
                node: c.node.0,
            }),
            Command::StopNode(c) => K::StopNode(packet::StopNode {
                sequence,
                node: c.node.0,
            }),
            Command::QueryNode(c) => K::QueryNode(packet::QueryNode {
                sequence,
                node: c.node.0,
            }),
            Command::QueryNodeSample(c) => {
                K::QueryNodeSample(packet::QueryNodeSample {
                    sequence,
                    node: c.node.0,
                })
            }
            Command::SetNode(c) => K::SetNode(packet::SetNode {
                sequence,
                node: c.node.0,
                attribute: text(c.attribute.as_str()),
                value_: fixed_bytes(c.value.as_bytes()),
            }),
            Command::QueryThreads(c) => K::QueryThreads(packet::QueryThreads {
                sequence,
                first: c.first,
            }),
            Command::QueryConsolidator(c) => {
                K::QueryConsolidator(packet::QueryConsolidator {
                    sequence,
                    node: c.node.0,
                    first: c.first,
                })
            }
            Command::QueryStatus(_) => {
                K::QueryStatus(packet::QueryStatus { sequence })
            }
        };
        encoded(&mut self.ordinary, &ordinary)
    }
}

/// Packs `packet` with `codec`, into the codec's own buffer.
///
/// Every field of a command or an answer is in range by its own types -- an
/// attribute of at most 64 bytes, a value of at most 256, a reason of at
/// most 160 -- which are the layouts', so there is nothing one can hold
/// that does not pack.
///
/// # Arguments
///
/// * `codec`  - The codec of the document `packet` is stated in.
/// * `packet` - The generated packet.
///
/// # Returns
///
/// The packed bytes.
fn encoded<'a, P: Packet>(codec: &'a mut Codec, packet: &P) -> &'a [u8] {
    codec
        .encode(packet)
        .expect("every command and answer fits its layout")
}

impl Default for CommandPacker {
    fn default() -> Self {
        Self::new()
    }
}

/// Reads what a sample says, from the fields the link carries it in.
///
/// # Arguments
///
/// * `known` - Whether the sample's time is known.
/// * `time`  - Its time in microseconds, meaningless unless `known`.
/// * `len`   - How many of the bytes shown are the sample's.
/// * `total` - How many bytes the datum held, of which these are the first.
/// * `shown` - The bytes shown, at least [`DH_SAMPLE_BYTES`] of them.
///
/// # Returns
///
/// The sample.
///
/// # Errors
///
/// [`LinkError::Value`] when `len` is more than [`DH_SAMPLE_BYTES`].
///
/// # Panics
///
/// If `shown` is shorter than [`DH_SAMPLE_BYTES`], which the layout does
/// not allow.
fn sample_from(
    known: bool,
    time: u64,
    len: u8,
    total: u32,
    shown: &[u8],
) -> Result<DHSample, LinkError> {
    if usize::from(len) > DH_SAMPLE_BYTES {
        return Err(LinkError::Value("a sample longer than one is shown"));
    }
    let mut bytes = [0u8; DH_SAMPLE_BYTES];
    bytes.copy_from_slice(&shown[..DH_SAMPLE_BYTES]);
    Ok(DHSample {
        time: when_from(known, time),
        len,
        total,
        bytes,
    })
}

/// Gives a time that may not have happened as the link carries it.
///
/// # Arguments
///
/// * `time` - The time, or `None` where it has not happened.
///
/// # Returns
///
/// Whether it has happened, and when in microseconds, nought where it has
/// not.
fn when_of(time: Option<Timestamp>) -> (bool, u64) {
    match time {
        Some(time) => (true, time.micros),
        None => (false, 0),
    }
}

fn when_from(known: bool, micros: u64) -> Option<Timestamp> {
    known.then_some(Timestamp { micros })
}

/// Reads a status from its number on the link. A number this build does not
/// know is read as [`CommandStatus::Unknown`], not refused: see there.
fn status_from(raw: i64) -> CommandStatus {
    // The field is eight bits wide, so the number always fits.
    CommandStatus::of_number(raw as u8)
}

impl Telemetry {
    /// Reads the answer a datagram holds.
    ///
    /// # Arguments
    ///
    /// * `datagram` - The datagram received.
    ///
    /// # Returns
    ///
    /// The answer.
    ///
    /// # Errors
    ///
    /// What `opcode_of` and `whole` refuse -- an opcode no command has,
    /// or a length that is not exactly its layout's -- and a sample longer
    /// than one is shown.
    pub fn read(datagram: &[u8]) -> Result<Telemetry, LinkError> {
        // The header every answer starts with, from the fields every packet
        // has under the same names.
        macro_rules! head {
            ($p:expr, $kind:expr) => {
                TelemetryHeader {
                    sequence: $p.sequence,
                    tm_type: $kind,
                    status: status_from($p.status.0),
                    timestamp: Timestamp {
                        micros: $p.timestamp,
                    },
                }
            };
        }
        let kind = opcode_of(datagram)?;
        if is_fixed_query(kind) {
            use queries::FixedQueryAnswerKind as Q;
            return Ok(match whole::<Q>(datagram)? {
                Q::QueryVersionAnswer(p) => {
                    Telemetry::QueryVersion(QueryVersionTelemetry {
                        header: head!(p, TelemetryType::QueryVersion),
                        version: ConfigVersion {
                            major: p.major,
                            minor: p.minor,
                            patch: p.patch,
                        },
                    })
                }
                Q::QueryStatusVersionAnswer(p) => {
                    Telemetry::QueryStatusVersion(QueryStatusVersionTelemetry {
                        header: head!(p, TelemetryType::QueryStatusVersion),
                        status_version: p.status_version,
                    })
                }
            });
        }
        if kind.taken_unmatched() {
            use fixed::FixedAnswerKind as F;
            return Ok(match whole::<F>(datagram)? {
                F::RestartArmAnswer(p) => {
                    Telemetry::RestartArm(RestartArmTelemetry {
                        header: head!(p, TelemetryType::RestartArm),
                    })
                }
                F::RestartAnswer(p) => Telemetry::Restart(RestartTelemetry {
                    header: head!(p, TelemetryType::Restart),
                }),
                F::ConnectAnswer(p) => Telemetry::Connect(ConnectTelemetry {
                    header: head!(p, TelemetryType::Connect),
                    version: ConfigVersion {
                        major: p.major,
                        minor: p.minor,
                        patch: p.patch,
                    },
                    digest: digest_of(&p.running),
                    newest_taken: p.newest_taken,
                }),
            });
        }
        use packet::AnswerLayoutKind as K;
        Ok(match whole::<K>(datagram)? {
            K::PingAnswer(p) => Telemetry::Ping(PingTelemetry {
                header: head!(p, TelemetryType::Ping),
            }),
            K::StartNodeAnswer(p) => Telemetry::StartNode(NodeTelemetry {
                header: head!(p, TelemetryType::StartNode),
                node: NodeId(p.node),
            }),
            K::StopNodeAnswer(p) => Telemetry::StopNode(NodeTelemetry {
                header: head!(p, TelemetryType::StopNode),
                node: NodeId(p.node),
            }),
            K::SetNodeAnswer(p) => Telemetry::SetNode(SetNodeTelemetry {
                header: head!(p, TelemetryType::SetNode),
                node: NodeId(p.node),
                reason: Reason::of(&p.reason),
            }),
            K::QueryNodeAnswer(p) => Telemetry::QueryNode(QueryNodeTelemetry {
                header: head!(p, TelemetryType::QueryNode),
                node: NodeId(p.node),
                enabled: p.enabled,
                counts: NodeCounts {
                    taken_bytes: p.taken_bytes,
                    reads: p.reads,
                    reads_failed: p.reads_failed,
                    given_bytes: p.given_bytes,
                    writes: p.writes,
                    writes_failed: p.writes_failed,
                    dropped: p.dropped,
                    asks: p.asks,
                    asks_failed: p.asks_failed,
                    strangers: p.strangers,
                    last_moved: when_from(p.moved_known, p.last_moved),
                },
                thread: error_number_of(p.thread)?,
            }),
            K::QueryNodeSampleAnswer(p) => {
                Telemetry::QueryNodeSample(QueryNodeSampleTelemetry {
                    header: head!(p, TelemetryType::QueryNodeSample),
                    node: NodeId(p.node),
                    taken: sample_from(
                        p.taken_known,
                        p.taken_time,
                        p.taken_length,
                        p.taken_total,
                        &p.taken_bytes_shown,
                    )?,
                    given: sample_from(
                        p.given_known,
                        p.given_time,
                        p.given_length,
                        p.given_total,
                        &p.given_bytes_shown,
                    )?,
                })
            }
            K::QueryThreadsAnswer(p) => {
                let mut threads = [ThreadStack::default(); THREADS_PER_ANSWER];
                for (slot, thread) in threads.iter_mut().zip(p.threads.iter()) {
                    *slot = ThreadStack {
                        role: ThreadRole::from_u8(
                            u8::try_from(thread.role.0).map_err(|_| {
                                LinkError::Value("a thread's role")
                            })?,
                        ),
                        node: NodeId(thread.node),
                        stack: thread.stack_bytes,
                        deepest: thread.deepest_bytes,
                        built: thread.built_bytes,
                    };
                }
                Telemetry::QueryThreads(QueryThreadsTelemetry {
                    header: head!(p, TelemetryType::QueryThreads),
                    memory: ProcessMemory {
                        mapped: p.mapped_bytes,
                        resident: p.resident_bytes,
                        locked: p.locked_bytes,
                        lock_limit: p.lock_limit_bytes,
                        code: p.code_bytes,
                        libraries: p.library_bytes,
                        main_stack: p.main_stack_bytes,
                        heap_in_use: p.heap_in_use_bytes,
                        heap_free: p.heap_free_bytes,
                        large_blocks: p.large_block_bytes,
                    },
                    first: p.first_thread,
                    total: p.thread_total,
                    // The XTCE's capacity is THREADS_PER_ANSWER.
                    told: p.threads.len() as u8,
                    threads,
                })
            }
            K::QueryConsolidatorAnswer(p) => {
                let mut inputs = [InputCounts::default(); INPUTS_PER_ANSWER];
                for (slot, input) in inputs.iter_mut().zip(p.inputs.iter()) {
                    *slot = InputCounts {
                        held: input.times_held,
                        none: input.times_none,
                    };
                }
                Telemetry::QueryConsolidator(QueryConsolidatorTelemetry {
                    header: head!(p, TelemetryType::QueryConsolidator),
                    node: NodeId(p.node),
                    counts: ConsolidatorCounts {
                        sent: p.sent,
                        sent_all_new: p.sent_all_new,
                        sent_interval: p.sent_interval,
                        sent_moc: p.sent_moc,
                        refused: p.refused,
                    },
                    first: p.first_input,
                    total: p.input_total,
                    // The XTCE's capacity is INPUTS_PER_ANSWER.
                    told: p.inputs.len() as u8,
                    inputs,
                })
            }
            K::QueryStatusAnswer(p) => {
                Telemetry::QueryStatus(QueryStatusTelemetry {
                    header: head!(p, TelemetryType::QueryStatus),
                    status: VehicleStatus {
                        segsend: error_number_of(p.segsend)?,
                        signals: error_number_of(p.signals)?,
                        nodes: error_number_of(p.nodes)?,
                    },
                })
            }
        })
    }

    /// This answer as it goes on the link, in a vector of its own: for an
    /// answer sent once, as a test playing the vehicle sends one.
    pub fn to_bytes(&self) -> Vec<u8> {
        AnswerPacker::new().pack(self).to_vec()
    }
}

/// Packs answers into a buffer it keeps, for the command interpreter, which
/// answers every command it takes from its main loop.
///
/// Two codecs, one for each document, as [`CommandPacker`] has.
pub struct AnswerPacker {
    fixed: Codec,
    queries: Codec,
    ordinary: Codec,
}

impl AnswerPacker {
    /// Makes a packer, with a buffer for the longest answer of each
    /// document.
    ///
    /// # Returns
    ///
    /// The packer.
    pub fn new() -> Self {
        Self {
            fixed: Codec::for_packet::<fixed::FixedAnswerKind>(),
            queries: Codec::for_packet::<queries::FixedQueryAnswerKind>(),
            ordinary: Codec::for_packet::<packet::AnswerLayoutKind>(),
        }
    }

    /// Packs an answer, in the packer's own buffer.
    ///
    /// # Arguments
    ///
    /// * `answer` - The answer.
    ///
    /// # Returns
    ///
    /// Its bytes on the link, good until the next pack.
    pub fn pack(&mut self, answer: &Telemetry) -> &[u8] {
        use fixed::FixedAnswerKind as F;
        use packet::AnswerLayoutKind as K;
        // The four fields every answer starts with, in either document.
        macro_rules! fill {
            ($doc:ident, $ty:ident, $h:expr; $($field:ident: $value:expr),*
             $(,)?) => {
                $doc::$ty {
                    sequence: $h.sequence,
                    status: $doc::StatusType(i64::from($h.status.number())),
                    timestamp: $h.timestamp.micros,
                    $($field: $value,)*
                }
            };
        }
        let p = match answer {
            Telemetry::RestartArm(t) => {
                let p = F::RestartArmAnswer(fill!(
                    fixed,
                    RestartArmAnswer,
                    t.header;
                ));
                return encoded(&mut self.fixed, &p);
            }
            Telemetry::Restart(t) => {
                let p =
                    F::RestartAnswer(fill!(fixed, RestartAnswer, t.header;));
                return encoded(&mut self.fixed, &p);
            }
            Telemetry::Connect(t) => {
                let p = F::ConnectAnswer(fill!(
                    fixed,
                    ConnectAnswer,
                    t.header;
                        running: fixed_bytes(&t.digest.0),
                        major: t.version.major,
                        minor: t.version.minor,
                        patch: t.version.patch,
                        newest_taken: t.newest_taken,
                ));
                return encoded(&mut self.fixed, &p);
            }
            Telemetry::QueryVersion(t) => {
                let p =
                    queries::FixedQueryAnswerKind::QueryVersionAnswer(fill!(
                        queries,
                        QueryVersionAnswer,
                        t.header;
                            major: t.version.major,
                            minor: t.version.minor,
                            patch: t.version.patch,
                    ));
                return encoded(&mut self.queries, &p);
            }
            Telemetry::QueryStatusVersion(t) => {
                let p = queries::FixedQueryAnswerKind::QueryStatusVersionAnswer(
                    fill!(
                        queries,
                        QueryStatusVersionAnswer,
                        t.header;
                            status_version: t.status_version,
                    ),
                );
                return encoded(&mut self.queries, &p);
            }
            Telemetry::Ping(t) => {
                K::PingAnswer(fill!(packet, PingAnswer, t.header;))
            }
            Telemetry::StartNode(t) => K::StartNodeAnswer(fill!(
                packet,
                StartNodeAnswer,
                t.header; node: t.node.0
            )),
            Telemetry::StopNode(t) => K::StopNodeAnswer(fill!(
                packet,
                StopNodeAnswer,
                t.header; node: t.node.0
            )),
            Telemetry::SetNode(t) => K::SetNodeAnswer(fill!(
                packet,
                SetNodeAnswer,
                t.header;
                    node: t.node.0,
                    reason: text(t.reason.as_str()),
            )),
            Telemetry::QueryNode(t) => {
                let (moved_known, last_moved) = when_of(t.counts.last_moved);
                let c = &t.counts;
                K::QueryNodeAnswer(fill!(
                    packet,
                    QueryNodeAnswer,
                    t.header;
                        node: t.node.0,
                        enabled: t.enabled,
                        taken_bytes: c.taken_bytes,
                        reads: c.reads,
                        reads_failed: c.reads_failed,
                        given_bytes: c.given_bytes,
                        writes: c.writes,
                        writes_failed: c.writes_failed,
                        dropped: c.dropped,
                        asks: c.asks,
                        asks_failed: c.asks_failed,
                        strangers: c.strangers,
                        moved_known: moved_known,
                        last_moved: last_moved,
                        thread: packet::ErrorNumberType(i64::from(
                            t.thread.to_u16()
                        )),
                ))
            }
            Telemetry::QueryNodeSample(t) => {
                let (taken_known, taken_time) = when_of(t.taken.time);
                let (given_known, given_time) = when_of(t.given.time);
                K::QueryNodeSampleAnswer(fill!(
                    packet,
                    QueryNodeSampleAnswer,
                    t.header;
                        node: t.node.0,
                        taken_known: taken_known,
                        taken_time: taken_time,
                        taken_length: t.taken.len,
                        taken_total: t.taken.total,
                        taken_bytes_shown: fixed_bytes(&t.taken.bytes),
                        given_known: given_known,
                        given_time: given_time,
                        given_length: t.given.len,
                        given_total: t.given.total,
                        given_bytes_shown: fixed_bytes(&t.given.bytes),
                ))
            }
            Telemetry::QueryThreads(t) => {
                let mut threads = pk::FixedVec::new();
                for thread in t.told() {
                    // Never full: the XTCE's capacity is THREADS_PER_ANSWER.
                    let _ = threads.push(packet::ThreadType {
                        role: packet::ThreadRoleType(i64::from(
                            thread.role.to_u8(),
                        )),
                        node: thread.node.0,
                        stack_bytes: thread.stack,
                        deepest_bytes: thread.deepest,
                        built_bytes: thread.built,
                    });
                }
                K::QueryThreadsAnswer(fill!(
                    packet,
                    QueryThreadsAnswer,
                    t.header;
                        mapped_bytes: t.memory.mapped,
                        resident_bytes: t.memory.resident,
                        locked_bytes: t.memory.locked,
                        lock_limit_bytes: t.memory.lock_limit,
                        code_bytes: t.memory.code,
                        library_bytes: t.memory.libraries,
                        main_stack_bytes: t.memory.main_stack,
                        heap_in_use_bytes: t.memory.heap_in_use,
                        heap_free_bytes: t.memory.heap_free,
                        large_block_bytes: t.memory.large_blocks,
                        first_thread: t.first,
                        thread_total: t.total,
                        threads: threads,
                ))
            }
            Telemetry::QueryConsolidator(t) => {
                let mut inputs = pk::FixedVec::new();
                for input in t.told() {
                    // Never full: the XTCE's capacity is INPUTS_PER_ANSWER.
                    let _ = inputs.push(packet::InputCountsType {
                        times_held: input.held,
                        times_none: input.none,
                    });
                }
                let c = &t.counts;
                K::QueryConsolidatorAnswer(fill!(
                    packet,
                    QueryConsolidatorAnswer,
                    t.header;
                        node: t.node.0,
                        sent: c.sent,
                        sent_all_new: c.sent_all_new,
                        sent_interval: c.sent_interval,
                        sent_moc: c.sent_moc,
                        refused: c.refused,
                        first_input: t.first,
                        input_total: t.total,
                        inputs: inputs,
                ))
            }
            Telemetry::QueryStatus(t) => K::QueryStatusAnswer(fill!(
                packet,
                QueryStatusAnswer,
                t.header;
                    segsend: packet::ErrorNumberType(i64::from(
                        t.status.segsend.to_u16()
                    )),
                    signals: packet::ErrorNumberType(i64::from(
                        t.status.signals.to_u16()
                    )),
                    nodes: packet::ErrorNumberType(i64::from(
                        t.status.nodes.to_u16()
                    )),
            )),
        };
        encoded(&mut self.ordinary, &p)
    }
}

/// Reads an error number from an answer.
///
/// # Arguments
///
/// * `number` - The number as the generated code read it.
///
/// # Returns
///
/// The error number.
///
/// # Errors
///
/// [`LinkError::Value`] for a number no error has: one from a newer
/// vehicle than this build.
fn error_number_of(
    number: packet::ErrorNumberType,
) -> Result<ErrorNumber, LinkError> {
    u16::try_from(number.0)
        .ok()
        .and_then(ErrorNumber::from_u16)
        .ok_or(LinkError::Value("an error number"))
}

impl Default for AnswerPacker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tcs-xtce digest of `xtce/fixed.xtce`, which must never change.
    ///
    /// The fixed commands are what two ends that agree on nothing else still
    /// agree on, so a change to their document is a change to every ground
    /// station and every vehicle at once, including the ones already flying.
    /// A test that fails here is not a constant to update: the change to
    /// `fixed.xtce` is to be undone, and a new fixed command made instead,
    /// with an opcode of its own and a document of its own.
    ///
    /// It changed, deliberately, before the first release that is not a
    /// release candidate, when the beacon's layout was moved into it, to
    /// `47fa3ffd...`, and changed back when the beacon was moved out again,
    /// into `beacon.xtce`: it is what it was before either. From that
    /// release on it never changes. Its commands were replaced on 2026-12-17
    /// by [`FIXED_SHA256_DIGEST`]'s, and nothing is generated from it now,
    /// but it is kept as it was: it is where their opcodes are said to have
    /// been taken.
    const FIXED_DIGEST: &str = "87aa3a5da4546803bba49afe56c66ba8";

    /// The tcs-xtce digest of `xtce/fixed-sha256.xtce`, CONNECT's,
    /// RESTART_ARM's and RESTART's with a SHA-256 checksum since 2026-12-17,
    /// which must never change, for the reason [`FIXED_DIGEST`] must not.
    const FIXED_SHA256_DIGEST: &str = "a3493bc42253e43300148fb8ba733c77";

    /// The tcs-xtce digest of `xtce/fixed-queries.xtce`, QUERY_VERSION's
    /// and QUERY_STATUS_VERSION's, which must never change, for the reason
    /// [`FIXED_DIGEST`] must not: a station asks them of a vehicle it
    /// knows nothing else about.
    const FIXED_QUERIES_DIGEST: &str = "8987e6aa88e02c471c742b9191d8d7d8";

    /// The tcs-xtce digest of `xtce/beacon.xtce`, which changes only
    /// deliberately, for the reason [`FIXED_DIGEST`] must not change at all:
    /// every ground station reads the beacon of every vehicle.
    ///
    /// It changed once, deliberately, on 2026-11-15, from `36c964e1...`,
    /// when the link digest was added before the interface's: no other
    /// field could carry to a station that only listens whether the vehicle
    /// worked its configuration out as the station did. It changed again,
    /// as deliberately, on 2026-11-18, from `6d8f5990...`, when the flight
    /// check was added after the restart flag: whether test code is in the
    /// run must be said in every beacon, since any one packet can be lost,
    /// and no other field could say it. It changed again, as deliberately,
    /// on 2026-12-07, from `11e3c122...`, when the memory flag and the
    /// status flag were added after the flight check: a vehicle that could
    /// not lock its memory runs on, and one with something wrong in its
    /// status asks the ground to ask, and each must be said in every beacon
    /// for the same reason. It changed again, as deliberately, on
    /// 2026-12-17, from `e1b49528...`, when the configuration's digest and
    /// the link digest became SHA-256s of sixty-four hex digits, where they
    /// had been MD5s of thirty-two. A test that fails here is a change to
    /// undo unless it is as deliberate, and says so here.
    const BEACON_DIGEST: &str = "1dea2221c1b1c6a02c7a8c2fc515eec6";

    /// Makes one command of every kind, and a SET_NODE as long as one can be.
    ///
    /// # Returns
    ///
    /// The commands.
    fn every_command() -> Vec<Command> {
        vec![
            Command::Ping(PingCommand::new(1)),
            Command::Connect(ConnectCommand::new(
                2,
                ConfigDigest([0x5a; DIGEST_BYTES]),
            )),
            Command::QueryVersion(FixedQueryCommand::version(21)),
            Command::QueryStatusVersion(FixedQueryCommand::status_version(22)),
            Command::RestartArm(RestartArmCommand::new(
                3,
                ArmKey(0x1234),
                ConfigDigest([0x11; DIGEST_BYTES]),
            )),
            Command::Restart(RestartCommand::new(
                4,
                ArmKey(0x1234),
                ConfigDigest([0x22; DIGEST_BYTES]),
            )),
            Command::StartNode(NodeCommand::start(6, NodeId(7))),
            Command::StopNode(NodeCommand::stop(7, NodeId(7))),
            Command::QueryNode(NodeCommand::query(8, NodeId(7))),
            Command::QueryNodeSample(NodeCommand::query_sample(9, NodeId(7))),
            Command::QueryThreads(ThreadsCommand::new(10, 33)),
            Command::QueryConsolidator(ConsolidatorCommand::new(
                11,
                NodeId(7),
                64,
            )),
            Command::QueryStatus(StatusCommand::new(12)),
            Command::SetNode(
                SetNodeCommand::new(10, NodeId(7), "setpoint", b"295.0")
                    .expect("it fits"),
            ),
            Command::SetNode(
                SetNodeCommand::new(
                    0x0004_0001,
                    NodeId(u32::MAX),
                    &"a".repeat(crate::ATTRIBUTE_BYTES),
                    &[0xff; crate::VALUE_BYTES],
                )
                .expect("the longest fits"),
            ),
        ]
    }

    /// Makes answers of every kind, with every field given a value.
    ///
    /// # Returns
    ///
    /// The answers.
    fn every_answer() -> Vec<Telemetry> {
        let mut taken = DHSample::new();
        taken.record(b"hello, world");
        taken.time = Some(Timestamp { micros: 1_234_567 });
        let counts = NodeCounts {
            taken_bytes: 1,
            reads: 2,
            reads_failed: 3,
            given_bytes: 4,
            writes: 5,
            writes_failed: 6,
            dropped: 7,
            asks: 8,
            asks_failed: 9,
            strangers: 10,
            last_moved: Some(Timestamp::CLOCK_FAULT),
        };
        vec![
            Telemetry::Ping(PingTelemetry::new(1, CommandStatus::Success)),
            Telemetry::Connect(ConnectTelemetry::new(
                2,
                ConfigVersion::of_this_build(),
                ConfigDigest([0xa5; DIGEST_BYTES]),
                0x0102_0304,
            )),
            Telemetry::QueryVersion(QueryVersionTelemetry::new(
                21,
                CommandStatus::Success,
                ConfigVersion {
                    major: 1,
                    minor: 2,
                    patch: 3,
                },
            )),
            Telemetry::QueryStatusVersion(QueryStatusVersionTelemetry::new(
                22,
                CommandStatus::Success,
                0x0102,
            )),
            Telemetry::RestartArm(RestartArmTelemetry::new(
                3,
                CommandStatus::Success,
            )),
            Telemetry::Restart(RestartTelemetry::new(
                4,
                CommandStatus::NotArmed,
            )),
            Telemetry::Restart(RestartTelemetry::new(
                5,
                CommandStatus::Timeout,
            )),
            Telemetry::RestartArm(RestartArmTelemetry::new(
                12,
                CommandStatus::NotFound,
            )),
            Telemetry::Ping(PingTelemetry::new(13, CommandStatus::Unmatched)),
            Telemetry::StartNode(NodeTelemetry::started(
                6,
                CommandStatus::Success,
                NodeId(7),
            )),
            Telemetry::StopNode(NodeTelemetry::stopped(
                7,
                CommandStatus::NotFound,
                NodeId(70),
            )),
            Telemetry::SetNode(
                SetNodeTelemetry::new(
                    8,
                    CommandStatus::InvalidParameter,
                    NodeId(7),
                )
                .because(Reason::of(&"no binding".repeat(16))),
            ),
            Telemetry::QueryNode(QueryNodeTelemetry::new(
                9,
                CommandStatus::Success,
                NodeId(7),
                true,
                counts,
            )),
            Telemetry::QueryNode(QueryNodeTelemetry::refused(
                10,
                CommandStatus::Stale,
                NodeId(7),
            )),
            // A node left disabled because its thread could not be started.
            Telemetry::QueryNode(
                QueryNodeTelemetry::new(
                    9,
                    CommandStatus::Success,
                    NodeId(7),
                    false,
                    counts,
                )
                .with_thread(ErrorNumber::NoThread),
            ),
            Telemetry::QueryNodeSample(QueryNodeSampleTelemetry::new(
                11,
                CommandStatus::Success,
                NodeId(7),
                taken,
                DHSample::new(),
            )),
            // None told, some, and as many as an answer holds, the last
            // with a role a later build might give.
            Telemetry::QueryThreads(
                QueryThreadsTelemetry::new(14, CommandStatus::Success, 40)
                    .tell(40, 0),
            ),
            Telemetry::QueryThreads(threads_told(15, 2)),
            Telemetry::QueryThreads(threads_told(16, THREADS_PER_ANSWER)),
            // And of a consolidator's inputs: none told, some, and as many
            // as an answer holds.
            Telemetry::QueryConsolidator(inputs_told(17, 0)),
            Telemetry::QueryConsolidator(inputs_told(18, 3)),
            Telemetry::QueryConsolidator(inputs_told(19, INPUTS_PER_ANSWER)),
            // And the vehicle's status, with nothing wrong and with each
            // error number.
            Telemetry::QueryStatus(QueryStatusTelemetry::new(
                20,
                CommandStatus::Success,
                VehicleStatus::default(),
            )),
        ]
        .into_iter()
        .chain(ErrorNumber::ALL.into_iter().flat_map(|number| {
            // Each number in each place, the others nought, so that a field
            // read from another's place shows.
            [
                VehicleStatus {
                    segsend: number,
                    ..VehicleStatus::default()
                },
                VehicleStatus {
                    signals: number,
                    ..VehicleStatus::default()
                },
                VehicleStatus {
                    nodes: number,
                    ..VehicleStatus::default()
                },
            ]
            .map(|status| {
                Telemetry::QueryStatus(QueryStatusTelemetry::new(
                    21,
                    CommandStatus::Success,
                    status,
                ))
            })
        }))
        .collect()
    }

    /// Each error number has the number `link.xtce` gives it, so that the
    /// two cannot come to differ.
    #[test]
    fn every_error_number_has_the_number_the_xtce_gives_it() {
        use packet::ErrorNumberType as X;
        for (number, xtce) in [
            (ErrorNumber::NoError, X::NO_ERROR),
            (ErrorNumber::NotFound, X::NOT_FOUND),
            (ErrorNumber::NotExecutable, X::NOT_EXECUTABLE),
            (ErrorNumber::NotStarted, X::NOT_STARTED),
            (ErrorNumber::Stopped, X::STOPPED),
            (ErrorNumber::NoThread, X::NO_THREAD),
        ] {
            assert_eq!(i64::from(number.to_u16()), xtce.0, "{number:?}");
            assert_eq!(xtce.label(), Some(number.name()), "{number:?}");
        }
        assert_eq!(ErrorNumber::ALL.len(), 6, "each is listed above");
    }

    /// An answer to QUERY_CONSOLIDATOR telling of `told` inputs, each
    /// unlike the others, and every count unlike every other.
    ///
    /// # Arguments
    ///
    /// * `sequence` - The sequence number of the command it answers.
    /// * `told`     - How many inputs it tells of.
    ///
    /// # Returns
    ///
    /// The answer.
    fn inputs_told(sequence: u32, told: usize) -> QueryConsolidatorTelemetry {
        let mut answer = QueryConsolidatorTelemetry::new(
            sequence,
            CommandStatus::Success,
            NodeId(9),
            2,
        );
        answer.counts = ConsolidatorCounts {
            sent: 1_000 + told as u64,
            sent_all_new: 400,
            sent_interval: 500,
            sent_moc: 101,
            refused: u64::MAX,
        };
        for (at, input) in answer.inputs[..told].iter_mut().enumerate() {
            *input = InputCounts {
                held: 10 + at as u64,
                none: 1 << (at + 20),
            };
        }
        answer.tell(2 + told + 5, told)
    }

    /// Each thread role has the number `link.xtce` gives it, so that the
    /// two cannot come to differ.
    #[test]
    fn every_thread_role_has_the_number_the_xtce_gives_it() {
        use packet::ThreadRoleType as X;
        for (role, xtce) in [
            (ThreadRole::Main, X::MAIN),
            (ThreadRole::Signals, X::SIGNALS),
            (ThreadRole::Commands, X::COMMANDS),
            (ThreadRole::Beacons, X::BEACONS),
            (ThreadRole::Segsend, X::SEGSEND),
            (ThreadRole::Node, X::NODE),
            (ThreadRole::GroundLink, X::GROUND_LINK),
        ] {
            assert_eq!(i64::from(role.to_u8()), xtce.0, "{role:?}");
        }
    }

    /// An answer to QUERY_THREADS telling of `told` threads, each unlike
    /// the others.
    ///
    /// # Arguments
    ///
    /// * `sequence` - The sequence number of the command it answers.
    /// * `told`     - How many threads it tells of.
    ///
    /// # Returns
    ///
    /// The answer.
    fn threads_told(sequence: u32, told: usize) -> QueryThreadsTelemetry {
        let mut answer =
            QueryThreadsTelemetry::new(sequence, CommandStatus::Success, 3);
        answer.memory = ProcessMemory {
            mapped: 9_000_000 + told as u64,
            resident: 7_000_000,
            locked: 0,
            lock_limit: crate::threads::UNLIMITED,
            code: 2_000_000,
            libraries: 2_500_000,
            main_stack: 135_168,
            heap_in_use: 1_000_000 + told as u64,
            heap_free: 120_000,
            large_blocks: 266_240,
        };
        for (at, thread) in answer.threads[..told].iter_mut().enumerate() {
            *thread = ThreadStack {
                role: ThreadRole::from_u8(at as u8 % 8),
                node: NodeId(at as u32 * 3),
                stack: 65_536 + at as u32,
                deepest: 1_000 + at as u32 * 7,
                built: 40_000 + at as u32 * 11,
            };
        }
        answer.tell(3 + told + 1, told)
    }

    #[test]
    fn every_command_reads_back_as_itself() {
        for command in every_command() {
            let packed = command.to_bytes();
            assert!(packed.len() <= COMMAND_BYTES);
            assert_eq!(Command::read(&packed), Ok(command.clone()));
        }
    }

    #[test]
    fn every_answer_reads_back_as_itself() {
        for answer in every_answer() {
            let packed = answer.to_bytes();
            assert!(packed.len() <= ANSWER_BYTES);
            assert_eq!(Telemetry::read(&packed), Ok(answer.clone()));
        }
    }

    /// The tcs-xtce digest of one of the documents in `xtce/`, in hex.
    ///
    /// # Arguments
    ///
    /// * `name` - The document's file name.
    ///
    /// # Returns
    ///
    /// Its digest.
    fn digest_of_document(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("xtce")
            .join(name);
        let digest = tcsxtce_parse::digest::digest_files_bytes(&[path])
            .expect("the document digests");
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The fixed commands' document is the one their layouts are pinned
    /// by: see [`FIXED_DIGEST`].
    #[test]
    fn the_fixed_commands_document_never_changes() {
        assert_eq!(
            digest_of_document("fixed.xtce"),
            FIXED_DIGEST,
            "tcsprotocol/xtce/fixed.xtce has changed, and it must never \
             change: \
             the layouts of CONNECT, RESTART_ARM and RESTART are what every \
             ground station and every vehicle agree on whatever else they \
             run. Undo the change, and make a new fixed \
             command, with an opcode of its own from 0x00 to 0x0F, in a \
             document of its own"
        );
    }

    /// The fixed queries' document is pinned as the fixed commands' is: see
    /// [`FIXED_QUERIES_DIGEST`].
    #[test]
    fn the_fixed_queries_document_never_changes() {
        assert_eq!(
            digest_of_document("fixed-queries.xtce"),
            FIXED_QUERIES_DIGEST,
            "tcsprotocol/xtce/fixed-queries.xtce has changed, and it must \
             never change: the layouts of QUERY_VERSION and \
             QUERY_STATUS_VERSION are what a ground station asks of a vehicle \
             it knows nothing else about. Undo the change, and make a new \
             fixed command, with an opcode of its own from 0x00 to 0x0F, in a \
             document of its own"
        );
    }

    /// The fixed commands' document of 2026-12-17 is the one their layouts
    /// are pinned by: see [`FIXED_SHA256_DIGEST`].
    #[test]
    fn the_sha256_fixed_commands_document_never_changes() {
        assert_eq!(
            digest_of_document("fixed-sha256.xtce"),
            FIXED_SHA256_DIGEST,
            "tcsprotocol/xtce/fixed-sha256.xtce has changed, and it must \
             never change: the layouts of CONNECT, RESTART_ARM and RESTART \
             are what two ends that agree on nothing else still agree on. \
             Undo the change, and make a new fixed command, with an opcode \
             of its own from 0x00 to 0x0F, in a document of its own"
        );
    }

    /// The beacon's document is the one its layout is pinned by: see
    /// [`BEACON_DIGEST`].
    #[test]
    fn the_beacon_document_changes_only_deliberately() {
        assert_eq!(
            digest_of_document("beacon.xtce"),
            BEACON_DIGEST,
            "tcsprotocol/xtce/beacon.xtce has changed: the beacon's layout is \
             what every ground station reads of every vehicle, whatever else \
             either runs. Undo the change, or, where it is meant, pin the new \
             digest in BEACON_DIGEST and say there why"
        );
    }

    /// Each fixed command and answer is exactly the bytes the design's
    /// table gives, most significant byte first, with no header.
    #[test]
    fn the_fixed_commands_are_laid_out_as_the_table_says() {
        let target = ConfigDigest(core::array::from_fn(|i| 0xa0 + i as u8));
        let arm = Command::RestartArm(RestartArmCommand::new(
            0x0102_0304,
            ArmKey(0x1122_3344_5566_7788),
            target,
        ))
        .to_bytes();
        let mut want = vec![0x07, 0x01, 0x02, 0x03, 0x04];
        want.extend([0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
        want.extend(target.0);
        assert_eq!(arm, want, "RESTART_ARM: opcode, sequence, key, target");
        assert_eq!(arm.len(), 45);

        let restart = Command::Restart(RestartCommand::new(
            0x0102_0304,
            ArmKey(0x1122_3344_5566_7788),
            target,
        ))
        .to_bytes();
        want[0] = 0x08;
        assert_eq!(restart, want, "RESTART: as RESTART_ARM, opcode 0x08");

        let connect =
            Command::Connect(ConnectCommand::new(7, target)).to_bytes();
        let mut want = vec![0x09, 0, 0, 0, 7];
        want.extend(target.0);
        assert_eq!(connect, want, "CONNECT: opcode, sequence, checksum");
        assert_eq!(connect.len(), 37);

        let mut answer = ConnectTelemetry::new(
            7,
            ConfigVersion {
                major: 1,
                minor: 2,
                patch: 3,
            },
            target,
            0x0a0b_0c0d,
        );
        answer.header.timestamp = Timestamp { micros: 0x0102 };
        let packed = Telemetry::Connect(answer).to_bytes();
        let mut want = vec![0x09, 0, 0, 0, 7, 0];
        want.extend([0, 0, 0, 0, 0, 0, 0x01, 0x02]);
        want.extend(target.0);
        want.extend([1, 2, 3, 0x0a, 0x0b, 0x0c, 0x0d]);
        assert_eq!(
            packed, want,
            "CONNECT's answer: opcode, sequence, status, time, running \
             checksum, build version, newest sequence taken"
        );
        assert_eq!(packed.len(), 53);

        for (answer, opcode) in [
            (
                Telemetry::RestartArm(RestartArmTelemetry::new(
                    9,
                    CommandStatus::NotFound,
                )),
                0x07,
            ),
            (
                Telemetry::Restart(RestartTelemetry::new(
                    9,
                    CommandStatus::NotFound,
                )),
                0x08,
            ),
        ] {
            let packed = answer.to_bytes();
            assert_eq!(packed.len(), 14, "{answer:?}");
            assert_eq!(&packed[..6], &[opcode, 0, 0, 0, 9, 5], "{answer:?}");
        }
    }

    /// An ordinary command and answer have no header either: the opcode,
    /// the sequence and what they carry, and for an answer the status and
    /// the time between.
    #[test]
    fn an_ordinary_command_and_answer_have_no_header() {
        let packed =
            Command::StartNode(NodeCommand::start(0x0102_0304, NodeId(7)))
                .to_bytes();
        assert_eq!(packed, vec![0x30, 1, 2, 3, 4, 0, 0, 0, 7]);

        let mut ping = PingTelemetry::new(7, CommandStatus::NotArmed);
        ping.header.timestamp = Timestamp { micros: 0x0102 };
        let packed = Telemetry::Ping(ping).to_bytes();
        assert_eq!(
            packed,
            vec![0x01, 0, 0, 0, 7, 0x04, 0, 0, 0, 0, 0, 0, 0x01, 0x02]
        );
    }

    /// A datagram is taken only if its length is exactly what its opcode's
    /// layout gives, and only with an opcode a command has: one too short,
    /// one too long and one of an unknown opcode are all refused, commands
    /// and answers alike.
    #[test]
    fn a_datagram_of_the_wrong_length_or_opcode_is_refused() {
        for command in every_command() {
            let good = command.to_bytes();
            let mut long = good.clone();
            long.push(0);
            assert!(Command::read(&long).is_err(), "{command:?} and a byte");
            assert!(
                Command::read(&good[..good.len() - 1]).is_err(),
                "{command:?} a byte short"
            );
        }
        for answer in every_answer() {
            let good = answer.to_bytes();
            let mut long = good.clone();
            long.push(0);
            assert!(Telemetry::read(&long).is_err(), "{answer:?} and a byte");
            assert!(
                Telemetry::read(&good[..good.len() - 1]).is_err(),
                "{answer:?} a byte short"
            );
        }
        assert_eq!(Command::read(b""), Err(LinkError::Empty));
        assert_eq!(Telemetry::read(b""), Err(LinkError::Empty));
        for opcode in [0x00, 0x0a, 0x0f, 0x20, 0x81, 0x84, 0xff] {
            let datagram = [opcode, 0, 0, 0, 1];
            assert_eq!(
                Command::read(&datagram),
                Err(LinkError::Opcode(opcode)),
                "{opcode:#04x}"
            );
        }
    }

    /// A fixed command that was replaced is refused by its opcode, as a
    /// command and as an answer, with a refusal that says what it was and
    /// what to do: the CONNECT, RESTART_ARM and RESTART of `fixed.xtce`, as
    /// a build from before 2026-12-17 sends them, whole.
    #[test]
    fn a_retired_fixed_command_is_refused_saying_so() {
        // RESTART_ARM and RESTART: opcode, sequence, key, a 16-byte target.
        let mut arm = vec![0x02, 0, 0, 0, 1];
        arm.extend([0x11; 8]);
        arm.extend([0x22; 16]);
        let mut restart = arm.clone();
        restart[0] = 0x03;
        // CONNECT: opcode, sequence, a 16-byte checksum.
        let mut connect = vec![0x04, 0, 0, 0, 1];
        connect.extend([0x33; 16]);
        for (datagram, name) in [
            (arm, "RESTART_ARM"),
            (restart, "RESTART"),
            (connect, "CONNECT"),
        ] {
            let opcode = datagram[0];
            let refused = Command::read(&datagram);
            assert_eq!(refused, Err(LinkError::Retired(opcode)), "{name}");
            assert_eq!(
                Telemetry::read(&datagram),
                Err(LinkError::Retired(opcode)),
                "{name}"
            );
            let said = refused.unwrap_err().to_string();
            assert!(said.contains(name), "{said}");
            assert!(said.contains("SHA-256"), "{said}");
        }
    }

    /// A status this build does not know is read as one, with its number,
    /// rather than refusing the answer: a vehicle of a later build may add
    /// one. It is a refusal, and says its number.
    #[test]
    fn a_status_this_build_does_not_know_is_read_with_its_number() {
        for answer in [
            Telemetry::Ping(PingTelemetry::new(3, CommandStatus::Success)),
            Telemetry::Connect(ConnectTelemetry::new(
                3,
                ConfigVersion::of_this_build(),
                ConfigDigest([1; DIGEST_BYTES]),
                3,
            )),
        ] {
            let mut packed = answer.to_bytes();
            packed[5] = 42;
            let read = Telemetry::read(&packed).expect("it is still an answer");
            assert_eq!(read.status(), CommandStatus::Unknown(42));
            assert!(!read.status().is_success());
            let said = read.status().to_string();
            assert!(said.contains("refused"), "{said}");
            assert!(said.contains("42"), "{said}");
            // And it goes back on the link as the number it came as.
            assert_eq!(read.to_bytes()[5], 42);
        }
    }

    /// The status numbers are the XTCE's, in both documents.
    #[test]
    fn the_status_numbers_are_the_documents() {
        for (status, link, fixed) in [
            (
                CommandStatus::Success,
                packet::StatusType::SUCCESS,
                Some(fixed::StatusType::SUCCESS),
            ),
            (
                CommandStatus::Failure,
                packet::StatusType::FAILURE,
                Some(fixed::StatusType::FAILURE),
            ),
            (
                CommandStatus::InvalidCommand,
                packet::StatusType::INVALID_COMMAND,
                Some(fixed::StatusType::INVALID_COMMAND),
            ),
            (
                CommandStatus::InvalidParameter,
                packet::StatusType::INVALID_PARAMETER,
                Some(fixed::StatusType::INVALID_PARAMETER),
            ),
            (
                CommandStatus::NotArmed,
                packet::StatusType::NOT_ARMED,
                Some(fixed::StatusType::NOT_ARMED),
            ),
            (
                CommandStatus::NotFound,
                packet::StatusType::NOT_FOUND,
                Some(fixed::StatusType::NOT_FOUND),
            ),
            (
                CommandStatus::AlreadyExists,
                packet::StatusType::ALREADY_EXISTS,
                None,
            ),
            (CommandStatus::Timeout, packet::StatusType::TIMEOUT, None),
            (
                CommandStatus::Stale,
                packet::StatusType::STALE,
                Some(fixed::StatusType::STALE),
            ),
            (
                CommandStatus::Unmatched,
                packet::StatusType::UNMATCHED,
                Some(fixed::StatusType::UNMATCHED),
            ),
        ] {
            assert_eq!(i64::from(status.number()), link.0, "{status:?}");
            if let Some(fixed) = fixed {
                assert_eq!(i64::from(status.number()), fixed.0, "{status:?}");
            }
            assert_eq!(CommandStatus::of_number(status.number()), status);
        }
    }

    /// A reason cut to fit reads back as the text it was cut to, and with
    /// the mark it ends in.
    #[test]
    fn a_cut_reason_reads_back_as_what_was_sent() {
        let sent = SetNodeTelemetry::new(
            8,
            CommandStatus::InvalidParameter,
            NodeId(7),
        )
        .because(Reason::of(&"no binding, ".repeat(20)));
        let packed = Telemetry::SetNode(sent).to_bytes();
        let Ok(Telemetry::SetNode(read)) = Telemetry::read(&packed) else {
            panic!("it reads back");
        };
        assert_eq!(read.reason.as_str(), sent.reason.as_str());
        assert!(read.reason.as_str().ends_with("..."));
    }

    /// The opcode on the link is the one `CommandType` names, for a command
    /// and for its answer alike: the tables those keep are held to the XTCE
    /// here, which is the one statement of what goes on the link.
    #[test]
    fn the_opcodes_are_the_tables_numbers() {
        for command in every_command() {
            assert_eq!(
                command.to_bytes()[0],
                command.cmd_type().to_u8(),
                "{:?}",
                command.cmd_type()
            );
        }
        for answer in every_answer() {
            assert_eq!(
                answer.to_bytes()[0],
                answer.tm_type().to_u8(),
                "{:?}",
                answer.tm_type()
            );
            assert_eq!(
                TelemetryType::from_u8(answer.tm_type().to_u8()),
                Some(answer.tm_type())
            );
        }
    }

    /// One packer packs command after command into the one buffer.
    #[test]
    fn one_packer_packs_command_after_command_in_the_one_buffer() {
        let mut packer = CommandPacker::new();
        let first = packer.pack(&Command::Ping(PingCommand::new(1))).as_ptr();
        let set = Command::SetNode(
            SetNodeCommand::new(2, NodeId(0), "setpoint", b"280.0")
                .expect("it fits"),
        );
        let second = packer.pack(&set);
        assert_eq!(second.as_ptr(), first);
        assert_eq!(Command::read(second), Ok(set));
    }
}
