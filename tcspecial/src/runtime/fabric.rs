//! Moving bytes along the links.
//!
//! The routing says where a node's output goes and the schedule says when a
//! group is read; this is what does it. One method of consequence --
//! [`Fabric::deliver`] -- which takes what a node produced and hands it to
//! every place the configuration says it goes.
//!
//! # A thread per node
//!
//! Every node has a thread of its own, made when the node is first held, and
//! a pass is a run of stages: the reads of a group, then a wave of deliveries,
//! then the next wave. Every operation of a stage runs at once, each on its
//! node's thread, and the stage ends when the last of them has -- so a slow
//! device holds up nothing but itself, and three sensors of a group are read
//! at one moment rather than at three. See [`Worker`] for why a thread per
//! node rather than a thread per operation or a pool.
//!
//! A device's link to the ground is the exception: it has no thread, and the
//! conductor does its part of a stage itself, while the nodes' threads do
//! theirs. All it does is hand a datum to a socket or a software bus, which
//! never waits on a device, and a thread for it was a stack locked into RAM
//! for every source the ground hears from: six of the 23 node threads
//! lander-a had.
//! See [`Worker::threaded`].
//!
//! # Waiting for a device
//!
//! The thread of a device that sends on its own, in no group, does one thing
//! more: between jobs it sleeps until the device has something to be read,
//! says so, and wakes the conductor, which reads the node in the pass it then
//! makes. So nothing looks at a device to see whether it has sent anything:
//! a vehicle whose devices are quiet sleeps, and what one sends is read as
//! it comes. A device sending faster than it can be read has one datum read
//! each pass, beside every other device's, and the kernel shares the
//! processor between the threads. See [`Fabric::wait_for`].
//!
//! What a node *is* is deliberately a trait here rather than an endpoint. The
//! flight-side nodes are endpoints and plug straight in, but a fabric that
//! could only hold endpoints could only be tested with real ones -- a bus, a
//! socket, a chip -- and the behaviour worth testing is the fabric's: that a
//! fan-out reaches all three destinations, that a named input arrives as
//! itself, that a node refusing a datum does not stop the others getting
//! theirs. With a trait those are tests against a recording node and no
//! hardware at all.
//!
//! # Which stream a datum is on
//!
//! A configuration has two streams in it -- what travels groundward, from what
//! the vehicle carries towards the ground, and what travels vehicleward, the
//! other way -- and most nodes need no opinion about which one a datum
//! belongs to. A device has one source terminal, so where its readings go is
//! the link's business; a computation's result is one result however many ways
//! the configuration sends it. Those answer [`Taken`] with no stream, and
//! every link out of them is followed, which is what this did before any of
//! this was here.
//!
//! A node with more than one of either has to be told and has to say. An
//! `app_all_veh` is one: it reads device data on one interface and gateway
//! data on the other, so a datum it produces belongs to one of the two and
//! delivering it to the other's links would send telemetry out as a command.
//! So the stream travels with the bytes -- [`Taken::stream`] on the way out,
//! [`Arriving::stream`] on the way in -- and [`Fabric::deliver_on`] follows
//! only the links that carry it. Which stream a link carries is settled once,
//! where the table is built: see `route::stream_of`.
//!
//! Delivery is best-effort per destination and the failures are counted. That
//! is the reliability choice and it is worth stating: a log that cannot be
//! written must not stop the ground getting its telemetry, and a heater
//! circuit that will not take a command must not stop the next reading being
//! taken. What must never happen is a failure that nobody hears about, so
//! every one is counted and named.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{
    Arc, Condvar, Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard,
    RwLockWriteGuard,
};
use tcsos::thread::JoinHandle;
use tcsos::time::Instant;
use tcsos::wait::{Ready, Source, Wakeup, Watch as Waited};

use tcsprotocol::graph::terminals::Stream;
use tcsprotocol::link_type::LinkType;
use tcsprotocol::{NodeId, ThreadRole, NO_NODE};

use super::node_state::{Nudge, Outcome};
use super::route::{Delivery, Routes};

/// Where a datum's bytes are while it is passed on.
///
/// Never owned, so that passing one on allocates nothing: the datum a
/// delivery was asked to start from is copied into the fabric's own buffer,
/// and everything after it is a result, in the node that produced it.
#[derive(Debug, Clone, Copy)]
enum Bytes {
    /// The datum [`Fabric::deliver`] was given, in [`Shared::origin`].
    Origin,
    /// A result, in one of a node's two banks: see [`Worker::banks`].
    Result {
        node: usize,
        bank: usize,
        item: usize,
    },
}

/// One datum on its way to the places a node's links lead.
///
/// Which node's links it follows, where its bytes are, how far it has already
/// been passed on -- see the waves in [`Fabric::cascade`] -- which stream it is
/// on, and whether it is something said again rather than something new.
#[derive(Debug, Clone, Copy)]
struct Passing {
    /// The node whose links it follows, by its index in [`Shared::names`].
    from: usize,
    bytes: Bytes,
    len: usize,
    depth: usize,
    stream: Option<Stream>,
    again: bool,
}

/// One datum handed to one node: a passing, and which of its links it came
/// down, by its place among `Routes::from(passing.from)`.
#[derive(Debug, Clone, Copy)]
struct Arrival {
    passing: Passing,
    delivery: usize,
}

/// A result a node produced in a wave, at `item` in the bank that wave
/// writes.
#[derive(Debug, Clone, Copy)]
struct Produced {
    item: usize,
    taken: Taken,
    depth: usize,
}

/// How a node is read in a stage of reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Take what it has: [`Port::take`].
    Take,
    /// Take what has arrived without asking it: [`Port::take_unasked`].
    Unasked,
    /// The same, and then send its trigger: [`Port::ask`]. For a device
    /// that sends on its own and is asked on a timer of its own, when the
    /// timer says.
    UnaskedThenAsk,
}

/// What a node's thread is given to do in one stage.
#[derive(Debug, Clone, Copy)]
enum Job {
    /// Read it, the result going to item 0 of `bank`.
    Read { how: Read, bank: usize },
    /// Give it everything in its inbox, in order, taking a result after each
    /// one it has a result for, into `bank`. `most` is how far a result may
    /// have been passed on before it has gone round a cycle.
    Deliver { bank: usize, most: usize },
}

/// What a node handed over.
///
/// The bytes, and which of the two streams they belong to where the node keeps
/// them apart. `None` is "wherever my links go", which is what every node here
/// answered before an app node could be one of them: a device has one source
/// terminal, so which way its data is going is the link's business and not
/// its own, and a computation's result is one result however many ways the
/// configuration sends it.
///
/// `Some` is a node that produces on more than one terminal and knows which
/// -- an `app_all_veh`, whose two interfaces are two streams. Delivering its
/// reading to the links leaving its `moc-out` would send telemetry out as a
/// command, so the stream travels with the bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Taken {
    /// How many bytes of the buffer were filled.
    pub bytes: usize,
    /// Which stream they are on, where the node says.
    pub stream: Option<Stream>,
    /// Whether this is something said again rather than something new.
    ///
    /// A thermostat asserts its decision on every sample, so that a heater is
    /// held at what the vehicle last decided and a lost datagram costs one
    /// sample rather than standing for ever. Only the devices are told again:
    /// a log or a ground link that recorded every repeat would bury the
    /// moment anything switched. See [`Fabric::deliver_on`].
    pub again: bool,
}

impl Taken {
    /// Nothing to say.
    pub const NOTHING: Taken = Taken {
        bytes: 0,
        stream: None,
        again: false,
    };

    /// Makes a result of this many bytes, to go wherever this node's links
    /// go.
    ///
    /// # Arguments
    ///
    /// * `bytes` - How many bytes of the buffer were filled.
    ///
    /// # Returns
    ///
    /// The result, on no stream in particular and new.
    pub fn of(bytes: usize) -> Taken {
        Taken {
            bytes,
            stream: None,
            again: false,
        }
    }

    /// Makes a result of this many bytes, on one stream.
    ///
    /// # Arguments
    ///
    /// * `bytes`  - How many bytes of the buffer were filled.
    /// * `stream` - The stream they are on.
    ///
    /// # Returns
    ///
    /// The result, new, following only the links that carry `stream`.
    pub fn on(bytes: usize, stream: Stream) -> Taken {
        Taken {
            bytes,
            stream: Some(stream),
            again: false,
        }
    }

    /// Makes a result of this many bytes, which are what was said before,
    /// said again.
    ///
    /// # Arguments
    ///
    /// * `bytes` - How many bytes of the buffer were filled.
    ///
    /// # Returns
    ///
    /// The result, on no stream in particular and marked as a repeat.
    pub fn again(bytes: usize) -> Taken {
        Taken {
            bytes,
            stream: None,
            again: true,
        }
    }
}

/// What arrived at a node, and where it arrived.
///
/// Two questions a delivery answers, and a node may care about either, both or
/// neither: which of its named inputs this one fills, and which stream it is
/// on. A device cares about neither -- it has one way in -- a mean cares about
/// the first, and an `app_all_veh` cares about the second.
#[derive(Debug, Clone, Copy, Default)]
pub struct Arriving<'a> {
    /// Which of the node's named inputs it fills, where it names them.
    ///
    /// `None` is a node that takes one input and does not name it, which is
    /// most of them.
    pub input: Option<&'a str>,
    /// Which stream it is on, where the link settles it. See
    /// `route::stream_of`.
    pub stream: Option<Stream>,
}

impl<'a> Arriving<'a> {
    /// At a node's one way in, on no stream in particular.
    ///
    /// What a caller with nothing to say about either wants, which is most of
    /// the tests and anything handing a datum to a device.
    pub const ANYWHERE: Arriving<'static> = Arriving {
        input: None,
        stream: None,
    };

    /// Says a datum arrives at a named input.
    ///
    /// # Arguments
    ///
    /// * `input` - The name of the input it fills.
    ///
    /// # Returns
    ///
    /// Where it arrives, on no stream in particular.
    pub fn named(input: &'a str) -> Arriving<'a> {
        Arriving {
            input: Some(input),
            stream: None,
        }
    }

    /// Says a datum arrives on one stream, at whichever way in that stream
    /// arrives by.
    ///
    /// # Arguments
    ///
    /// * `stream` - The stream it is on.
    ///
    /// # Returns
    ///
    /// Where it arrives, at no named input.
    pub fn on(stream: Stream) -> Arriving<'static> {
        Arriving {
            input: None,
            stream: Some(stream),
        }
    }
}

/// What a node's thread sleeps until, between one read of it and the next:
/// see [`Port::waits_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waits {
    /// Until the node may have something to be read.
    For {
        /// What the node's data arrives on, [`Source::NONE`] for none.
        sources: [Source; 2],
        /// When there is something whatever has arrived, such as a read
        /// that ends by its timeout; `None` for never.
        until: Option<Instant>,
    },
    /// Nothing more will come from it as it is open now: its far end has
    /// gone, or its program has ended. The thread sleeps until the node is
    /// stopped and started again.
    Over,
}

/// Anything the fabric can hand bytes to, or take them from.
///
/// Both halves are optional in practice: a sensor is read and never written,
/// a set of heater lines is written and never read. A node says which it does
/// by what it returns -- [`Port::accepts`] and [`Port::produces`] -- rather
/// than by implementing one of two traits, because the fabric holds them all
/// in one table and a table of two kinds would be two tables.
///
/// `Send`, because a node operation is to run on a thread of its own: see the
/// lock each port is held behind in [`Fabric`]. Every port here is a thing
/// with a descriptor, a child process or a file, all of which move between
/// threads; what the bound rules out is a port holding something that cannot,
/// which a simulated port in a test is the likeliest thing to be.
pub trait Port: Send {
    /// Takes what this node has produced, if anything.
    ///
    /// Nought bytes is "nothing to say", which is the ordinary answer from a
    /// device that is not due. An error is a failure to read a node that
    /// should have had something.
    ///
    /// # Arguments
    ///
    /// * `buffer` - Where the node writes what it produced, from the start.
    ///
    /// # Returns
    ///
    /// How many bytes of `buffer` were filled, and on which stream if the
    /// node keeps its streams apart.
    ///
    /// # Errors
    ///
    /// Why the node could not be read.
    fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String>;

    /// Takes what has arrived at this node, without asking it anything.
    ///
    /// For a device that sends on its own and is asked on a timer of its own:
    /// its answers are taken on whatever pass they arrive on, and the asking is
    /// [`Port::ask`]'s, when the timer says. The same as [`Port::take`] for
    /// every node that is never asked, which is what the default is.
    fn take_unasked(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
        self.take(buffer)
    }

    /// What tells that this node has something to be read, for its thread to
    /// sleep until.
    ///
    /// Asked anew after each read and each delivery, since either can change
    /// it. What it names is waited on without the port's lock, so a node
    /// woken for has only perhaps something to be read; a read of nothing is
    /// an ordinary answer.
    ///
    /// # Returns
    ///
    /// What to wait for; `None`, the default, for a node nothing announces,
    /// which is read when its polling interval says.
    fn waits_for(&self) -> Option<Waits> {
        None
    }

    /// How many datagrams this node turned away as a stranger's since this
    /// was last asked: see [`crate::endpoint::EndpointReadable::strangers`].
    /// Nought for every node that has nobody to turn away.
    fn strangers(&mut self) -> u64 {
        0
    }

    /// Asks this node for a reading, and takes nothing: sends its trigger.
    ///
    /// Nothing for a node that has no trigger, which is every node but a
    /// device that is asked.
    fn ask(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Hands this node something, saying where it arrived.
    ///
    /// # Arguments
    ///
    /// * `arriving` - Which named input it fills and which stream it is on.
    /// * `data`     - The datum.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the node has taken it.
    ///
    /// # Errors
    ///
    /// Why the node would not take it.
    fn give(
        &mut self,
        arriving: Arriving<'_>,
        data: &[u8],
    ) -> Result<(), String>;

    /// Whether anything may be handed to this node.
    fn accepts(&self) -> bool {
        true
    }

    /// Whether this node is a device that is held at what it was last told.
    ///
    /// A heater and a valve are: the vehicle writes a decision and the thing
    /// stays that way until it is written again, so a decision asserted a
    /// second time is worth sending and the one that went missing is worth
    /// correcting. Everything else is not -- a log, a ground link, another
    /// computation -- and a repeat tells it nothing it does not have. Which is
    /// what decides where a re-assertion goes: see [`Fabric::deliver_on`].
    fn holds(&self) -> bool {
        false
    }

    /// Whether anything may be taken from it.
    fn produces(&self) -> bool {
        true
    }

    /// Sets a named attribute of this node, as a command from the ground
    /// does.
    ///
    /// Refused by default, which is what a device answers: a bus address or a
    /// set of line numbers is what the configuration said, and a vehicle whose
    /// hardware could be re-described from the ground in flight would have no
    /// checked configuration at all. What the ground may change is a parameter
    /// of a computation -- a setpoint, a band -- and the configuration says
    /// which, as a command binding.
    fn set(&mut self, attribute: &str, _value: &[u8]) -> Result<(), String> {
        Err(format!(
            "there is nothing called \"{attribute}\" on this node that the \
             ground may set"
        ))
    }

    /// Pushes whatever this node has buffered to where it belongs.
    ///
    /// For a log, which does not write a record to its file as it takes it: a
    /// log flushed per arrival is a write system call per reading. Nothing for
    /// every other kind of node, which is why the default does nothing -- a
    /// socket and a bus have handed their bytes over by the time a write
    /// returns.
    fn flush(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// Whether this node has a result waiting as a consequence of what it was
    /// just given.
    ///
    /// The difference between a node that produces on its own schedule and one
    /// that produces because something arrived. A sensor is the first: it has
    /// a reading when its group is due, and nothing a delivery does changes
    /// that -- so the default here is `false` and a device never answers
    /// otherwise. A computation is the second: a mean handed its third input
    /// has an average to pass on *now*, and a pass that ended with the
    /// delivery would leave it there until something else happened to read the
    /// node.
    ///
    /// Asked rather than simply reading every destination after a delivery,
    /// because reading a device is not free and reading a gateway link would
    /// take a command off it and pass it on as though it were a result.
    fn ready(&self) -> bool {
        false
    }

    /// What this node sends at the end of a pass, where it sends then: a
    /// consolidator, which sends once a pass's every reading has reached it
    /// rather than at the arrival that fired a trigger. Nothing for every
    /// other node, which is the default.
    ///
    /// # Arguments
    ///
    /// * `now` - The time of the end of the pass.
    /// * `out` - Where what it sends is written, from the start: as long as
    ///           its largest datum.
    ///
    /// # Returns
    ///
    /// How many bytes of `out` it sends; nought for nothing.
    ///
    /// # Errors
    ///
    /// Why what it would send could not be made.
    fn end_of_pass(
        &mut self,
        now: tcsos::time::Instant,
        out: &mut [u8],
    ) -> Result<usize, String> {
        let _ = (now, out);
        Ok(0)
    }

    /// When this node next has something to do at the end of a pass by
    /// itself, so that a pass is made then: a consolidator's interval.
    /// `None` for every other node.
    fn due(&self) -> Option<tcsos::time::Instant> {
        None
    }

    /// A consolidator's counters, which its node's state shares so that the
    /// command interpreter can answer QUERY_CONSOLIDATOR: asked once, as
    /// the port opens. `None` for every other node.
    fn consolidator_counters(
        &self,
    ) -> Option<std::sync::Arc<crate::runtime::node_state::ConsolidatorCounters>>
    {
        None
    }
}

/// Whether this link carries a datum on this stream.
///
/// Both ways round, and the answer is yes unless the two disagree: a delivery
/// whose stream nothing settled takes whatever comes, and a datum on no stream
/// in particular goes everywhere its node's links go. Which keeps every
/// configuration that worked before working: it is only a node that says which
/// stream it produced on, delivering to a link that says which stream it
/// carries, that can be told apart at all.
///
/// # Arguments
///
/// * `delivery` - The link, with the stream it carries if that is settled.
/// * `stream`   - The stream the datum is on, if the node said.
///
/// # Returns
///
/// False only when both streams are known and differ.
fn carries(delivery: &Delivery, stream: Option<Stream>) -> bool {
    match (delivery.stream, stream) {
        (Some(link), Some(datum)) => link == datum,
        _ => true,
    }
}

/// What a pass did, and what went wrong with it.
///
/// Counted rather than returned as an error, because a pass with one failed
/// delivery in it is still a pass that moved everything else, and a caller
/// that treated it as a failure would stop a vehicle over a full log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moved {
    /// How many deliveries were made.
    pub delivered: usize,
    /// How many bytes those carried.
    pub bytes: usize,
    /// What failed, as node and reason, in the order it happened.
    ///
    /// Every one of them, not a count: an operator asking why a reading is
    /// not reaching the ground wants to know which link refused it.
    pub refused: Vec<(String, String)>,
    /// How many deliveries were dropped because the node was disabled.
    ///
    /// A count and not a list of reasons, which is the difference between this
    /// and `refused`: a delivery to a node the ground has stopped is the
    /// configuration working as asked, and naming it every pass would fill a
    /// log with the news that a device is off. What it must not be is
    /// invisible, so it is counted.
    pub dropped: usize,
}

impl Moved {
    /// Whether anything went wrong.
    pub fn all_delivered(&self) -> bool {
        self.refused.is_empty()
    }

    /// Takes in what another pass moved.
    ///
    /// Public because a pass is made of several: a group, then another, then
    /// the polled nodes, then the logs -- and what the caller wants at the end
    /// is one account of all of it, failures included.
    ///
    /// # Arguments
    ///
    /// * `other` - What the other pass moved, added to this one's counts and
    ///             its refusals appended to this one's.
    pub fn add(&mut self, other: Moved) {
        self.delivered += other.delivered;
        self.bytes += other.bytes;
        self.dropped += other.dropped;
        self.refused.extend(other.refused);
    }
}

/// What the fabric asks about a node, and tells about it.
///
/// Two things, and they belong together because both are the node's own
/// rather than the fabric's. Whether a node may be touched is set by the
/// command interpreter from a thread of its own, and what a node has moved is
/// read by that interpreter while the pass is writing it: see
/// [`crate::runtime::node_state`]. Behind a trait so that the fabric itself
/// stays a thing that can be tested with no node states and no command link
/// in sight.
///
/// It was called `Gate` when it only answered the first question. A gate that
/// also counts is a gate in name only.
pub trait Watch: Send + Sync {
    /// Says whether this node may be touched.
    ///
    /// A name this knows nothing about is enabled: a link to the ground is
    /// not something the ground can stop, and the node that feeds it is.
    ///
    /// # Arguments
    ///
    /// * `node` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// True if the node is enabled or unknown.
    fn is_enabled(&self, node: &str) -> bool;

    /// What the vehicle took from this node.
    ///
    /// Nothing by default, so a fabric nobody is watching counts nothing and
    /// costs nothing: the counts exist to be asked for, and nothing in a pass
    /// decides anything by them.
    fn took(&self, node: &str, how: Outcome) {
        let _ = (node, how);
    }

    /// What it gave it.
    fn gave(&self, node: &str, how: Outcome) {
        let _ = (node, how);
    }

    /// A delivery dropped because the node is disabled.
    fn dropped(&self, node: &str) {
        let _ = node;
    }

    /// A trigger sent to it, or one it would not take.
    fn asked(&self, node: &str, how: Outcome) {
        let _ = (node, how);
    }

    /// Datagrams its socket turned away as a stranger's.
    fn strangers(&self, node: &str, count: u64) {
        let _ = (node, count);
    }

    /// The last datum taken from it, kept for an operator who wants the bytes.
    fn sample_taken(&self, node: &str, data: &[u8]) {
        let _ = (node, data);
    }

    /// And the last given it.
    fn sample_given(&self, node: &str, data: &[u8]) {
        let _ = (node, data);
    }

    /// The node id the ground knows this node by, which its thread is told
    /// of under: see [`crate::runtime::thread`].
    ///
    /// None by default, and for a name that is not a node.
    ///
    /// # Arguments
    ///
    /// * `node` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// The node's id, where it has one.
    fn id_of(&self, node: &str) -> Option<tcsprotocol::NodeId> {
        let _ = node;
        None
    }
}

/// What a fabric nobody is watching has: everything enabled, nothing counted.
///
/// What the fabric did before there was a command link, and what its own tests
/// use. A separate type rather than an `Option<Arc<dyn Watch>>` with a branch
/// at each call, because a branch per delivery is a branch to get wrong.
struct Unwatched;

impl Watch for Unwatched {
    fn is_enabled(&self, _node: &str) -> bool {
        true
    }
}

/// One node's thread, and what it shares with the conductor.
///
/// A thread per node, started when the node is first held, rather than a
/// thread per operation or a pool. One per operation would be a thread made
/// and joined for every read and every delivery, and making a thread
/// allocates -- its stack, its handle, the closure it runs -- which a pass
/// may not do. A pool has a size, and nothing can choose it: one smaller than
/// a stage serialises operations the graph says may run together, and the
/// figure that is too small depends on the configuration. A thread per node
/// is the parallelism the file describes and no other figure: a stage never
/// has more operations than nodes, since a node is held by one thread at a
/// time, and the threads are made where everything else is, as the vehicle
/// starts.
///
/// The conductor and the thread take turns. The conductor fills the mailbox
/// and sets a job while the thread waits; the thread does the job holding the
/// mailbox and the port; the conductor reads the mailbox once every thread of
/// the stage has said it has finished. Nothing is ever touched by both at
/// once, and every wait on either side is on a condition variable, which
/// allocates nothing.
struct Worker {
    /// What the configuration calls the node, for everything said about it.
    name: String,
    /// The node, while it is held: `None` once the ground has released it.
    ///
    /// Locked by this node's thread for an operation, and by the conductor
    /// between stages -- to set an attribute, flush a log, release it -- and by
    /// nothing else: a node is a thing with a descriptor, a position in a
    /// stream and a buffer, and two threads inside one port would be two
    /// readers of one socket.
    port: Mutex<Option<Box<dyn Port>>>,
    /// Where this node's results are written, two banks of them.
    ///
    /// A wave delivers what the wave before it produced and produces what the
    /// next will deliver, so a wave reads one bank of every node and writes
    /// the other, and the two swap at the next wave. A node whose result is on
    /// its way to its destinations can be given something itself in the same
    /// wave -- a diamond in the graph does that -- and a single buffer would
    /// be written while it was read.
    ///
    /// Each bank holds as many results as this node has ever produced in one
    /// wave, made the first time it produces that many and kept: a node
    /// produces one result per arrival at most, and most produce one.
    banks: [RwLock<Vec<Vec<u8>>>; 2],
    /// How large each result buffer in the banks is: the largest result
    /// this node can produce, as the configuration says
    /// ([`Routes::largest_of`]), so that a two-byte sensor has buffers of
    /// two bytes.
    size: usize,
    mail: Mutex<Mail>,
    /// What the thread waits on for a job.
    wake: Condvar,
    /// Whether the node has a thread of its own. A device's link to the
    /// ground has none: the conductor does its jobs, in [`Fabric::stage`],
    /// after waking every node that has one and before waiting for them.
    /// What it does -- a datum handed to a socket or a software bus -- takes
    /// microseconds and waits on no device, so it holds up no stage, and a
    /// thread of its own would be a stack locked into RAM for each.
    threaded: bool,
    /// What the thread of a node that is waited for has besides: set by
    /// [`Fabric::wait_for`], and kept for as long as the node's thread.
    waiting: OnceLock<Waiting>,
}

/// What the thread of a node that is waited for has, so that it can sleep
/// until either its device or the conductor wants it.
struct Waiting {
    /// What the conductor wakes the thread through, in place of
    /// [`Worker::wake`], which a wait on a device's source cannot take in.
    wakeup: Wakeup,
    /// What the thread wakes the conductor through.
    nudge: Nudge,
    /// Whether the node has something to be read: set by the thread, and
    /// cleared as it reads the node. While it is set the thread waits for
    /// jobs alone, so that each datum wakes the conductor once and nothing
    /// is read that the pass has no place for yet.
    ready: AtomicBool,
}

impl Worker {
    /// Wakes the node's thread, to look at its mailbox and at what it waits
    /// for.
    fn wake(&self) {
        match self.waiting.get() {
            Some(waiting) => waiting.wakeup.poke(),
            None => self.wake.notify_one(),
        }
    }
}

/// What passes between the conductor and one node's thread.
///
/// Made when the node is first held, and reused: the inbox and the list of
/// results keep the room the busiest wave gave them.
#[derive(Default)]
struct Mail {
    job: Option<Job>,
    /// What this node is given in the wave under way, in the order it
    /// arrived.
    inbox: Vec<Arrival>,
    /// What it produced.
    produced: Vec<Produced>,
    /// What it moved and what went wrong, for the conductor to add to the
    /// pass's account.
    moved: Moved,
    /// Whether the fabric has gone, and the thread with it.
    stop: bool,
}

/// What every node's thread and the conductor share.
struct Shared {
    /// Every node ever held, and every node a delivery was asked to start
    /// from, by index. Added to only between stages.
    names: RwLock<Vec<String>>,
    /// Each node's thread, by the same index. `None` for a name that is only
    /// ever started from and never held.
    workers: RwLock<Vec<Option<Arc<Worker>>>>,
    routes: Routes,
    /// What says whether a node may be touched, and is told what it moved:
    /// see [`Watch`].
    watch: RwLock<Arc<dyn Watch>>,
    /// How large a datum may be, which is the buffer a read is given where
    /// the routes do not say a node's own: the most any datum may be.
    buffer: usize,
    /// The datum [`Fabric::deliver`] was given, copied here so that every
    /// thread can read it.
    origin: RwLock<Vec<u8>>,
    /// The jobs given to node threads and the jobs they have finished,
    /// which the conductor waits on to be even.
    tally: Tally,
}

/// The jobs given to node threads since the fabric was made, and the jobs
/// they have finished, kept as running totals.
///
/// Totals, and not a count of what is left that each stage sets afresh: a
/// job is put in a node's mailbox before its stage is counted, and a thread
/// that finds it there may finish it first. A count set afresh would then
/// forget that finish, and the conductor would wait for ever for a thread
/// that has already said it is done.
struct Tally {
    /// What has been given and what finished: (given, finished).
    counts: Mutex<(u64, u64)>,
    /// Told whenever a job finishes.
    finished: Condvar,
}

impl Tally {
    /// Makes a tally of nothing given and nothing finished.
    ///
    /// # Returns
    ///
    /// The tally.
    fn new() -> Tally {
        Tally {
            counts: Mutex::new((0, 0)),
            finished: Condvar::new(),
        }
    }

    /// Counts jobs given to node threads.
    ///
    /// # Arguments
    ///
    /// * `jobs` - How many were given.
    fn give(&self, jobs: usize) {
        locked(&self.counts).0 += jobs as u64;
    }

    /// Counts one job finished, and tells the conductor if it was the last
    /// given.
    fn finish(&self) {
        let mut counts = locked(&self.counts);
        counts.1 += 1;
        if counts.1 >= counts.0 {
            self.finished.notify_all();
        }
    }

    /// Says whether every job given has finished: for a test, which must
    /// ask without waiting, where the conductor only ever waits.
    ///
    /// # Returns
    ///
    /// `true` when none is still to finish.
    #[cfg(test)]
    fn even(&self) -> bool {
        let counts = locked(&self.counts);
        counts.1 >= counts.0
    }

    /// Waits until every job given has finished.
    fn wait(&self) {
        let mut counts = locked(&self.counts);
        while counts.1 < counts.0 {
            counts = self
                .finished
                .wait(counts)
                .unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// A lock, taken whether or not a thread panicked holding it.
///
/// A poisoned lock means a thread panicked while it held this, which is a
/// fault to find in a log rather than a reason to stop reading a sensor for
/// the rest of the flight: what it guards is in whatever state that operation
/// left it, and the next operation is the one thing that might get it out of
/// there.
fn locked<T: ?Sized>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

fn read<T: ?Sized>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

fn write<T: ?Sized>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|e| e.into_inner())
}

/// The nodes, and the table saying how they are joined.
///
/// Each node has a thread of its own, and a pass is a run of stages: the
/// reads of a group, then the deliveries of what they read, a wave at a time.
/// Every operation of a stage runs at once, each on its node's thread, and the
/// stage ends when the last of them has; nothing of the next stage starts
/// before. That is the only order kept, and the one the graph's meaning rests
/// on: readings that will be compared are taken together, and every
/// destination of a wave has a datum before any of their own destinations are
/// given one.
pub struct Fabric {
    shared: Arc<Shared>,
    /// The index of each name in [`Shared::names`].
    index: BTreeMap<String, usize>,
    /// How many nodes are held.
    held: usize,
    /// The threads, joined when the fabric goes.
    threads: Vec<JoinHandle<()>>,

    // What a pass works in, made as nodes are held and reused on every pass
    // after: so that reading a node and passing on what it produced allocates
    // nothing once the vehicle is running.
    /// What the wave under way delivers.
    wave: Vec<Passing>,
    /// And what it produces, for the next.
    next: Vec<Passing>,
    /// The nodes given work in the stage under way, in the order they were
    /// first given it.
    busy: Vec<usize>,
}

impl Fabric {
    /// Makes a fabric holding no nodes yet, which nobody is watching.
    ///
    /// # Arguments
    ///
    /// * `routes` - Where each node's output goes and which link fills each
    ///              named input.
    /// * `buffer` - How large a datum may be: the size of the buffer a read
    ///              is given where `routes` says nothing of its node, and
    ///              of the one a delivery is copied into.
    ///
    /// # Returns
    ///
    /// The fabric, with every node enabled until [`Fabric::watched_by`]
    /// says otherwise.
    pub fn new(routes: Routes, buffer: usize) -> Fabric {
        Fabric {
            shared: Arc::new(Shared {
                names: RwLock::new(Vec::new()),
                workers: RwLock::new(Vec::new()),
                routes,
                watch: RwLock::new(Arc::new(Unwatched)),
                buffer,
                origin: RwLock::new(vec![0; buffer]),
                tally: Tally::new(),
            }),
            index: BTreeMap::new(),
            held: 0,
            threads: Vec::new(),
            wave: Vec::new(),
            next: Vec::new(),
            busy: Vec::new(),
        }
    }

    /// Lets something say which nodes are enabled, and be told what they
    /// move: see [`Watch`].
    pub fn watched_by(&mut self, watch: Arc<dyn Watch>) {
        *write(&self.shared.watch) = watch;
    }

    /// Finds the index of a name, giving it one the first time it is seen.
    ///
    /// Allocates that first time, which for a node is when it is first held,
    /// as the vehicle starts. A delivery started from a name never held is a
    /// test's, and is given one the same way.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// Its index in [`Shared::names`] and [`Shared::workers`].
    fn indexed(&mut self, name: &str) -> usize {
        if let Some(&at) = self.index.get(name) {
            return at;
        }
        let at = {
            let mut names = write(&self.shared.names);
            names.push(name.to_string());
            names.len() - 1
        };
        write(&self.shared.workers).push(None);
        self.index.insert(name.to_string(), at);
        at
    }

    /// Puts a node in, under the name the configuration calls it.
    ///
    /// Allocates: the node's place in the table, and the first time a node of
    /// this name is held, its thread, its mailbox and room in what a pass
    /// works in. This is done as the vehicle starts, and again only when the
    /// ground starts a node it had stopped -- never in a pass.
    ///
    /// A node whose thread cannot be started is not held: the port is
    /// dropped, closing what it opened, and the reason given back, so that
    /// the vehicle runs on without it and says so (see
    /// `runtime::system`). The next hold of the same name tries the thread
    /// again.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    /// * `port` - The node, replacing any port already held under `name`.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the node is held.
    ///
    /// # Errors
    ///
    /// Why its thread could not be started.
    pub fn try_hold(
        &mut self,
        name: &str,
        port: Box<dyn Port>,
    ) -> Result<(), String> {
        let at = self.indexed(name);
        let existing = read(&self.shared.workers)[at].clone();
        let worker = match existing {
            Some(worker) => worker,
            None => {
                let worker = self.start(name, port.produces())?;
                write(&self.shared.workers)[at] = Some(worker.clone());
                // Room for every node in a stage, and for a result from each
                // in a wave.
                let nodes = self.index.len();
                self.busy.reserve(nodes.saturating_sub(self.busy.len()));
                self.wave.reserve(nodes.saturating_sub(self.wave.len()));
                self.next.reserve(nodes.saturating_sub(self.next.len()));
                worker
            }
        };
        if locked(&worker.port).replace(port).is_none() {
            self.held += 1;
        }
        Ok(())
    }

    /// Has a held node's thread sleep until the node has something to be
    /// read, and wake the conductor then.
    ///
    /// For a node that is in no group and sends on its own. From then on
    /// [`Fabric::read_stage`] passes over the node until its thread says it
    /// has something. It stays so for as long as the fabric lives: a node
    /// released and held again is waited for again.
    ///
    /// Allocates nothing but the wakeup's descriptors, and is called as the
    /// vehicle starts.
    ///
    /// # Arguments
    ///
    /// * `name`  - What the configuration calls the node.
    /// * `nudge` - What wakes the conductor.
    ///
    /// # Returns
    ///
    /// Whether it is waited for: `false` for a node that does not say what
    /// tells that it has something.
    ///
    /// # Errors
    ///
    /// What the system said where the wakeup cannot be made.
    pub fn wait_for(
        &mut self,
        name: &str,
        nudge: &Nudge,
    ) -> Result<bool, String> {
        let Some(worker) = self.worker(name) else {
            return Ok(false);
        };
        if worker.waiting.get().is_some() {
            return Ok(true);
        }
        let says = locked(&worker.port)
            .as_ref()
            .is_some_and(|port| port.waits_for().is_some());
        if !says || !worker.threaded {
            return Ok(false);
        }
        let wakeup = Wakeup::new()
            .map_err(|e| format!("{name}: cannot make what wakes it: {e}"))?;
        let _ = worker.waiting.set(Waiting {
            wakeup,
            nudge: nudge.clone(),
            ready: AtomicBool::new(false),
        });
        // The thread waits on its condition variable, as it was started, and
        // looks again when told. Locked, so that it is either waiting there
        // or has yet to look.
        drop(locked(&worker.mail));
        worker.wake.notify_one();
        Ok(true)
    }

    /// Has the thread of a node that is waited for look again at what to
    /// wait for: the node has been opened, closed, enabled or disabled.
    /// Nothing, for any other node.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    pub fn look_again(&self, name: &str) {
        if let Some(worker) = self.worker(name) {
            if worker.waiting.get().is_some() {
                worker.wake();
            }
        }
    }

    /// Whether any node that is waited for has something to be read, so that
    /// a pass is to be made now.
    ///
    /// # Returns
    ///
    /// `true` for one that is enabled; one the ground has stopped is not
    /// read whatever it has.
    pub fn any_ready(&self) -> bool {
        let watch = read(&self.shared.watch);
        read(&self.shared.workers).iter().flatten().any(|worker| {
            worker
                .waiting
                .get()
                .is_some_and(|waiting| waiting.ready.load(Ordering::Acquire))
                && watch.is_enabled(&worker.name)
        })
    }

    /// [`Fabric::try_hold`], for a test whose nodes' threads start.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    /// * `port` - The node.
    ///
    /// # Panics
    ///
    /// If its thread cannot be started.
    #[cfg(test)]
    pub fn hold(&mut self, name: &str, port: Box<dyn Port>) {
        self.try_hold(name, port).expect("its thread starts");
    }

    /// What a node's thread is told of to the ground as: a device's link to
    /// the ground under its device's id, every other node under its own.
    ///
    /// # Arguments
    ///
    /// * `name` - The node, or the device's link to the ground.
    ///
    /// # Returns
    ///
    /// The thread's role and its node; [`NO_NODE`] for a name the
    /// configuration gives no id.
    pub fn told_as(&self, name: &str) -> (ThreadRole, NodeId) {
        match self
            .shared
            .routes
            .ground_links()
            .iter()
            .find(|link| link.name == name)
        {
            Some(link) => (ThreadRole::GroundLink, NodeId::of(link.id)),
            None => (
                ThreadRole::Node,
                read(&self.shared.watch).id_of(name).unwrap_or(NO_NODE),
            ),
        }
    }

    /// Makes a node's thread, and what it shares with the conductor.
    ///
    /// A thread that will not start -- the system is out of memory for its
    /// stack, or out of threads -- is an error, and nothing is kept: the
    /// node is not run on another's thread, and the vehicle runs on without
    /// it. See [`Fabric::try_hold`].
    ///
    /// # Arguments
    ///
    /// * `name`     - What the configuration calls the node.
    /// * `produces` - Whether anything may be taken from it: see
    ///                [`Port::produces`].
    ///
    /// # Returns
    ///
    /// The node's worker, holding no port yet.
    ///
    /// # Errors
    ///
    /// Why its thread could not be started.
    fn start(
        &mut self,
        name: &str,
        produces: bool,
    ) -> Result<Arc<Worker>, String> {
        // A node nothing is taken from -- a link to the ground, a log --
        // writes no result, so its banks are of no bytes. A link to the
        // ground is no node of the configuration, so it would otherwise have
        // the most any datum may be, twice: 128 KiB of locked memory each,
        // for nothing. A node is opened again only as the same node type
        // with the same links, so this does not change while it is held.
        let size = if produces {
            self.shared
                .routes
                .largest_of(name)
                .unwrap_or(self.shared.buffer)
        } else {
            0
        };
        let (role, node) = self.told_as(name);
        let threaded = role != ThreadRole::GroundLink;
        let mut worker = Worker {
            name: name.to_string(),
            port: Mutex::new(None),
            banks: [
                RwLock::new(vec![vec![0; size]]),
                RwLock::new(vec![vec![0; size]]),
            ],
            size,
            mail: Mutex::new(Mail::default()),
            wake: Condvar::new(),
            threaded,
            waiting: OnceLock::new(),
        };
        // Room for an arrival on every link into it, which is the most a
        // wave gives a node in a graph where no node produces twice in one.
        let into = self.shared.routes.into_count(name).max(1);
        {
            let mail = worker.mail.get_mut().unwrap_or_else(|e| e.into_inner());
            mail.inbox.reserve(into);
            mail.produced.reserve(into);
        }

        let (shared, handed) = (self.shared.clone(), Arc::new(worker));
        if !threaded {
            return Ok(handed);
        }
        let theirs = handed.clone();
        let thread = crate::runtime::thread::spawn(
            role,
            node,
            format!("node {name}"),
            move || serve(&theirs, &shared),
        )
        .map_err(|e| format!("its thread cannot be started: {e}"))?;
        self.threads.push(thread);
        Ok(handed)
    }

    /// Asks a node for what it sends at the end of a pass: see
    /// [`Port::end_of_pass`].
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    /// * `now`  - The time of the end of the pass.
    /// * `out`  - Where what it sends is written.
    ///
    /// # Returns
    ///
    /// How many bytes it sends; `None` for a node not held, or one the
    /// ground has stopped, which sends nothing.
    pub fn end_of_pass(
        &mut self,
        name: &str,
        now: tcsos::time::Instant,
        out: &mut [u8],
    ) -> Option<Result<usize, String>> {
        if !read(&self.shared.watch).is_enabled(name) {
            return None;
        }
        self.with_port(name, |node| node.end_of_pass(now, out))
    }

    /// When a node next has something to do at the end of a pass by
    /// itself: see [`Port::due`].
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// When, or `None` for nothing, or a node not held.
    pub fn due_of(&self, name: &str) -> Option<tcsos::time::Instant> {
        self.with_port(name, |node| node.due()).flatten()
    }

    /// This node's thread and port, if it is held.
    fn worker(&self, name: &str) -> Option<Arc<Worker>> {
        let at = *self.index.get(name)?;
        read(&self.shared.workers)[at].clone()
    }

    pub fn holds(&self, name: &str) -> bool {
        self.worker(name)
            .is_some_and(|worker| locked(&worker.port).is_some())
    }

    /// Does `f` with the port this node is, between stages.
    ///
    /// `None` is a node this fabric does not hold, which a checked
    /// configuration has no link to and which a node the ground released is
    /// until it is enabled again.
    fn with_port<R>(
        &self,
        name: &str,
        f: impl FnOnce(&mut dyn Port) -> R,
    ) -> Option<R> {
        let worker = self.worker(name)?;
        let mut port = locked(&worker.port);
        port.as_mut().map(|port| f(port.as_mut()))
    }

    /// Takes a node out, and with it whatever it had open.
    ///
    /// For a node the ground has disabled: dropping the port is what closes
    /// the device, frees the bus address or gives up the socket, because every
    /// port owns what it opened.
    ///
    /// Nothing else changes. The routing still names the node, its thread
    /// waits for the node to be held again, and a delivery to it is dropped
    /// before it gets that far, by what [`Watch`] says of it.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// The port that was held, for the caller to drop; `None` for a node
    /// that was not held, which a stop arriving twice gives.
    pub fn release(&mut self, name: &str) -> Option<Box<dyn Port>> {
        let worker = self.worker(name)?;
        let released = locked(&worker.port).take();
        // It may be asleep on what the port had open, which is about to be
        // closed.
        self.look_again(name);
        if released.is_some() {
            self.held -= 1;
        }
        released
    }

    /// How many nodes are held.
    pub fn len(&self) -> usize {
        self.held
    }

    /// Whether any node is held, which a checked configuration always has.
    pub fn is_empty(&self) -> bool {
        self.held == 0
    }

    /// Flushes one node, saying what went wrong if anything did.
    ///
    /// A name that is not held is reported, as a delivery to one is: a log
    /// that is not there is a log nothing is being written to. A node the
    /// ground has disabled is not flushed.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// `None` for "nothing to report", which is what every node but a log
    /// answers; otherwise why the flush failed or that the node is not held.
    pub fn flush(&mut self, name: &str) -> Option<String> {
        // A node the ground has stopped holds nothing to flush, and may hold
        // no port at all: nothing has been delivered to it since it stopped.
        if !read(&self.shared.watch).is_enabled(name) {
            return None;
        }
        match self.with_port(name, |node| node.flush()) {
            Some(how) => how.err(),
            None => Some("there is no such node in this fabric".to_string()),
        }
    }

    /// Hands `data` to every place `from`'s output goes, and passes on
    /// whatever that produces.
    ///
    /// Each destination is attempted whatever happened to the ones before it.
    /// A log that cannot be written must not stop the ground getting its
    /// telemetry: they are two destinations of one link, and the link is not
    /// a unit that succeeds or fails as a whole.
    ///
    /// A delivery that produces a result carries on from there, which is what
    /// makes a chain of computations a chain: a reading delivered to a
    /// converter becomes a temperature, which goes to the mean and the ground,
    /// and the average goes to the thermostat, whose decision reaches the
    /// heaters -- all of it from the one delivery of the one reading, and all
    /// of it in the pass that read the sensor. A node is asked whether it has
    /// a result ([`Port::ready`]) rather than simply read, because reading a
    /// device is not free and reading a gateway link would take a command off
    /// it and pass that on as though it were a result.
    ///
    /// Breadth first, a wave at a time, so that the three destinations of a
    /// "T" are all reached before any of their own destinations are. The
    /// ground gets a reading before an on-board computation over it starts,
    /// which is the order an operator watching telemetry would expect, and the
    /// order that loses least if a later step fails. Within a wave every
    /// destination is given its datum at once, on its own thread.
    pub fn deliver(&mut self, from: &str, data: &[u8]) -> Moved {
        self.deliver_on(from, data, None)
    }

    /// And the same for something said again rather than something new.
    ///
    /// Only the devices are told: see [`Taken::again`] and [`Port::holds`].
    pub fn deliver_again(&mut self, from: &str, data: &[u8]) -> Moved {
        self.deliver_as(from, data, None, true)
    }

    /// And the same for a node that keeps its two streams apart.
    ///
    /// `stream` is which of them this datum is on, as the node that produced
    /// it said: see [`Taken`]. Only the links leaving that stream's terminal
    /// are followed, which is the whole point -- an `app_all_veh` reading on
    /// its device interface and writing on its gateway one would otherwise
    /// have its reading delivered to both, and the ground's commands would
    /// carry telemetry.
    ///
    /// `None` is a node that does not keep them apart, and then every link out
    /// of it is followed, which is what the fabric did before and what every
    /// device and computation still wants.
    pub fn deliver_on(
        &mut self,
        from: &str,
        data: &[u8],
        stream: Option<Stream>,
    ) -> Moved {
        self.deliver_as(from, data, stream, false)
    }

    /// Delivers a datum, saying whether it is new or said again.
    ///
    /// A re-assertion goes to the devices this node drives and to nothing
    /// else. It is not a reading and not a command: it is the vehicle holding
    /// something at what it last decided, so a log, a ground link or a
    /// further computation is told nothing -- the first two would bury the
    /// moment anything switched, and the third would be made to compute again
    /// over a value that has not changed.
    ///
    /// Nothing is counted for a destination passed over. A re-assertion that
    /// does not go to a log is not a datum dropped: it is a datum that was
    /// never for the log, which the counters would otherwise report as loss.
    ///
    /// # Arguments
    ///
    /// * `from`   - The node whose links the datum follows.
    /// * `data`   - The datum, copied into the fabric's own buffer.
    /// * `stream` - The stream it is on, or `None` to follow every link.
    /// * `again`  - Whether it is a re-assertion, for the devices only.
    ///
    /// # Returns
    ///
    /// What the delivery and everything it gave rise to moved, and what
    /// was refused or dropped.
    fn deliver_as(
        &mut self,
        from: &str,
        data: &[u8],
        stream: Option<Stream>,
        again: bool,
    ) -> Moved {
        let at = self.indexed(from);
        {
            let mut origin = write(&self.shared.origin);
            // Larger than a read could be only where a test hands over
            // something no node produced; made once and kept.
            if origin.len() < data.len() {
                origin.resize(data.len(), 0);
            }
            origin[..data.len()].copy_from_slice(data);
        }
        self.wave.clear();
        self.wave.push(Passing {
            from: at,
            bytes: Bytes::Origin,
            len: data.len(),
            depth: 0,
            stream,
            again,
        });
        let mut moved = Moved::default();
        self.cascade(1, &mut moved);
        moved
    }

    /// Delivers the wave in [`Fabric::wave`], and every wave it gives rise
    /// to, until one produces nothing.
    ///
    /// Each wave reads the bank the one before it wrote, starting from
    /// `bank`'s other.
    ///
    /// How far a result may be passed on is bounded. A path through a graph
    /// with no cycle in it visits each node at most once, so a cascade longer
    /// than the number of nodes has been round a cycle -- and the links are
    /// checked for cycles before any of this runs, which makes this the
    /// backstop for a check that was wrong rather than the rule itself.
    /// Stopped and named rather than left to run: a loop here would be a
    /// vehicle that stops reading its sensors.
    ///
    /// # Arguments
    ///
    /// * `bank`  - The bank the first wave's results are written to; its
    ///             datums are read from the other, or from the origin.
    /// * `moved` - The pass's account, to which every wave's deliveries,
    ///             refusals and drops are added.
    fn cascade(&mut self, mut bank: usize, moved: &mut Moved) {
        let most = self.held.max(1);
        let shared = self.shared.clone();
        let watch = read(&shared.watch).clone();

        while !self.wave.is_empty() {
            self.busy.clear();
            {
                let names = read(&shared.names);
                let workers = read(&shared.workers);
                for passing in &self.wave {
                    // Borrowed, not copied: the routes are only read here.
                    for (at, delivery) in shared
                        .routes
                        .from(&names[passing.from])
                        .iter()
                        .enumerate()
                    {
                        // A datum on one stream does not go down the other's
                        // links. Nothing is said about it: a node with two
                        // streams has two sets of links and every datum it
                        // produces belongs to one of them, so the others are
                        // not refusals -- they are the rest of the graph,
                        // going about its business.
                        if !carries(delivery, passing.stream) {
                            continue;
                        }

                        // Dropped and counted, not queued. A queue for a node
                        // nobody has re-enabled is a queue that grows without
                        // bound, and a reading delivered minutes later is a
                        // reading that describes a moment that has passed.
                        if !watch.is_enabled(&delivery.to) {
                            watch.dropped(&delivery.to);
                            moved.dropped += 1;
                            continue;
                        }

                        let Some(to) = self
                            .index
                            .get(delivery.to.as_str())
                            .and_then(|&to| {
                                workers[to].as_ref().map(|worker| (to, worker))
                            })
                        else {
                            // A checked configuration has no such link.
                            // Counted rather than ignored, because the
                            // alternative is telemetry going quietly nowhere.
                            moved.refused.push((
                                delivery.to.clone(),
                                "there is no such node in this fabric"
                                    .to_string(),
                            ));
                            continue;
                        };
                        let mut mail = locked(&to.1.mail);
                        if mail.inbox.is_empty() {
                            self.busy.push(to.0);
                        }
                        mail.inbox.push(Arrival {
                            passing: *passing,
                            delivery: at,
                        });
                        // Shown, where a window was asked for: one store, and
                        // nothing that allocates or waits. See crate::visual.
                        #[cfg(feature = "visual")]
                        if let Some(line) = delivery.line {
                            crate::visual::sent(line);
                        }
                    }
                }
                for &to in &self.busy {
                    if let Some(worker) = &workers[to] {
                        locked(&worker.mail).job =
                            Some(Job::Deliver { bank, most });
                    }
                }
            }

            self.stage();

            // What the wave produced is the next wave, node by node in the
            // order they were first given something, and each node's in the
            // order it produced it.
            self.next.clear();
            {
                let workers = read(&shared.workers);
                for &at in &self.busy {
                    let Some(worker) = &workers[at] else {
                        continue;
                    };
                    let mut mail = locked(&worker.mail);
                    mail.inbox.clear();
                    moved.add(std::mem::take(&mut mail.moved));
                    for made in mail.produced.drain(..) {
                        self.next.push(Passing {
                            from: at,
                            bytes: Bytes::Result {
                                node: at,
                                bank,
                                item: made.item,
                            },
                            len: made.taken.bytes,
                            depth: made.depth,
                            stream: made.taken.stream,
                            again: made.taken.again,
                        });
                    }
                }
            }
            std::mem::swap(&mut self.wave, &mut self.next);
            bank ^= 1;
        }
    }

    /// Runs the stage whose jobs are set for the nodes in [`Fabric::busy`]:
    /// every one at once, each on its own thread, and waits for the last.
    /// The jobs of the nodes with no thread -- the links to the ground, see
    /// [`Worker::threaded`] -- are done here, on the conductor's, while the
    /// others run.
    fn stage(&mut self) {
        let shared = self.shared.clone();
        let workers = read(&shared.workers);
        let threaded = self
            .busy
            .iter()
            .filter(|&&at| workers[at].as_ref().is_some_and(|w| w.threaded))
            .count();

        shared.tally.give(threaded);
        for &at in &self.busy {
            match &workers[at] {
                Some(worker) if worker.threaded => worker.wake(),
                _ => {}
            }
        }
        for &at in &self.busy {
            match &workers[at] {
                Some(worker) if !worker.threaded => {
                    let mut mail = locked(&worker.mail);
                    if let Some(job) = mail.job.take() {
                        perform(worker, &shared, &mut mail, job);
                    }
                }
                _ => {}
            }
        }

        shared.tally.wait();
    }

    /// Applies a command from the ground.
    ///
    /// Two things have to be true, and the order matters. The configuration
    /// must say the ground may set this attribute of this node -- an
    /// attribute no binding mentions cannot be set, which is what makes what
    /// the ground can change in flight something written down and checkable
    /// rather than whatever a computation happens to accept. And the node must
    /// then accept the value, which is where a setpoint that is not a number
    /// or a band of nought is refused.
    ///
    /// One answer rather than a [`Moved`]: a command is one thing, and the
    /// ground is told whether it took effect.
    ///
    /// # Arguments
    ///
    /// * `node`      - What the configuration calls the node.
    /// * `attribute` - The attribute to set, as a command binding names it.
    /// * `value`     - The value, as the command carried it.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the node has taken the value.
    ///
    /// # Errors
    ///
    /// Why the command did not take effect: no command binding names this
    /// attribute of this node (with the spelling one does give, where a
    /// hyphen or underscore was swapped), the node is not held, or the node
    /// refused the value.
    pub fn set(
        &mut self,
        node: &str,
        attribute: &str,
        value: &[u8],
    ) -> Result<(), String> {
        if !self.shared.routes.is_commanded(node, attribute) {
            // An attribute written with hyphens for underscores, or the other
            // way round, is told the spelling a binding does give it: an
            // operator who typed `half-band` meant `half_band`, and is better
            // told so than told nothing may be set. Made only on the way to
            // refusing a command, which allocates its answer already.
            let routes = &self.shared.routes;
            if let Some(hint) =
                tcsprotocol::graph::spelled(attribute, |other| {
                    routes.is_commanded(node, other)
                })
            {
                return Err(format!(
                    "no command binding says the ground may set \
                     \"{node}.{attribute}\": {hint}"
                ));
            }
            return Err(format!(
                "no command binding says the ground may set \
                 \"{node}.{attribute}\": what a command may change is in the \
                 configuration, so that it is checkable before it flies"
            ));
        }

        self.with_port(node, |port| port.set(attribute, value))
            .unwrap_or_else(|| {
                Err(format!(
                    "there is no node called \"{node}\" in this fabric"
                ))
            })
    }

    /// Reads one node and delivers whatever it had.
    ///
    /// Nothing to say is not a failure and not a delivery: a device that is
    /// not due returns no bytes, which is the ordinary case on most passes.
    pub fn pump(&mut self, name: &str) -> Moved {
        self.read_stage([(name, Read::Take)])
    }

    /// Reads a node without asking it, and delivers what it had: see
    /// [`Port::take_unasked`].
    pub fn pump_unasked(&mut self, name: &str) -> Moved {
        self.read_stage([(name, Read::Unasked)])
    }

    /// Asks a node, and takes nothing: see [`Port::ask`].
    ///
    /// A node the ground has stopped is not asked. A trigger sent, or one
    /// refused, is told to the [`Watch`].
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// What went wrong, if anything did: why the node would not send its
    /// trigger, or that it is not held.
    pub fn ask(&mut self, name: &str) -> Option<String> {
        // A node the ground has stopped is not asked, and that is not a
        // failure to report: it is what stopping it means.
        let watch = read(&self.shared.watch).clone();
        if !watch.is_enabled(name) {
            return None;
        }
        match self.with_port(name, |node| node.ask()) {
            None => Some("there is no such node in this fabric".to_string()),
            // A trigger that went out, which is counted on its own: see
            // `NodeCounts::asks`.
            Some(Ok(())) => {
                watch.asked(name, Outcome::Moved(0));
                None
            }
            Some(Err(why)) => {
                watch.asked(name, Outcome::Failed);
                Some(why)
            }
        }
    }

    /// Reads every node of a group at once, and delivers what they had.
    ///
    /// At once, which is what a group is for: three sensors read together are
    /// three readings of one moment, where three reads one after another are
    /// readings of three moments being averaged as though they were one. And
    /// every reading is taken before any is delivered, so that what is
    /// computed from them is computed from the set.
    pub fn pump_group(&mut self, members: &[String]) -> Moved {
        self.read_stage(
            members.iter().map(|member| (member.as_str(), Read::Take)),
        )
    }

    /// Reads every node named, each as it says, all at once, and then
    /// delivers what they had, a wave at a time.
    ///
    /// A node the ground has stopped is not read, and nothing is counted for
    /// it: a read that was not attempted is not a datum that was dropped, and
    /// the pass has nothing to say about a node that is off. A node named
    /// twice is read once. A node whose thread waits for it
    /// ([`Fabric::wait_for`]) and has not said it has something is not read,
    /// unless it is to be asked as well.
    ///
    /// # Arguments
    ///
    /// * `reads` - Each node to read, by name, with how to read it.
    ///
    /// # Returns
    ///
    /// What the reads and the deliveries they gave rise to moved, with a
    /// refusal for each name that is not held.
    pub fn read_stage<'a>(
        &mut self,
        reads: impl IntoIterator<Item = (&'a str, Read)>,
    ) -> Moved {
        let mut moved = Moved::default();
        let shared = self.shared.clone();
        let watch = read(&shared.watch).clone();

        self.busy.clear();
        {
            let workers = read(&shared.workers);
            for (name, how) in reads {
                if !watch.is_enabled(name) {
                    continue;
                }
                let Some(worker) = self.index.get(name).and_then(|&at| {
                    workers[at].as_ref().map(|worker| (at, worker))
                }) else {
                    moved.refused.push((
                        name.to_string(),
                        "there is no such node in this fabric".to_string(),
                    ));
                    continue;
                };
                let nothing_yet = worker
                    .1
                    .waiting
                    .get()
                    .is_some_and(|w| !w.ready.load(Ordering::Acquire));
                if nothing_yet && how != Read::UnaskedThenAsk {
                    continue;
                }
                let mut mail = locked(&worker.1.mail);
                if mail.job.is_none() {
                    mail.job = Some(Job::Read { how, bank: 0 });
                    self.busy.push(worker.0);
                }
            }
        }

        self.stage();

        // Every reading, as one wave: see `cascade`.
        self.wave.clear();
        {
            let workers = read(&shared.workers);
            for &at in &self.busy {
                let Some(worker) = &workers[at] else {
                    continue;
                };
                let mut mail = locked(&worker.mail);
                moved.add(std::mem::take(&mut mail.moved));
                for made in mail.produced.drain(..) {
                    self.wave.push(Passing {
                        from: at,
                        bytes: Bytes::Result {
                            node: at,
                            bank: 0,
                            item: made.item,
                        },
                        len: made.taken.bytes,
                        depth: 0,
                        stream: made.taken.stream,
                        again: made.taken.again,
                    });
                }
            }
        }
        self.cascade(1, &mut moved);
        moved
    }
}

impl Drop for Fabric {
    /// Stops every node's thread and waits for it, so that a fabric that has
    /// gone has left nothing running -- and the ports go with it, every one
    /// closing what it opened.
    fn drop(&mut self) {
        for worker in read(&self.shared.workers).iter().flatten() {
            locked(&worker.mail).stop = true;
            worker.wake();
        }
        for thread in self.threads.drain(..) {
            // A thread that panicked has said so; the fabric is going either
            // way.
            let _ = thread.join();
        }
    }
}

/// Runs a node's thread: waits for a job, does it, says so, and waits
/// again, until the fabric goes. Between jobs, the thread of a node that is
/// waited for sleeps until the node has something to be read as well: see
/// [`sleep_until_wanted`].
///
/// # Arguments
///
/// * `worker` - The node's worker, whose mailbox the jobs arrive in.
/// * `shared` - What every thread shares, including the count of threads
///              the stage under way is waiting for.
fn serve(worker: &Worker, shared: &Shared) {
    let mut said_over = false;
    loop {
        let mut mail = locked(&worker.mail);
        while mail.job.is_none() && !mail.stop && worker.waiting.get().is_none()
        {
            mail = worker.wake.wait(mail).unwrap_or_else(|e| e.into_inner());
        }
        if mail.stop {
            return;
        }
        match (mail.job.take(), worker.waiting.get()) {
            (Some(job), _) => {
                perform(worker, shared, &mut mail, job);
                drop(mail);
                shared.tally.finish();
            }
            (None, Some(waiting)) => {
                // Not held while asleep, or the conductor could put no job
                // in it.
                drop(mail);
                sleep_until_wanted(worker, waiting, shared, &mut said_over);
            }
            (None, None) => {}
        }
    }
}

/// Sleeps until the conductor wants a node's thread or the node has
/// something to be read, and in the second case says so and wakes the
/// conductor.
///
/// In one wait on both, without the port's lock, so that nothing waits for
/// a device but this. The conductor pokes the wakeup after it puts a job in
/// the mailbox, or closes the port this is asleep on, and the wakeup is
/// drained before either is looked at again, so neither is missed.
///
/// Returns with nothing done for a thread woken in vain, which then looks
/// again at its mailbox and comes back here.
///
/// # Arguments
///
/// * `worker`    - The node's worker.
/// * `waiting`   - What its thread and the conductor wake each other with.
/// * `shared`    - What every thread shares, for whether it is enabled.
/// * `said_over` - Whether the log has been told that nothing more comes from
///                 the node as it is open now, kept between calls.
fn sleep_until_wanted(
    worker: &Worker,
    waiting: &Waiting,
    shared: &Shared,
    said_over: &mut bool,
) {
    let waits = if waiting.ready.load(Ordering::Acquire) {
        // Said already, and not yet read.
        None
    } else if !read(&shared.watch).is_enabled(&worker.name) {
        *said_over = false;
        None
    } else {
        let waits = locked(&worker.port).as_ref().and_then(|p| p.waits_for());
        let over = waits == Some(Waits::Over);
        if over && !*said_over {
            log::warn!(
                "{}: nothing more is read from it as it is now: to open it \
                 again, stop the node and start it",
                worker.name
            );
        }
        *said_over = over;
        waits
    };
    let (sources, until) = match waits {
        Some(Waits::For { sources, until }) => (sources, until),
        Some(Waits::Over) | None => ([Source::NONE; 2], None),
    };
    let left = until.map(|at| at.saturating_duration_since(Instant::now()));
    let mut set = [
        Waited::new(waiting.wakeup.source(), Ready::READ),
        Waited::new(sources[0], Ready::READ),
        Waited::new(sources[1], Ready::READ),
    ];
    let woken = match tcsos::wait::wait(&mut set, left) {
        Ok(woken) => woken,
        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return,
        Err(e) => {
            // Nothing can be waited for, as where the system has no memory
            // for it. Read as though it had something, so that the node is
            // not silent; the wait is tried again after.
            log::error!("{}: cannot wait for it: {e}", worker.name);
            0
        }
    };
    if set[0].got.any() {
        waiting.wakeup.drain();
        return;
    }
    if woken > 0 || waits.is_some() {
        waiting.ready.store(true, Ordering::Release);
        waiting.nudge.poke();
    }
}

/// Does one job, and says so whatever happens in it.
///
/// A port that panics is a fault in that port, and is reported against its
/// node like any other failure. What it must not do is take the stage with
/// it: a thread that died without saying it had finished would leave the
/// conductor waiting for it for the rest of the flight.
///
/// # Arguments
///
/// * `worker` - The node the job is for.
/// * `shared` - What every node's thread and the conductor share.
/// * `mail`   - The node's mailbox, held for the job: the inbox it reads
///              and where what it produced and moved is written.
/// * `job`    - The job to do.
fn perform(worker: &Worker, shared: &Shared, mail: &mut Mail, job: Job) {
    let done =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match job {
            Job::Read { how, bank } => {
                read_node(worker, shared, mail, how, bank)
            }
            Job::Deliver { bank, most } => {
                deliver_to(worker, shared, mail, bank, most)
            }
        }));
    if done.is_err() {
        mail.produced.clear();
        mail.moved.refused.push((
            worker.name.clone(),
            "the node panicked part way through an operation, which is a fault \
             in it to find in the log; the pass carried on without it"
                .to_string(),
        ));
    }
}

/// Reads a node, into item 0 of `bank`.
///
/// What it read, what failed, and the strangers its socket turned away are
/// told to the [`Watch`]; a read of nought bytes is nothing to say and is
/// counted as nothing.
///
/// # Arguments
///
/// * `worker` - The node to read.
/// * `shared` - What every node's thread and the conductor share.
/// * `mail`   - The node's mailbox, to which the result and any refusal are
///              added.
/// * `how`    - How the node is read, and whether it is then asked.
/// * `bank`   - The bank whose item 0 the result is written to.
fn read_node(
    worker: &Worker,
    shared: &Shared,
    mail: &mut Mail,
    how: Read,
    bank: usize,
) {
    let watch = read(&shared.watch).clone();
    let name = worker.name.as_str();
    // Before it is read, so that what arrives as it is being read is waited
    // for after.
    if let Some(waiting) = worker.waiting.get() {
        waiting.ready.store(false, Ordering::Release);
    }
    let mut port = locked(&worker.port);
    let Some(node) = port.as_mut() else {
        mail.moved.refused.push((
            name.to_string(),
            "there is no such node in this fabric".to_string(),
        ));
        return;
    };

    if node.produces() {
        let mut out = write(&worker.banks[bank]);
        let taken = match how {
            Read::Take => node.take(&mut out[0]),
            Read::Unasked | Read::UnaskedThenAsk => {
                node.take_unasked(&mut out[0])
            }
        };
        match taken {
            // Nought bytes is "nothing to say", which is the ordinary answer
            // from a device that is not due: counted as neither a read nor a
            // failure, or a silent device would be the busiest thing in the
            // telemetry.
            Ok(taken) if taken.bytes == 0 => {}
            Ok(taken) => {
                watch.took(name, Outcome::Moved(taken.bytes));
                watch.sample_taken(name, &out[0][..taken.bytes]);
                mail.produced.push(Produced {
                    item: 0,
                    taken,
                    depth: 0,
                });
            }
            Err(why) => {
                watch.took(name, Outcome::Failed);
                mail.moved.refused.push((name.to_string(), why));
            }
        }
    }
    // Counted whatever the read came to: a read that turned strangers away
    // and found nothing of the device's is the one a flood looks like.
    let strangers = node.strangers();
    if strangers > 0 {
        watch.strangers(name, strangers);
    }

    if how == Read::UnaskedThenAsk {
        match node.ask() {
            // A trigger that went out, which is counted on its own: see
            // `NodeCounts::asks`.
            Ok(()) => watch.asked(name, Outcome::Moved(0)),
            Err(why) => {
                watch.asked(name, Outcome::Failed);
                mail.moved.refused.push((name.to_string(), why));
            }
        }
    }
}

/// Gives a node everything in its inbox, in the order it arrived, and takes
/// a result after each arrival it has one for, into `bank`.
///
/// A re-assertion is passed over unless the node holds at what it is told.
/// A result that has been passed on through `most` nodes is refused as one
/// that has gone round a cycle.
///
/// # Arguments
///
/// * `worker` - The node to give to.
/// * `shared` - What every node's thread and the conductor share.
/// * `mail`   - The node's mailbox: the inbox it is given, and where its
///              results and what it moved are written.
/// * `bank`   - The bank this wave writes the node's results to.
/// * `most`   - How far a result may have been passed on before it has gone
///              round a cycle.
fn deliver_to(
    worker: &Worker,
    shared: &Shared,
    mail: &mut Mail,
    bank: usize,
    most: usize,
) {
    let watch = read(&shared.watch).clone();
    let names = read(&shared.names);
    let workers = read(&shared.workers);
    let name = worker.name.as_str();
    let Mail {
        inbox,
        produced,
        moved,
        ..
    } = mail;

    let mut port = locked(&worker.port);
    let mut out = write(&worker.banks[bank]);

    for arrival in inbox.iter() {
        let passing = arrival.passing;
        let Some(node) = port.as_mut() else {
            moved.refused.push((
                name.to_string(),
                "there is no such node in this fabric".to_string(),
            ));
            continue;
        };

        // Said again, to something that is not held at it: nothing to do and
        // nothing to report. See `Fabric::deliver_as`.
        if passing.again && !node.holds() {
            continue;
        }

        if !node.accepts() {
            moved.refused.push((
                name.to_string(),
                "this node takes nothing: it is read, not written".to_string(),
            ));
            continue;
        }

        let delivery =
            &shared.routes.from(&names[passing.from])[arrival.delivery];
        let arriving = Arriving {
            input: delivery.input.as_deref(),
            stream: delivery.stream,
        };

        // The bytes, where the wave before put them. Never the bank this wave
        // writes -- see `Worker::banks` -- so never a lock this thread holds.
        let given = match passing.bytes {
            Bytes::Origin => {
                let origin = read(&shared.origin);
                give(
                    node,
                    arriving,
                    &origin[..passing.len],
                    delivery.takes.as_ref(),
                    name,
                    &*watch,
                    moved,
                )
            }
            Bytes::Result {
                node: from,
                bank: from_bank,
                item,
            } => match &workers[from] {
                Some(source) => {
                    let results = read(&source.banks[from_bank]);
                    give(
                        node,
                        arriving,
                        &results[item][..passing.len],
                        delivery.takes.as_ref(),
                        name,
                        &*watch,
                        moved,
                    )
                }
                None => false,
            },
        };
        if !given || !node.ready() {
            continue;
        }

        if passing.depth + 1 >= most {
            moved.refused.push((
                name.to_string(),
                format!(
                    "a result is still being passed on after {most} nodes, \
                     which is more than there are: the links must have a cycle \
                     in them"
                ),
            ));
            continue;
        }

        // Room for the result, made the first time this node produces this
        // many in one wave and kept.
        let item = produced.len();
        if out.len() <= item {
            out.push(vec![0; worker.size]);
        }
        match node.take(&mut out[item]) {
            Ok(taken) if taken.bytes == 0 => {}
            Ok(taken) => {
                // A result is something the vehicle took from this node,
                // however it came about: an operator asking what a
                // computation has produced is asking for this.
                watch.took(name, Outcome::Moved(taken.bytes));
                watch.sample_taken(name, &out[item][..taken.bytes]);
                produced.push(Produced {
                    item,
                    taken,
                    depth: passing.depth + 1,
                });
            }
            // A node that said it had a result and then did not give one up.
            // Counted, because the result is gone either way.
            Err(why) => {
                watch.took(name, Outcome::Failed);
                moved.refused.push((name.to_string(), why));
            }
        }
    }
}

/// Hands a node one datum, counting how it went.
///
/// # Arguments
///
/// * `node`     - The node to hand it to.
/// * `arriving` - Which named input it fills and which stream it is on.
/// * `bytes`    - The datum.
/// * `takes`    - The type the node takes there, which the datum must be,
///                or `None` where it takes any.
/// * `name`     - What the configuration calls the node, for the counts.
/// * `watch`    - What is told what the node was given, or that it refused.
/// * `moved`    - The account the delivery, or the refusal and its reason,
///                is added to.
///
/// # Returns
///
/// Whether the node took it.
fn give(
    node: &mut Box<dyn Port>,
    arriving: Arriving<'_>,
    bytes: &[u8],
    takes: Option<&LinkType>,
    name: &str,
    watch: &dyn Watch,
    moved: &mut Moved,
) -> bool {
    // A datum that is not the type the node takes is refused before it is
    // handed over, so that no node reads bytes as something they are not.
    if let Some(Err(why)) = takes.map(|kind| kind.accepts(bytes)) {
        watch.gave(name, Outcome::Failed);
        moved.refused.push((name.to_string(), why));
        return false;
    }
    match node.give(arriving, bytes) {
        Ok(()) => {
            watch.gave(name, Outcome::Moved(bytes.len()));
            watch.sample_given(name, bytes);
            moved.delivered += 1;
            moved.bytes += bytes.len();
            true
        }
        Err(why) => {
            watch.gave(name, Outcome::Failed);
            moved.refused.push((name.to_string(), why));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    /// A thread that finishes the next stage's job before that stage is
    /// counted -- it finds the job in its mailbox the moment the last stage
    /// ends -- is still counted, and the stage does not wait for it again.
    #[test]
    fn a_job_finished_before_its_stage_is_counted_still_counts() {
        let tally = super::Tally::new();
        tally.give(2);
        tally.finish();
        tally.finish();
        assert!(tally.even());

        // The next stage: one of its two threads is quicker than the
        // conductor.
        tally.finish();
        tally.give(2);
        assert!(!tally.even(), "one of the two is still at work");
        tally.finish();
        assert!(tally.even(), "both have finished");
        tally.wait();
    }

    use super::*;
    use crate::runtime::node_state::Abandon;

    use std::path::Path;
    use std::sync::Mutex as TestLock;
    use tcsprotocol::graph::Graph;

    /// What a node was given, and what it will say when read.
    #[derive(Default)]
    struct Record {
        /// What arrived: the input it named, the stream it was on, and the
        /// bytes.
        given: Vec<(Option<String>, Option<Stream>, Vec<u8>)>,
        to_say: Vec<Vec<u8>>,
        /// Which stream this node says what it produces is on, for a node
        /// that keeps them apart. `None` is every node that does not.
        says_a_stream: Option<Stream>,
        refuse: Option<String>,
        accepts: bool,
        produces: bool,
        /// Whether this simulates a device held at what it was told.
        holds: bool,
    }

    /// A node that records what it is handed and says what it was told to.
    struct Recorder(Arc<TestLock<Record>>);

    impl Port for Recorder {
        fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
            let mut record = self.0.lock().expect("the record");
            if record.to_say.is_empty() {
                return Ok(Taken::NOTHING);
            }
            let datum = record.to_say.remove(0);
            buffer[..datum.len()].copy_from_slice(&datum);
            Ok(match record.says_a_stream {
                Some(stream) => Taken::on(datum.len(), stream),
                None => Taken::of(datum.len()),
            })
        }

        fn give(
            &mut self,
            arriving: Arriving<'_>,
            data: &[u8],
        ) -> Result<(), String> {
            let mut record = self.0.lock().expect("the record");
            if let Some(why) = record.refuse.clone() {
                return Err(why);
            }
            record.given.push((
                arriving.input.map(str::to_string),
                arriving.stream,
                data.to_vec(),
            ));
            Ok(())
        }

        fn accepts(&self) -> bool {
            self.0.lock().expect("the record").accepts
        }

        fn produces(&self) -> bool {
            self.0.lock().expect("the record").produces
        }

        fn holds(&self) -> bool {
            self.0.lock().expect("the record").holds
        }
    }

    /// Makes a recorder that accepts and produces.
    ///
    /// # Returns
    ///
    /// The record the test reads and fills, and the port the fabric holds.
    fn recorder() -> (Arc<TestLock<Record>>, Box<dyn Port>) {
        let record = Arc::new(TestLock::new(Record {
            accepts: true,
            produces: true,
            ..Record::default()
        }));
        (record.clone(), Box::new(Recorder(record)))
    }

    /// A recorder simulating an actuator: a heater, a valve.
    ///
    /// The difference is [`Port::holds`], which is what decides whether a
    /// decision asserted a second time is sent to it.
    ///
    /// # Returns
    ///
    /// The record the test reads and fills, and the port the fabric holds.
    fn device() -> (Arc<TestLock<Record>>, Box<dyn Port>) {
        let record = Arc::new(TestLock::new(Record {
            accepts: true,
            produces: true,
            holds: true,
            ..Record::default()
        }));
        (record.clone(), Box::new(Recorder(record)))
    }

    /// A temperature on a link, which is a value and not text.
    ///
    /// What a sensor's conversion produces and what a computation reads: see
    /// [`crate::node::vehicle::compute::as_value`]. A decision is the u8 the
    /// example's thermostat sends, so the decisions these tests look for are
    /// `[1]` and `[0]`.
    ///
    /// # Arguments
    ///
    /// * `number` - The temperature, in kelvin.
    ///
    /// # Returns
    ///
    /// The value's four bytes.
    fn kelvin(number: f64) -> Vec<u8> {
        crate::node::vehicle::compute::as_value(
            number,
            tcsprotocol::unit::Unit::Kelvin,
        )
        .expect("a temperature a value carries")
    }

    /// The example's links, and only its links.
    ///
    /// Without its links to the ground: these tests hold a recorder for every
    /// node the file draws and are about what the drawn links do. The links to
    /// the ground are `runtime::route`'s and `runtime::system`'s to test,
    /// where they are worked out and opened.
    fn thermostat() -> Routes {
        Routes::of(&drawn())
    }

    /// The example itself, without its links to the ground: see
    /// [`thermostat`]. With no `tcspecial` section no device reports on its
    /// own, and with no `ground_base` on the gateway node what is drawn into it
    /// is delivered to it, as drawn.
    ///
    /// # Returns
    ///
    /// The graph of `tests/manual/thermostat.ytcs`, so changed.
    ///
    /// # Panics
    ///
    /// If the file cannot be read.
    fn drawn() -> Graph {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut graph = Graph::load(root.join("tests/manual/thermostat.ytcs"))
            .expect("it reads");
        graph.tcspecial = None;
        for node in graph
            .nodes
            .iter_mut()
            .filter(|n| n.node_type == "gateway_radio")
        {
            node.attributes.remove("ground_base");
        }
        graph
    }

    /// One datum reaches all three places its link names.
    ///
    /// The "T", moving actual bytes: the ground, the mean and the log each get
    /// the reading, and the one into the mean arrives as `in0`.
    #[test]
    fn a_fan_out_delivers_to_every_destination() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (gateway, gateway_port) = recorder();
        let (mean, mean_port) = recorder();
        let (log, log_port) = recorder();
        fabric.hold("gateway", gateway_port);
        fabric.hold("ambient", mean_port);
        fabric.hold("hkeeping", log_port);

        let moved = fabric.deliver("temp1", &[1, 2, 3, 4]);

        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(moved.delivered, 3);
        assert_eq!(moved.bytes, 12, "four bytes to each of three places");

        let groundward = Some(Stream::Groundward);
        assert_eq!(
            gateway.lock().expect("the record").given,
            vec![(None, groundward, vec![1, 2, 3, 4])]
        );
        assert_eq!(
            log.lock().expect("the record").given,
            vec![(None, groundward, vec![1, 2, 3, 4])]
        );
        assert_eq!(
            mean.lock().expect("the record").given,
            vec![(Some("in0".to_string()), groundward, vec![1, 2, 3, 4])],
            "the mean should be told which input this is"
        );
    }

    /// A tee sends each datum on both ways, and a null node takes what it is
    /// sent: each one stream in.
    ///
    /// The ground's command reaches the valve, as it was going, and comes
    /// back to the ground as device data; the valve's reading reaches the
    /// ground and goes again vehicleward, to a node that drops it.
    #[test]
    fn a_tee_sends_each_datum_both_ways() {
        use crate::runtime::port::{NullPort, TeePort};

        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("tees.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        moc-out: [commands.ground]
        world-in: [commands, readings]
devices:
  - type network:
      - device: valve
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out: [readings.valve]
        moc-in: [commands]
vehicle:
  - type null-gateway:
      - compute: dropped
        moc-in: [readings]
  - type tee-gateway:
      - compute: commands
        moc-out: [valve.commands]
        world-out: [ground.commands]
        moc-in: [ground]
  - type tee-device:
      - compute: readings
        moc-out: [dropped.readings]
        world-out: [ground.readings]
        world-in: [valve]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let mut fabric = Fabric::new(Routes::of(&graph), 64);
        let (ground, ground_port) = recorder();
        let (valve, valve_port) = device();
        fabric.hold("ground", ground_port);
        fabric.hold("valve", valve_port);
        fabric.hold("commands", Box::new(TeePort::of("commands", 64)));
        fabric.hold("readings", Box::new(TeePort::of("readings", 64)));
        fabric.hold("dropped", Box::new(NullPort::of()));

        // A command: to the tee, then from it to the valve and the ground.
        let moved = fabric.deliver("ground", b"open");
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(moved.delivered, 3, "the tee, the valve and the ground");
        assert_eq!(
            valve.lock().expect("the record").given,
            vec![(None, Some(Stream::Vehicleward), b"open".to_vec())]
        );
        assert_eq!(
            ground.lock().expect("the record").given,
            vec![(None, Some(Stream::Groundward), b"open".to_vec())],
            "the command should come back to the ground as device data"
        );

        // A reading: to the tee, then the ground and the node that drops it.
        ground.lock().expect("the record").given.clear();
        let moved = fabric.deliver("valve", b"293.15");
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(moved.delivered, 3, "the tee, the ground and the null node");
        assert_eq!(
            ground.lock().expect("the record").given,
            vec![(None, Some(Stream::Groundward), b"293.15".to_vec())]
        );
        assert_eq!(
            valve.lock().expect("the record").given.len(),
            1,
            "unchanged"
        );
    }

    /// Three sources fill three named inputs of one node.
    #[test]
    fn a_fan_in_arrives_as_named_inputs() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (mean, mean_port) = recorder();
        let (gateway, gateway_port) = recorder();
        let (log, log_port) = recorder();
        fabric.hold("ambient", mean_port);
        fabric.hold("gateway", gateway_port);
        fabric.hold("hkeeping", log_port);

        // Each a value in kelvin, which is what the vote carries: four
        // bytes.
        fabric.deliver("temp1", &[0, 0, 0, 1]);
        fabric.deliver("temp2", &[0, 0, 0, 2]);
        fabric.deliver("temp3", &[0, 0, 0, 3]);

        let given = mean.lock().expect("the record");
        let value = |n: u8| vec![0, 0, 0, n];
        assert_eq!(
            given.given,
            vec![
                (Some("in0".to_string()), Some(Stream::Groundward), value(1)),
                (Some("in1".to_string()), Some(Stream::Groundward), value(2)),
                (Some("in2".to_string()), Some(Stream::Groundward), value(3)),
            ]
        );
        // And the ground and the log got all three as well, which are the
        // other two legs: a fan-in on one destination does not take anything
        // away from the fan-out that feeds it.
        assert_eq!(gateway.lock().expect("the record").given.len(), 3);
        assert_eq!(log.lock().expect("the record").given.len(), 3);
    }

    /// The worked example, computed end to end from three raw readings.
    ///
    /// The test this module exists for. Three sensors are read, and from those
    /// three deliveries alone the converters produce temperatures, the ground
    /// and the log get every one of them, the mean produces an average on the
    /// third, the thermostat compares it with its setpoint, and the heaters
    /// are asserted -- in the pass that read the sensors, with nothing else
    /// driving it.
    ///
    /// The computations are built from the shipped configuration rather than
    /// written here, so this is the example that is documented and not an
    /// arrangement that resembles it.
    #[test]
    fn the_worked_example_computes_from_three_readings() {
        use crate::runtime::port::ComputePort;

        let graph = drawn();
        let routes = Routes::of(&graph);

        let mut fabric = Fabric::new(routes.clone(), 64);
        for name in ["temp1", "temp2", "temp3", "ambient", "thermostat"] {
            let node = graph.node(name).expect("a node of the example");
            let inputs = routes.inputs_of(name);
            let port = ComputePort::make(
                node,
                &inputs,
                routes.input_unit_of(name),
                &Abandon::nothing(),
            )
            .unwrap_or_else(|why| panic!("{name}: {why}"));
            fabric.hold(name, Box::new(port));
        }

        let (gateway, gateway_port) = recorder();
        let (log, log_port) = recorder();
        let (first, first_port) = recorder();
        let (second, second_port) = recorder();
        fabric.hold("gateway", gateway_port);
        fabric.hold("hkeeping", log_port);
        fabric.hold("heaters_1", first_port);
        fabric.hold("heaters_2", second_port);

        // Three readings, each as its sensor's type lays it out -- temp_3's
        // part sends three bytes, which its port makes the four of a u32 --
        // all of them cold: 289.15, 289.15 and 287.3188 kelvin. The vote over them is
        // 289.15, the middle of the three, which is more than two degrees
        // below the setpoint of 293.15.
        let mut moved = Moved::default();
        moved.add(fabric.deliver("temp_1", &[0x01, 0x00]));
        moved.add(fabric.deliver("temp_2", &[0x01, 0x00]));
        moved.add(fabric.deliver("temp_3", &[0x00, 0x00, 0x10, 0x00]));
        assert!(moved.all_delivered(), "{:?}", moved.refused);

        // What the ground saw: three temperatures, the two voted out of them
        // -- once two had arrived and again at the third -- and the
        // decision.
        //
        // A temperature is four bytes of micro-kelvin and a decision is text,
        // so they are read back differently -- which is what the two are: a
        // reading, and the thing a set of discrete lines is driven to.
        let given: Vec<Vec<u8>> = gateway
            .lock()
            .expect("the record")
            .given
            .iter()
            .map(|(_, _, datum)| datum.clone())
            .collect();
        // In the order they were delivered: temp_1, temp_2 and the vote
        // over those two, then temp_3 and the vote over all three.
        let temperatures: Vec<f64> = given
            .iter()
            .filter(|datum| datum.len() == 4)
            .map(|datum| {
                crate::node::vehicle::compute::from_value(
                    datum,
                    tcsprotocol::unit::Unit::Kelvin,
                    "the ground",
                )
                .expect("a value")
            })
            .collect();
        assert_eq!(temperatures.len(), 5, "{temperatures:?}");
        for (shown, wanted) in temperatures
            .iter()
            .zip([289.15, 289.15, 289.15, 287.3188, 289.15])
        {
            assert!(
                (shown - wanted).abs() < 1e-9,
                // 289.15 and not the mean's 288.5396: the low reading is the
                // outlier, and the median leaves it out.
                "the ground should have had {wanted} and had {shown}"
            );
        }
        let decisions: Vec<&[u8]> = given
            .iter()
            .filter(|datum| datum.len() != 4)
            .map(Vec::as_slice)
            .collect();
        assert_eq!(
            decisions,
            [&[1u8][..]],
            "the decision reaches the ground as well as the heaters, once"
        );

        // The log saw the same three and the decision, which is the other
        // leg of each "T".
        assert_eq!(
            log.lock().expect("the record").given.len(),
            4,
            "{:?}",
            log.lock().expect("the record").given
        );

        // And both heaters were asserted, from the one pass: one decision
        // reaching each of them, so that one failing leaves the other
        // warming the mass.
        for (which, heater) in [("heaters_1", &first), ("heaters_2", &second)] {
            let driven: Vec<Vec<u8>> = heater
                .lock()
                .expect("the record")
                .given
                .iter()
                .map(|(_, _, datum)| datum.clone())
                .collect();
            assert_eq!(
                driven,
                vec![vec![1u8]],
                "{which}: a zone below the band should have its heaters on"
            );
        }
    }

    /// A decision that has not changed is not sent again.
    ///
    /// The other half of the cascade: a pass that produces nothing to pass on
    /// is a pass with no deliveries in it, and that is correct rather than a
    /// failure. A relay commanded to the state it is already in every three
    /// seconds would be a relay nobody could tell had stopped answering.
    #[test]
    fn a_pass_that_changes_nothing_delivers_nothing_onward() {
        use crate::runtime::port::ComputePort;

        let graph = drawn();
        let routes = Routes::of(&graph);

        let mut fabric = Fabric::new(routes.clone(), 64);
        for name in ["temp1", "temp2", "temp3", "ambient", "thermostat"] {
            let node = graph.node(name).expect("a node of the example");
            let inputs = routes.inputs_of(name);
            fabric.hold(
                name,
                Box::new(
                    ComputePort::make(
                        node,
                        &inputs,
                        routes.input_unit_of(name),
                        &Abandon::nothing(),
                    )
                    .expect("the computation"),
                ),
            );
        }
        let (_, gateway_port) = recorder();
        let (_, log_port) = recorder();
        let (heaters, heater_port) = recorder();
        let (_, second_port) = recorder();
        fabric.hold("gateway", gateway_port);
        fabric.hold("hkeeping", log_port);
        fabric.hold("heaters_1", heater_port);
        fabric.hold("heaters_2", second_port);

        // Two passes of the same cold readings. The first decides, the second
        // decides the same thing.
        for _ in 0..2 {
            fabric.deliver("temp_1", &[0x01, 0x00]);
            fabric.deliver("temp_2", &[0x01, 0x00]);
            fabric.deliver("temp_3", &[0x00, 0x00, 0x10, 0x00]);
        }

        assert_eq!(
            heaters.lock().expect("the record").given.len(),
            1,
            "the heaters should have been commanded once, not once a pass"
        );
    }

    /// A node that will not take what arrives stops that branch and no other.
    ///
    /// A computation refusing a datum is counted and the pass carries on:
    /// the ground still gets the reading the computation could not use, which
    /// is exactly the reading somebody will want to look at.
    #[test]
    fn a_computation_that_refuses_does_not_stop_the_telemetry() {
        use crate::runtime::port::ComputePort;

        let graph = drawn();
        let routes = Routes::of(&graph);

        let mut fabric = Fabric::new(routes.clone(), 64);
        let node = graph.node("temp1").expect("the converter");
        fabric.hold(
            "temp1",
            Box::new(
                ComputePort::make(
                    node,
                    &routes.inputs_of("temp1"),
                    routes.input_unit_of("temp1"),
                    &Abandon::nothing(),
                )
                .expect("it builds"),
            ),
        );
        let (gateway, gateway_port) = recorder();
        fabric.hold("gateway", gateway_port);

        // Three bytes where the sensor's type is two: a bus that returned
        // something else, or a sensor read wrongly. Refused before the
        // conversion sees it, as not the type it takes.
        let moved = fabric.deliver("temp_1", &[0x01, 0x00, 0x00]);

        assert_eq!(moved.refused.len(), 1, "{:?}", moved.refused);
        assert_eq!(moved.refused[0].0, "temp1");
        assert!(
            moved.refused[0].1.contains("i16"),
            "the complaint should say what the conversion takes: {}",
            moved.refused[0].1
        );
        // Nothing reached the ground along that branch, and nothing was lost
        // quietly: the refusal is in hand.
        assert!(gateway.lock().expect("the record").given.is_empty());
    }

    /// A command from the ground changes what the thermostat decides.
    ///
    /// The last link in the worked example's chain. The example's binding says
    /// the ground may set `thermostat.setpoint`, and a zone that was within
    /// the band becomes a zone the heaters are wanted in -- without the
    /// readings changing at all, which is what makes this the command's doing
    /// and not the sensors'.
    #[test]
    fn a_commanded_setpoint_changes_the_decision() {
        use crate::runtime::port::ComputePort;

        let graph = drawn();
        let routes = Routes::of(&graph);

        let mut fabric = Fabric::new(routes.clone(), 64);
        let thermostat = graph.node("thermostat").expect("the thermostat");
        fabric.hold(
            "thermostat",
            Box::new(
                ComputePort::make(
                    thermostat,
                    &[],
                    routes.input_unit_of("thermostat"),
                    &Abandon::nothing(),
                )
                .expect("it builds"),
            ),
        );
        let (heaters, heater_port) = recorder();
        let (_, second_port) = recorder();
        let (_, log_port) = recorder();
        let (_, gateway_port) = recorder();
        fabric.hold("heaters_1", heater_port);
        fabric.hold("heaters_2", second_port);
        fabric.hold("hkeeping", log_port);
        fabric.hold("gateway", gateway_port);

        // 294 kelvin against a setpoint of 293.15 with two degrees either
        // side: inside the band, so nothing is decided.
        let moved = fabric.deliver("ambient", &kelvin(294.0));
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert!(
            heaters.lock().expect("the record").given.is_empty(),
            "a zone inside the band should not have been acted on"
        );

        // The ground asks for a warmer zone. The decision is not taken on
        // the strength of the number -- the next reading decides -- so the
        // heaters are still untouched.
        assert_eq!(
            fabric.set("thermostat", "setpoint", &kelvin(300.0)),
            Ok(())
        );
        assert!(heaters.lock().expect("the record").given.is_empty());

        // And the same reading now calls for heat.
        let moved = fabric.deliver("ambient", &kelvin(294.0));
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(
            heaters.lock().expect("the record").given,
            // Vehicleward: what a thermostat sends a heater is a command, and
            // the link it goes down is the one leaving the computation's
            // `moc-out`.
            vec![(None, Some(Stream::Vehicleward), vec![1u8])],
            "294 is more than two degrees below 300"
        );
    }

    /// The decision is asserted on every sample, and only to the heaters.
    ///
    /// What holds a heater at what the vehicle last decided. A decision sent
    /// once and then left to stand is a decision one lost datagram undoes for
    /// ever: the vehicle believes the heaters are off, the mass climbs, and
    /// the thermostat decides `Off` again and says nothing because it thinks
    /// it has already said it. So every sample asserts the decision to the
    /// devices.
    ///
    /// And to nothing else. A log that recorded the decision ten times a
    /// second would bury the moment the heaters switched, which is the one
    /// thing a reader of it is looking for, and the ground link would carry
    /// the same repetition for the same loss.
    #[test]
    fn a_decision_is_asserted_every_sample_and_recorded_once() {
        use crate::runtime::port::ComputePort;

        let graph = drawn();
        let routes = Routes::of(&graph);

        let mut fabric = Fabric::new(routes.clone(), 64);
        let thermostat = graph.node("thermostat").expect("the thermostat");
        fabric.hold(
            "thermostat",
            Box::new(
                ComputePort::make(
                    thermostat,
                    &[],
                    routes.input_unit_of("thermostat"),
                    &Abandon::nothing(),
                )
                .expect("it builds"),
            ),
        );
        let (heaters, heater_port) = device();
        let (second, second_port) = device();
        let (log, log_port) = recorder();
        let (gateway, gateway_port) = recorder();
        fabric.hold("heaters_1", heater_port);
        fabric.hold("heaters_2", second_port);
        fabric.hold("hkeeping", log_port);
        fabric.hold("gateway", gateway_port);

        // Cold: the first decision, which is a change and goes everywhere its
        // links lead.
        let moved = fabric.deliver("ambient", &kelvin(280.0));
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        // The decisions a node was handed, and not the temperatures: the
        // example logs the voted temperature and reports it to the ground as
        // well, so both of those hold a reading per sample whatever the
        // thermostat does.
        let said = |record: &Arc<TestLock<Record>>| -> Vec<Vec<u8>> {
            record
                .lock()
                .expect("the record")
                .given
                .iter()
                .map(|(_, _, data)| data.clone())
                .filter(|data| data == &[1] || data == &[0])
                .collect()
        };
        assert_eq!(said(&heaters), vec![vec![1u8]]);
        assert_eq!(said(&log), vec![vec![1u8]]);
        assert_eq!(said(&gateway), vec![vec![1u8]]);

        // Four more samples, still cold. Each asserts the decision to both
        // heaters again -- it is what they are to be held at -- and the
        // record of it stands at the one transition.
        for _ in 0..4 {
            let moved = fabric.deliver("ambient", &kelvin(280.0));
            assert!(moved.all_delivered(), "{:?}", moved.refused);
        }
        assert_eq!(said(&heaters).len(), 5, "{:?}", said(&heaters));
        assert_eq!(said(&second).len(), 5, "both heaters are held, not one");
        assert!(
            said(&heaters).iter().all(|datum| datum == &[1]),
            "every assertion is the same decision: {:?}",
            said(&heaters)
        );
        assert_eq!(
            said(&log),
            vec![vec![1u8]],
            "the log should hold the transition and not the repetitions"
        );
        assert_eq!(said(&gateway), vec![vec![1u8]], "and so should the ground");

        // A reading inside the band decides nothing new, and the heaters are
        // still held at what they were told: that is what the band means.
        let moved = fabric.deliver("ambient", &kelvin(294.0));
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(said(&heaters).len(), 6);
        assert_eq!(said(&log).len(), 1);

        // Warm enough to switch them off: a change, so it is recorded with
        // the first one and the heaters are driven to it.
        let moved = fabric.deliver("ambient", &kelvin(300.0));
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(said(&heaters).last(), Some(&vec![0u8]));
        assert_eq!(
            said(&log),
            vec![vec![1u8], vec![0u8]],
            "a reader of the log sees when the heaters actually switched"
        );
    }

    /// Only what the configuration says may be set can be set.
    #[test]
    fn an_attribute_no_binding_names_cannot_be_set() {
        use crate::runtime::port::ComputePort;

        let graph = drawn();
        let routes = Routes::of(&graph);

        let mut fabric = Fabric::new(routes.clone(), 64);
        let thermostat = graph.node("thermostat").expect("the thermostat");
        fabric.hold(
            "thermostat",
            Box::new(
                ComputePort::make(
                    thermostat,
                    &[],
                    routes.input_unit_of("thermostat"),
                    &Abandon::nothing(),
                )
                .expect("it builds"),
            ),
        );

        // The band either side of the setpoint is in the file and no binding
        // names it, so the ground cannot change it however willing the
        // computation is.
        let said = fabric
            .set("thermostat", "above", b"5.0")
            .expect_err("an attribute no binding names");
        assert!(
            said.contains("thermostat.above") && said.contains("checkable"),
            "the refusal should name what was asked and why not: {said}"
        );

        // An attribute a binding names, written with a hyphen for its
        // underscore, is told its spelling.
        let mut bound = graph.clone();
        bound.commands.push(tcsprotocol::graph::CommandBinding {
            from: "gateway".to_string(),
            sets: "thermostat.half_band".to_string(),
        });
        let mut fabric_bound = Fabric::new(Routes::of(&bound), 64);
        fabric_bound.hold(
            "thermostat",
            Box::new(
                ComputePort::make(
                    thermostat,
                    &[],
                    routes.input_unit_of("thermostat"),
                    &Abandon::nothing(),
                )
                .expect("it builds"),
            ),
        );
        let said = fabric_bound
            .set("thermostat", "half-band", b"1.0")
            .expect_err("a spelling no binding names");
        assert!(
            said.contains("it is spelled half_band"),
            "the refusal should give the spelling: {said}"
        );

        // A value that is not of the setting's type -- the text a setpoint
        // once was, where it is a kelvin, four bytes -- is refused by the
        // computation, which is the other half of what a command has to get
        // past.
        let said = fabric
            .set("thermostat", "setpoint", b"300.15")
            .expect_err("a setpoint that is not a kelvin");
        assert!(
            said.contains("thermostat") && said.contains("6 arrived"),
            "the refusal should name the node and what arrived: {said}"
        );
    }

    /// A device's configuration is not changed from the ground.
    #[test]
    fn a_device_refuses_a_setting() {
        let (_, mut heaters) = recorder();
        let said = heaters
            .set("lines", b"6,7,8")
            .expect_err("a chip re-described in flight");
        assert!(
            said.contains("lines"),
            "the refusal should name what was asked: {said}"
        );
    }

    /// A cycle in the links is stopped and named, not run.
    ///
    /// The links are checked for cycles before any of this runs, so reaching
    /// this means the checking was wrong -- which is exactly when a backstop
    /// earns its place. What it must not do is loop: a fabric going round a
    /// cycle is a vehicle that has stopped reading its sensors, and no
    /// telemetry would say why.
    #[test]
    fn a_cycle_is_stopped_and_named() {
        use tcsprotocol::graph::{Destinations, Link, Node};

        /// A node that always has a result, which is what makes the cycle
        /// turn.
        struct Echo;

        impl Port for Echo {
            fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
                buffer[0] = 1;
                Ok(Taken::of(1))
            }

            fn give(
                &mut self,
                _arriving: Arriving<'_>,
                _data: &[u8],
            ) -> Result<(), String> {
                Ok(())
            }

            fn ready(&self) -> bool {
                true
            }
        }

        let node = |name: &str| Node {
            name: name.to_string(),
            node_type: "compute".to_string(),
            group: None,
            attributes: Default::default(),
        };
        let link = |from: &str, to: &str| Link {
            from: from.to_string(),
            to: Destinations::of(vec![to.to_string()]),
            comment: None,
        };

        let graph = Graph {
            description: None,
            // What tcspecial is configured with is nothing to do with the
            // routing, the ports or the schedule: these tests build a graph
            // by hand and the checking that requires a section is not on
            // their path.
            tcspecial: None,
            groups: Vec::new(),
            nodes: vec![node("a"), node("b")],
            links: vec![link("a", "b"), link("b", "a")],
            commands: Vec::new(),
            files: Vec::new(),
            homes: Default::default(),
            placed: Default::default(),
            set_aside: Default::default(),
            named: Default::default(),
            exports: Default::default(),
            includes: Vec::new(),
            parts: Default::default(),
            datasheets: Default::default(),
        };

        let mut fabric = Fabric::new(Routes::of(&graph), 64);
        fabric.hold("a", Box::new(Echo));
        fabric.hold("b", Box::new(Echo));

        let moved = fabric.deliver("a", &[1]);

        assert_eq!(moved.refused.len(), 1, "{:?}", moved.refused);
        assert!(
            moved.refused[0].1.contains("cycle"),
            "the complaint should say what it is: {}",
            moved.refused[0].1
        );
    }

    /// One destination refusing does not stop the others.
    ///
    /// The reliability choice this module exists to make: a log that cannot be
    /// written must not stop the ground getting its telemetry.
    #[test]
    fn a_refused_delivery_does_not_stop_the_rest() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (gateway, gateway_port) = recorder();
        let (mean, mean_port) = recorder();
        let (log, log_port) = recorder();
        log.lock().expect("the record").refuse =
            Some("the device is full".to_string());
        fabric.hold("gateway", gateway_port);
        fabric.hold("ambient", mean_port);
        fabric.hold("hkeeping", log_port);

        let moved = fabric.deliver("temp1", &[0, 0, 0, 9]);

        assert_eq!(
            moved.delivered, 2,
            "the other two should still have got it"
        );
        assert!(!moved.all_delivered());
        assert_eq!(
            moved.refused,
            vec![("hkeeping".to_string(), "the device is full".to_string())],
            "the refusal should name the node and say why"
        );
        assert_eq!(gateway.lock().expect("the record").given.len(), 1);
        assert_eq!(mean.lock().expect("the record").given.len(), 1);
    }

    /// A node that is not there is counted, not ignored.
    #[test]
    fn a_missing_node_is_reported_rather_than_dropped() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (gateway, gateway_port) = recorder();
        fabric.hold("gateway", gateway_port);
        // ambient and hkeeping are not held.

        let moved = fabric.deliver("temp1", &[7]);

        assert_eq!(moved.delivered, 1);
        assert_eq!(moved.refused.len(), 2, "{:?}", moved.refused);
        assert!(moved
            .refused
            .iter()
            .all(|(_, why)| why.contains("no such node")));
        assert_eq!(gateway.lock().expect("the record").given.len(), 1);
    }

    /// A node that is only written is not read, and is not an error.
    #[test]
    fn a_driven_node_is_not_read() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (heaters, heaters_port) = recorder();
        heaters.lock().expect("the record").produces = false;
        fabric.hold("heaters", heaters_port);

        let moved = fabric.pump("heaters");
        assert_eq!(moved, Moved::default(), "{moved:?}");
    }

    /// A node nothing is taken from is given no room for results, which it
    /// never writes: a link to the ground would otherwise hold the most any
    /// datum may be, twice, and lock it.
    #[test]
    fn a_node_that_produces_nothing_has_no_room_for_results() {
        let mut fabric = Fabric::new(thermostat(), 65_507);
        let (heaters, heaters_port) = recorder();
        heaters.lock().expect("the record").produces = false;
        let (_link, link_port) = recorder();
        fabric.hold("heaters", heaters_port);
        fabric.hold("a link to the ground", link_port);

        let workers = read(&fabric.shared.workers);
        let size_of = |name: &str| {
            workers[fabric.index[name]].as_ref().expect("held").size
        };
        assert_eq!(size_of("heaters"), 0);
        assert_eq!(size_of("a link to the ground"), 65_507);
    }

    /// A node with nothing to say is not a delivery and not a failure.
    #[test]
    fn nothing_to_say_is_not_a_failure() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (_sensor, sensor_port) = recorder();
        let (_k, k_port) = recorder();
        fabric.hold("temp_1", sensor_port);
        fabric.hold("temp1", k_port);

        let moved = fabric.pump("temp_1");
        assert_eq!(moved.delivered, 0);
        assert!(moved.all_delivered(), "{:?}", moved.refused);
    }

    /// Reading a node delivers what it had.
    #[test]
    fn what_a_node_produces_goes_where_its_link_says() {
        let mut fabric = Fabric::new(thermostat(), 64);
        let (sensor, sensor_port) = recorder();
        let (k, k_port) = recorder();
        sensor.lock().expect("the record").to_say = vec![vec![0x01, 0x90]];
        fabric.hold("temp_1", sensor_port);
        fabric.hold("temp1", k_port);

        let moved = fabric.pump("temp_1");

        assert_eq!(moved.delivered, 1);
        assert_eq!(moved.bytes, 2);
        assert_eq!(
            k.lock().expect("the record").given,
            vec![(None, Some(Stream::Groundward), vec![0x01, 0x90])]
        );
    }

    /// A group's members are read in order, one pass each.
    #[test]
    fn a_group_is_read_in_order() {
        let mut fabric = Fabric::new(thermostat(), 64);

        let mut sensors = Vec::new();
        for (sensor, converter) in [
            ("temp_1", "temp1"),
            ("temp_2", "temp2"),
            ("temp_3", "temp3"),
        ] {
            // A reading of the type each converter takes: two bytes, or
            // four for temp_3's u32.
            let (record, port) = recorder();
            let width = if sensor == "temp_3" { 4 } else { 2 };
            let mut reading = vec![0; width];
            reading[width - 1] = sensors.len() as u8;
            record.lock().expect("the record").to_say = vec![reading];
            fabric.hold(sensor, port);
            let (got, got_port) = recorder();
            fabric.hold(converter, got_port);
            sensors.push(got);
        }

        let members: Vec<String> = ["temp_1", "temp_2", "temp_3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let moved = fabric.pump_group(&members);

        assert_eq!(moved.delivered, 3, "{:?}", moved.refused);
        for (n, got) in sensors.iter().enumerate() {
            let width = if n == 2 { 4 } else { 2 };
            let mut reading = vec![0; width];
            reading[width - 1] = n as u8;
            assert_eq!(
                got.lock().expect("the record").given,
                vec![(None, Some(Stream::Groundward), reading)],
                "converter {n} got the wrong reading"
            );
        }
    }

    /// Builds by hand a graph of computations joined as `links` says: what
    /// the tests of a stage want is the shape, and nothing else.
    ///
    /// # Arguments
    ///
    /// * `nodes` - The name of each node, every one a `compute`.
    /// * `links` - Each link, as the node it leaves and the one it reaches.
    ///
    /// # Returns
    ///
    /// The routes of that graph.
    fn shaped(nodes: &[&str], links: &[(&str, &str)]) -> Routes {
        use tcsprotocol::graph::{Destinations, Link, Node};
        Routes::of(&Graph {
            description: None,
            tcspecial: None,
            groups: Vec::new(),
            nodes: nodes
                .iter()
                .map(|name| Node {
                    name: name.to_string(),
                    node_type: "compute".to_string(),
                    group: None,
                    attributes: Default::default(),
                })
                .collect(),
            links: links
                .iter()
                .map(|(from, to)| Link {
                    from: from.to_string(),
                    to: Destinations::of(vec![to.to_string()]),
                    comment: None,
                })
                .collect(),
            commands: Vec::new(),
            files: Vec::new(),
            homes: Default::default(),
            placed: Default::default(),
            set_aside: Default::default(),
            named: Default::default(),
            exports: Default::default(),
            includes: Vec::new(),
            parts: Default::default(),
            datasheets: Default::default(),
        })
    }

    /// What happened, in the order it happened, across every thread.
    type Events = Arc<TestLock<Vec<String>>>;

    /// A node that takes `slow` over a read and over a delivery, saying when
    /// each happened.
    struct Slow {
        name: &'static str,
        slow: tcsos::time::Duration,
        events: Events,
    }

    impl Port for Slow {
        fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
            tcsos::thread::sleep(self.slow);
            self.events
                .lock()
                .unwrap()
                .push(format!("read {}", self.name));
            buffer[0] = 7;
            Ok(Taken::of(1))
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            self.events
                .lock()
                .unwrap()
                .push(format!("given {}", self.name));
            tcsos::thread::sleep(self.slow);
            Ok(())
        }
    }

    /// Makes a [`Slow`] node that takes 200 ms over a read and a delivery.
    ///
    /// # Arguments
    ///
    /// * `name`   - What it calls itself in the events.
    /// * `events` - Where it says when it was read and when given something.
    ///
    /// # Returns
    ///
    /// The node, as the port the fabric holds.
    fn slow(name: &'static str, events: &Events) -> Box<dyn Port> {
        Box::new(Slow {
            name,
            slow: tcsos::time::Duration::from_millis(200),
            events: events.clone(),
        })
    }

    /// A group's reads are made at once, each on its node's own thread: three
    /// reads of 200 ms take about 200 ms, not 600.
    ///
    /// And every reading is taken before any is delivered, which is the
    /// order a group exists for: a computation over the three is a
    /// computation over one moment.
    #[test]
    fn a_groups_reads_are_made_at_once_and_all_before_any_is_delivered() {
        let events: Events = Default::default();
        let mut fabric = Fabric::new(
            shaped(
                &["s1", "s2", "s3", "sink"],
                &[("s1", "sink"), ("s2", "sink"), ("s3", "sink")],
            ),
            64,
        );
        fabric.hold("s1", slow("s1", &events));
        fabric.hold("s2", slow("s2", &events));
        fabric.hold("s3", slow("s3", &events));
        // Quick to give to, so that what is timed is the reads.
        fabric.hold(
            "sink",
            Box::new(Slow {
                name: "sink",
                slow: tcsos::time::Duration::ZERO,
                events: events.clone(),
            }),
        );

        let started = tcsos::time::Instant::now();
        let moved = fabric.pump_group(&[
            "s1".to_string(),
            "s2".to_string(),
            "s3".to_string(),
        ]);
        let took = started.elapsed();

        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(moved.delivered, 3, "every reading arrives");
        assert!(
            took < tcsos::time::Duration::from_millis(450),
            "three 200 ms reads took {took:?}: they were made one after another"
        );
        let happened: Vec<String> = events.lock().unwrap().clone();
        assert_eq!(happened.len(), 6, "{happened:?}");
        assert!(
            happened[..3].iter().all(|event| event.starts_with("read"))
                && happened[3..].iter().all(|event| event == "given sink"),
            "every reading should be taken before any is delivered: \
             {happened:?}"
        );
    }

    /// The destinations of a wave are given their data at once: one reading
    /// to three slow destinations takes about one destination's time.
    #[test]
    fn a_waves_deliveries_are_made_at_once() {
        let events: Events = Default::default();
        let mut fabric = Fabric::new(
            shaped(
                &["source", "d1", "d2", "d3"],
                &[("source", "d1"), ("source", "d2"), ("source", "d3")],
            ),
            64,
        );
        fabric.hold("d1", slow("d1", &events));
        fabric.hold("d2", slow("d2", &events));
        fabric.hold("d3", slow("d3", &events));

        let started = tcsos::time::Instant::now();
        let moved = fabric.deliver("source", &[1]);
        let took = started.elapsed();

        assert_eq!(moved.delivered, 3, "{moved:?}");
        assert!(
            took < tcsos::time::Duration::from_millis(450),
            "three 200 ms deliveries took {took:?}: they were made one after \
             another"
        );
    }

    /// A port that panics is a failure of its node, reported against it, and
    /// not a stage that never ends: the other destinations get their data,
    /// and the next pass runs.
    #[test]
    fn a_port_that_panics_is_reported_and_the_pass_goes_on() {
        struct Panics;

        impl Port for Panics {
            fn take(&mut self, _buffer: &mut [u8]) -> Result<Taken, String> {
                Ok(Taken::NOTHING)
            }

            fn give(
                &mut self,
                _arriving: Arriving<'_>,
                _data: &[u8],
            ) -> Result<(), String> {
                panic!("a fault in this port");
            }
        }

        let mut fabric = Fabric::new(
            shaped(
                &["source", "bad", "good"],
                &[("source", "bad"), ("source", "good")],
            ),
            64,
        );
        fabric.hold("bad", Box::new(Panics));
        let (good, port) = recorder();
        fabric.hold("good", port);

        for pass in 1..=2 {
            let moved = fabric.deliver("source", &[pass]);
            assert_eq!(moved.refused.len(), 1, "{:?}", moved.refused);
            assert_eq!(moved.refused[0].0, "bad");
            assert!(
                moved.refused[0].1.contains("panicked"),
                "{:?}",
                moved.refused
            );
            assert_eq!(good.lock().unwrap().given.len(), pass as usize);
        }
    }
}
