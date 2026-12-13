//! What each node's state is, and how a command reaches a node that is busy.
//!
//! A node is enabled or disabled, and which it is belongs to the node rather
//! than to the pass. That is deliberate: the command interpreter runs on a
//! thread of its own so that a command is answered while the pass is running,
//! and a state the pass held would be a state the interpreter has to wait for
//! -- which would put the command back behind the pass and lose the whole
//! point of the separate thread. So a state is an atomic the interpreter
//! stores into and the pass loads, and neither waits for the other.
//!
//! # The wakeup descriptor
//!
//! Nothing in a pass waits for data to arrive -- a node's thread waits for it
//! between passes, and a pass reads what has come -- but some
//! operations contain a wait of their own: a `process` computation waits for
//! its program's answer up to the deadline the configuration gives it, and a
//! write to a part that is not ready can wait on the part. A disable that had
//! to wait those out would arrive up to a timeout late, which on a part that
//! has stopped answering is exactly when it is wanted.
//!
//! So every node has a descriptor of its own that disabling writes a byte to.
//! A port's wait has that descriptor in its poll set beside the endpoint's, so
//! the wait returns at once and the operation is abandoned where it stands.
//!
//! # Why a pipe
//!
//! An eventfd would do and would cost one descriptor instead of two. A pipe is
//! used because it is what [`crate::endpoint`]'s waits already take: one
//! mechanism, understood in one way, in a program where the thing being woken
//! is a `poll` somebody has to be able to reason about.
//! Both ends are non-blocking, so a poke cannot block when nothing has drained
//! the pipe and a drain cannot block when nothing has poked it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tcsos::time::Duration;
use tcsos::wait::{Ready, Source, Wakeup, Watch};

use tcsprotocol::consolidation::{ConsolidatorCounts, InputCounts};
use tcsprotocol::graph::Graph;
use tcsprotocol::node::vehicle::compute::Triggers;
use tcsprotocol::{DHSample, NodeCounts, NodeId, Timestamp};

/// What a port waits on beside its own descriptor, so that a wait inside an
/// operation can be abandoned.
///
/// A node has two kinds of wait in it. The waits for data are not waits at
/// all -- a descriptor is asked whether it is ready and a silent device reads
/// as nought bytes -- but an operation can contain a wait of its own: the
/// delay between a trigger and the read that answers it, and a `process`
/// computation's deadline. This is what makes those abandonable.
///
/// Carried down into the ports and into a computation's own waiting, which is
/// the convention [`crate::endpoint`]'s waits take: an endpoint is handed a
/// `cmd` and polls it beside the device's. The descriptor is readable
/// exactly while the node is disabled, and nothing but enabling the node drains
/// it, so a wait that finds it readable has been told to stop and not merely
/// nudged.
///
/// [`Abandon::nothing`] is a port nothing can disable -- a link to the ground,
/// or a port in a test -- whose waits run to their deadlines as they always
/// did.
#[derive(Debug, Clone, Default)]
pub struct Abandon {
    /// The node's wakeup, held so the descriptor cannot be closed while a
    /// wait has it in a poll set.
    wakeup: Option<Arc<Wakeup>>,
}

impl Abandon {
    /// A wait that nothing interrupts.
    pub fn nothing() -> Abandon {
        Abandon { wakeup: None }
    }

    /// Whether the wait should be given up now, without waiting at all.
    ///
    /// Asked before an operation starts a wait, so that a disable that
    /// arrived between stages is not followed by one more delay.
    pub fn asked(&self) -> bool {
        self.wait(Duration::ZERO)
    }

    /// What to put in a wait's set beside the node's own, where there is
    /// one.
    pub fn source(&self) -> Option<Source> {
        self.wakeup.as_ref().map(|wakeup| wakeup.source())
    }

    /// Waits `how_long`, or until the node is disabled, and says which
    /// happened.
    ///
    /// A disable that waited out a delay would arrive up to
    /// that delay late, which on a part that has stopped answering is exactly
    /// when it is wanted.
    ///
    /// A poll that fails is not treated as a disable. The failure is the
    /// poll's own -- a descriptor this closed, which cannot happen while the
    /// Arc above is held -- and abandoning the operation over it would stop a
    /// node nobody asked to stop.
    ///
    /// With no wakeup, as from [`Abandon::nothing`], this sleeps the whole
    /// `how_long` and never gives up.
    ///
    /// # Arguments
    ///
    /// * `how_long` - The longest to wait; zero asks without waiting.
    ///
    /// # Returns
    ///
    /// `true` for "give up": the node has been disabled and the operation
    /// stops where it stands. `false` when the time ran out first.
    pub fn wait(&self, how_long: Duration) -> bool {
        let Some(wakeup) = self.wakeup.as_ref() else {
            if !how_long.is_zero() {
                tcsos::thread::sleep(how_long);
            }
            return false;
        };

        // The source is the Wakeup's this holds an Arc of, which therefore
        // outlives the wait.
        let mut set = [Watch::new(wakeup.source(), Ready::READ)];
        matches!(tcsos::wait::wait(&mut set, Some(how_long)), Ok(n) if n > 0)
    }
}

/// What the loop waits on between passes, so that work can interrupt it.
///
/// A pass works out how long until the next thing is due and waits that long,
/// which may be seconds. Something that wants the pass sooner -- a command
/// that has to be acted on between stages -- pokes this, and the wait ends.
/// Without it a START_NODE would be answered when the next group came due,
/// which in a configuration read every ten seconds is nine seconds of a
/// ground station wondering whether its command arrived.
///
/// Drained after each wait, unlike a node's [`Abandon`]: a node stays disabled
/// until it is enabled, so its descriptor stays readable, where a nudge is one
/// event and a loop that never cleared it would spin.
#[derive(Debug, Clone)]
pub struct Nudge(Arc<Wakeup>);

impl Nudge {
    pub fn new() -> std::io::Result<Nudge> {
        Ok(Nudge(Arc::new(Wakeup::new()?)))
    }

    /// Asks for the wait to end now.
    pub fn poke(&self) {
        self.0.poke();
    }

    /// Waits up to `how_long`, or until something pokes this.
    ///
    /// A poll rather than a sleep, which is the whole point, and the pipe is
    /// drained afterwards whether it was the poke or the clock that ended the
    /// wait: anything in it has been dealt with by the pass that follows. A
    /// signal ends the wait too, the one that stops the vehicle being looked
    /// for next.
    ///
    /// # Arguments
    ///
    /// * `how_long` - The longest to wait, `None` for as long as it takes;
    ///                zero only drains the pipe.
    pub fn wait(&self, how_long: Option<Duration>) {
        if how_long != Some(Duration::ZERO) {
            // The source is the Wakeup's this holds an Arc of, which
            // therefore outlives the wait.
            let mut set = [Watch::new(self.0.source(), Ready::READ)];
            if let Err(e) = tcsos::wait::wait(&mut set, how_long) {
                if e.kind() != std::io::ErrorKind::Interrupted {
                    log::error!("cannot wait for the next pass: {e}");
                }
            }
        }
        self.0.drain();
    }
}

/// How an operation went, for the count it belongs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It happened, carrying this many bytes.
    Moved(usize),
    /// It was attempted and failed.
    Failed,
}

/// What a node has moved, counted as it moves.
///
/// Atomics, for the reason the enabled flag is one: the command interpreter
/// reads these from a thread of its own while the pass is writing them, and a
/// pass that had to take a lock the interpreter also takes would be a pass the
/// interpreter could stall.
///
/// Relaxed ordering throughout. These are counts an operator reads, not a
/// handshake: nothing decides anything by them, and a reader that saw the
/// bytes of a transfer before its count would be reading a number that is
/// about to be right. What matters is that none is lost, which the atomic
/// addition gives on its own.
///
/// They survive a disable, because what they say is what this node has done
/// since the vehicle started: see [`tcsprotocol::NodeCounts`].
#[derive(Debug, Default)]
pub struct Counters {
    taken_bytes: AtomicU64,
    reads: AtomicU64,
    reads_failed: AtomicU64,
    given_bytes: AtomicU64,
    writes: AtomicU64,
    writes_failed: AtomicU64,
    dropped: AtomicU64,
    asks: AtomicU64,
    asks_failed: AtomicU64,
    strangers: AtomicU64,
    /// Microseconds since the epoch, or nought for a node that has moved
    /// nothing. Nought and not a sentinel: the epoch is not a time anything
    /// here will move something at, and `None` is what it becomes on the way
    /// out.
    last_moved: AtomicU64,
}

impl Counters {
    fn moved(&self, at: Timestamp) {
        self.last_moved.store(at.micros(), Ordering::Relaxed);
    }

    /// Reads the counts, as the ground is told them.
    ///
    /// # Returns
    ///
    /// Every count, and the time of the last move or `None` for a node that
    /// has moved nothing.
    pub fn counts(&self) -> NodeCounts {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        NodeCounts {
            taken_bytes: read(&self.taken_bytes),
            reads: read(&self.reads),
            reads_failed: read(&self.reads_failed),
            given_bytes: read(&self.given_bytes),
            writes: read(&self.writes),
            writes_failed: read(&self.writes_failed),
            dropped: read(&self.dropped),
            asks: read(&self.asks),
            asks_failed: read(&self.asks_failed),
            strangers: read(&self.strangers),
            last_moved: match read(&self.last_moved) {
                0 => None,
                micros => Some(Timestamp { micros }),
            },
        }
    }
}

/// What a consolidator has sent, and how often each input went into a datum
/// held or as its default, counted as it sends: see
/// [`tcsprotocol::consolidation::ConsolidatorCounts`].
///
/// Atomics, as [`Counters`] are and for the same reason: the port writes
/// them in the pass and the command interpreter reads them on a thread of
/// its own. One for each input, made as the port is, so counting allocates
/// nothing.
#[derive(Debug)]
pub struct ConsolidatorCounters {
    /// The datums sent.
    sent: AtomicU64,
    /// Those sent with every input new.
    sent_all_new: AtomicU64,
    /// Those sent as the interval came round.
    sent_interval: AtomicU64,
    /// Those sent because something arrived at `moc-in`.
    sent_moc: AtomicU64,
    /// Readings refused for not being of their input's type.
    refused: AtomicU64,
    /// Each input's, in the order of the consolidator's `world-in`: the
    /// datums it went into held, and those it went into as its default.
    inputs: Vec<(AtomicU64, AtomicU64)>,
}

impl ConsolidatorCounters {
    /// Makes the counters of a consolidator with `inputs` inputs, every one
    /// nought.
    ///
    /// # Arguments
    ///
    /// * `inputs` - How many inputs it has.
    ///
    /// # Returns
    ///
    /// The counters.
    pub fn new(inputs: usize) -> ConsolidatorCounters {
        ConsolidatorCounters {
            sent: AtomicU64::new(0),
            sent_all_new: AtomicU64::new(0),
            sent_interval: AtomicU64::new(0),
            sent_moc: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            inputs: (0..inputs)
                .map(|_| (AtomicU64::new(0), AtomicU64::new(0)))
                .collect(),
        }
    }

    /// Counts a datum sent: under each trigger that fired, and under each
    /// input that went into it held or as its default.
    ///
    /// # Arguments
    ///
    /// * `fired`  - The triggers that fired in the pass it was sent at.
    /// * `states` - What each input's value was as it went into the datum,
    ///              in the order of the inputs.
    pub fn sent(
        &self,
        fired: Triggers,
        states: impl Iterator<
            Item = crate::node::vehicle::compute::consolidator::Fresh,
        >,
    ) {
        use crate::node::vehicle::compute::consolidator::Fresh;
        let add = |counter: &AtomicU64| {
            counter.fetch_add(1, Ordering::Relaxed);
        };
        add(&self.sent);
        if fired.all_new {
            add(&self.sent_all_new);
        }
        if fired.interval {
            add(&self.sent_interval);
        }
        if fired.moc {
            add(&self.sent_moc);
        }
        for ((held, none), state) in self.inputs.iter().zip(states) {
            match state {
                Fresh::Held => add(held),
                Fresh::Default => add(none),
                Fresh::New => {}
            }
        }
    }

    /// Counts a reading refused for not being of its input's type.
    pub fn refused(&self) {
        self.refused.fetch_add(1, Ordering::Relaxed);
    }

    /// Reads the counts that are the whole consolidator's.
    ///
    /// # Returns
    ///
    /// The counts, as the ground is told them.
    pub fn counts(&self) -> ConsolidatorCounts {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        ConsolidatorCounts {
            sent: read(&self.sent),
            sent_all_new: read(&self.sent_all_new),
            sent_interval: read(&self.sent_interval),
            sent_moc: read(&self.sent_moc),
            refused: read(&self.refused),
        }
    }

    /// Reads the inputs' counts from the `first`, into `out`, as many as
    /// it holds.
    ///
    /// # Arguments
    ///
    /// * `first` - The position of the first input to read.
    /// * `out`   - Where they go, from its start.
    ///
    /// # Returns
    ///
    /// How many inputs there are in all, and how many were read into
    /// `out`: none for a `first` at or past the last.
    pub fn inputs(
        &self,
        first: usize,
        out: &mut [InputCounts],
    ) -> (usize, usize) {
        let from = self.inputs.get(first..).unwrap_or(&[]);
        let mut told = 0;
        for (slot, (held, none)) in out.iter_mut().zip(from) {
            *slot = InputCounts {
                held: held.load(Ordering::Relaxed),
                none: none.load(Ordering::Relaxed),
            };
            told += 1;
        }
        (self.inputs.len(), told)
    }
}

/// The last datum each way, for an operator who wants the bytes rather than a
/// count of them.
///
/// Behind a mutex rather than an atomic, a sample being forty-odd bytes. Taken
/// with `try_lock` where it is recorded: keeping a sample is best effort, and
/// the path that moves device data does not wait for a reader of the samples
/// to finish. A lost sample costs one stale line on a display, where a blocked
/// pass costs data.
#[derive(Debug, Default)]
pub struct Samples {
    /// The last thing the vehicle took from this node.
    pub taken: DHSample,
    /// And the last thing it gave it.
    pub given: DHSample,
}

/// One node's state.
///
/// Shared between the command interpreter's thread and the pass, which is why
/// the flag is an atomic and not a field behind a lock: see the module note.
#[derive(Debug)]
pub struct NodeState {
    /// What the node is called, for a message about it.
    name: Arc<str>,
    /// Its node id, which is what a command names it by.
    id: NodeId,
    /// Whether the pass may read it, ask it or deliver to it.
    enabled: AtomicBool,
    /// Whether its thread could not be started, which is why it is
    /// disabled: set where that is found and cleared once one runs, for
    /// QUERY_NODE to say.
    threadless: AtomicBool,
    /// The descriptor a disable wakes it through.
    ///
    /// Behind an `Arc` because the ports hold it too: a wait inside one of
    /// this node's operations has it in its poll set, and a descriptor closed
    /// while a poll held it would be a poll on nothing.
    wakeup: Arc<Wakeup>,
    /// What it has moved since the vehicle started.
    counters: Counters,
    /// The last datum each way.
    samples: Mutex<Samples>,
    /// A consolidator's own counters, given by its port as it opens; never
    /// set for any other node.
    consolidator: OnceLock<Arc<ConsolidatorCounters>>,
    /// Whether the ground may start and stop it: see
    /// [`tcsprotocol::graph::starts_and_stops`]. Fixed when the state is
    /// made, because a node's type is.
    switchable: bool,
}

impl NodeState {
    /// Makes a node's state as it comes up: enabled.
    ///
    /// Every node of a checked configuration is opened when the vehicle starts
    /// and runs until it is stopped, because what a graph describes is a
    /// system that works as a whole -- telemetry reaches the ground with no
    /// ground station having said anything, which is what a vehicle out of
    /// contact has to do. Nodes that came up idle and were told which to start
    /// would suit a set of separately useful devices, and do not suit a graph
    /// whose links describe one machine.
    ///
    /// # Arguments
    ///
    /// * `name` - What the node is called, for messages about it.
    /// * `id`   - Its node id, which commands name it by.
    ///
    /// # Returns
    ///
    /// The state, enabled and switchable, with nothing counted.
    ///
    /// # Errors
    ///
    /// The error making its [`Wakeup`]'s pipe failed with.
    pub fn new(name: &str, id: NodeId) -> std::io::Result<NodeState> {
        Ok(NodeState {
            name: name.into(),
            id,
            enabled: AtomicBool::new(true),
            threadless: AtomicBool::new(false),
            wakeup: Arc::new(Wakeup::new()?),
            counters: Counters::default(),
            samples: Mutex::new(Samples::default()),
            switchable: true,
            consolidator: OnceLock::new(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its name, shared: what work about it is handed over by, which copies
    /// a count rather than the name.
    pub fn shared_name(&self) -> Arc<str> {
        Arc::clone(&self.name)
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    /// Gives this node the counters its consolidator's port keeps, so that
    /// QUERY_CONSOLIDATOR can read them. Once, as the port opens; a second
    /// is ignored, there being one port to a node.
    ///
    /// # Arguments
    ///
    /// * `counters` - The port's counters.
    pub fn consolidates(&self, counters: Arc<ConsolidatorCounters>) {
        let _ = self.consolidator.set(counters);
    }

    /// The counters of a consolidator, or `None` for any other node.
    pub fn consolidator(&self) -> Option<&ConsolidatorCounters> {
        self.consolidator.get().map(Arc::as_ref)
    }

    /// Whether the ground may start and stop this node.
    pub fn is_switchable(&self) -> bool {
        self.switchable
    }

    /// Whether the pass may touch this node.
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Let the pass touch it again.
    ///
    /// Enabling one that is enabled is success and changes nothing, a command
    /// that arrives twice being the ordinary case on a link with latency.
    pub fn enable(&self) {
        self.enabled.store(true, Ordering::SeqCst);
        // Whatever a previous disable put in the pipe, so that the next wait
        // this node makes is not woken by a disable that has been answered.
        self.wakeup.drain();
    }

    /// Stop the pass touching it, at once.
    ///
    /// The flag first and the poke second, which is the order that matters: a
    /// wait woken before the flag was down would look up, find the node
    /// enabled and carry on waiting, and the disable would arrive a timeout
    /// later after all.
    pub fn disable(&self) {
        self.enabled.store(false, Ordering::SeqCst);
        self.wakeup.poke();
    }

    /// Says whether this node is without its thread: see
    /// `runtime::system`, which leaves such a node disabled.
    ///
    /// # Arguments
    ///
    /// * `without` - Whether its thread could not be started.
    pub fn set_threadless(&self, without: bool) {
        self.threadless.store(without, Ordering::SeqCst);
    }

    /// Whether this node is without its thread.
    pub fn is_threadless(&self) -> bool {
        self.threadless.load(Ordering::SeqCst)
    }

    /// What to put in this node's waits' sets.
    pub fn source(&self) -> Source {
        self.wakeup.source()
    }

    /// What this node has moved, as the ground is told it.
    pub fn counts(&self) -> NodeCounts {
        self.counters.counts()
    }

    /// Gives the last datum each way, for an operator who wants the bytes.
    ///
    /// A lock that cannot be had gives nothing rather than waiting: the
    /// samples are best effort, and a reader is not a reason to hold up the
    /// pass that is writing them.
    ///
    /// # Returns
    ///
    /// A copy of the samples, or empty ones when the lock was held.
    pub fn samples(&self) -> Samples {
        match self.samples.try_lock() {
            Ok(held) => Samples {
                taken: held.taken,
                given: held.given,
            },
            Err(_) => Samples::default(),
        }
    }

    /// Records what the vehicle took from this node.
    ///
    /// # Arguments
    ///
    /// * `how` - The read's outcome: the bytes it moved, or a failure.
    pub fn took(&self, how: Outcome) {
        match how {
            Outcome::Moved(bytes) => {
                self.counters
                    .taken_bytes
                    .fetch_add(bytes as u64, Ordering::Relaxed);
                self.counters.reads.fetch_add(1, Ordering::Relaxed);
                self.counters.moved(Timestamp::now());
            }
            Outcome::Failed => {
                self.counters.reads_failed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Records what the vehicle gave this node.
    ///
    /// # Arguments
    ///
    /// * `how` - The write's outcome: the bytes it moved, or a failure.
    pub fn gave(&self, how: Outcome) {
        match how {
            Outcome::Moved(bytes) => {
                self.counters
                    .given_bytes
                    .fetch_add(bytes as u64, Ordering::Relaxed);
                self.counters.writes.fetch_add(1, Ordering::Relaxed);
                self.counters.moved(Timestamp::now());
            }
            Outcome::Failed => {
                self.counters.writes_failed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Datagrams turned away from this node's socket as a stranger's.
    pub fn strangers(&self, count: u64) {
        self.counters.strangers.fetch_add(count, Ordering::Relaxed);
    }

    /// A delivery dropped because this node is disabled.
    pub fn dropped(&self) {
        self.counters.dropped.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts a trigger sent to this node, or one it would not take.
    ///
    /// # Arguments
    ///
    /// * `how` - Whether the trigger went (its size is not counted) or
    ///           failed.
    pub fn asked(&self, how: Outcome) {
        match how {
            Outcome::Moved(_) => {
                self.counters.asks.fetch_add(1, Ordering::Relaxed);
            }
            Outcome::Failed => {
                self.counters.asks_failed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Keeps the last datum taken from this node.
    pub fn sample_taken(&self, data: &[u8]) {
        if let Ok(mut held) = self.samples.try_lock() {
            held.taken.record(data);
        }
    }

    /// Keeps the last datum given this node.
    pub fn sample_given(&self, data: &[u8]) {
        if let Ok(mut held) = self.samples.try_lock() {
            held.given.record(data);
        }
    }

    /// What this node's ports wait on beside their own descriptors.
    ///
    /// Given to a port when it is opened, so that a wait inside one of its
    /// operations ends the moment the node is disabled: see [`Abandon`].
    pub fn abandon(&self) -> Abandon {
        Abandon {
            wakeup: Some(self.wakeup.clone()),
        }
    }
}

/// Every node's state, by name and by id.
///
/// Built once, from the graph, and shared: the command interpreter holds it to
/// change a state and the pass holds it to read one. Both tables are over the
/// same `Arc`s, so there is one state per node however it is reached.
#[derive(Debug, Default)]
pub struct NodeStates {
    by_name: BTreeMap<String, Arc<NodeState>>,
    /// Indexed by node id, which is a node's position: see
    /// [`tcsprotocol::graph::telemetry::ids`].
    by_id: Vec<Arc<NodeState>>,
}

impl NodeStates {
    /// Makes a state for every node of this configuration.
    ///
    /// Ids from `telemetry::ids`, which is the one algorithm that gives them:
    /// two tables computed separately could drift apart, and the drift would
    /// show as commands about the wrong node rather than as an error.
    ///
    /// # Arguments
    ///
    /// * `graph` - The configuration whose nodes are given states.
    ///
    /// # Returns
    ///
    /// The states, each enabled, switchable as its node's type says.
    ///
    /// # Errors
    ///
    /// The error making a node's [`Wakeup`] failed with.
    pub fn of(graph: &Graph) -> std::io::Result<NodeStates> {
        let ids = tcsprotocol::graph::telemetry::ids(graph);
        let mut states = NodeStates::default();
        // In id order, so that `by_id` can be indexed by the id itself.
        let mut in_order: Vec<(usize, &str)> =
            ids.iter().map(|(name, &id)| (id, name.as_str())).collect();
        in_order.sort_unstable();
        for (id, name) in in_order {
            let mut state = NodeState::new(name, NodeId::of(id))?;
            state.switchable = graph
                .nodes
                .iter()
                .find(|node| node.name == name)
                .is_none_or(|node| {
                    tcsprotocol::graph::starts_and_stops(&node.node_type)
                });
            let state = Arc::new(state);
            states.by_name.insert(name.to_string(), state.clone());
            states.by_id.push(state);
        }
        Ok(states)
    }

    /// How many nodes have a state here.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// The state of the node with this id, or `None` for an id the
    /// configuration does not have.
    ///
    /// A fixed-length field holds any number, so an id out of range is a thing
    /// to answer rather than a thing that failed to parse: the caller says
    /// which id and how many nodes there are.
    pub fn at(&self, id: NodeId) -> Option<&Arc<NodeState>> {
        self.by_id.get(id.position())
    }

    /// And by name, for the pass, which knows nodes by name.
    pub fn named(&self, name: &str) -> Option<&Arc<NodeState>> {
        self.by_name.get(name)
    }

    /// Whether the pass may touch this node.
    ///
    /// A name with no state is enabled. Every node of the graph has one, so
    /// the names that reach this without one are the links to the ground the
    /// system holds beside the nodes -- a device's telemetry link is not a
    /// node the ground can stop, and the node that feeds it is.
    pub fn is_enabled(&self, name: &str) -> bool {
        self.by_name
            .get(name)
            .is_none_or(|state| state.is_enabled())
    }

    /// Lists the nodes that are disabled, for a message.
    ///
    /// # Returns
    ///
    /// Their names, in node id order.
    pub fn disabled(&self) -> Vec<&str> {
        self.by_id
            .iter()
            .filter(|state| !state.is_enabled())
            .map(|state| state.name())
            .collect()
    }
}

/// What the fabric asks about a node, and tells about it.
///
/// The enabled answer is the one the command interpreter set, read without
/// taking anything: a pass that had to take a lock the interpreter also takes
/// would be a pass the interpreter could stall, which is the thing the
/// separate thread was for. The counts go the other way, written by the pass
/// and read by the interpreter, and are atomics for the same reason.
///
/// A name with no state is a link to the ground rather than a node, and
/// nothing is counted for it: what reaches the ground is counted at the node
/// that produced it, and counting the link as well would be the same bytes
/// twice.
impl crate::runtime::fabric::Watch for NodeStates {
    fn is_enabled(&self, node: &str) -> bool {
        NodeStates::is_enabled(self, node)
    }

    fn took(&self, node: &str, how: Outcome) {
        if let Some(state) = self.named(node) {
            state.took(how);
        }
    }

    fn gave(&self, node: &str, how: Outcome) {
        if let Some(state) = self.named(node) {
            state.gave(how);
        }
    }

    fn dropped(&self, node: &str) {
        if let Some(state) = self.named(node) {
            state.dropped();
        }
    }

    fn asked(&self, node: &str, how: Outcome) {
        if let Some(state) = self.named(node) {
            state.asked(how);
        }
    }

    fn strangers(&self, node: &str, count: u64) {
        if let Some(state) = self.named(node) {
            state.strangers(count);
        }
    }

    fn sample_taken(&self, node: &str, data: &[u8]) {
        if let Some(state) = self.named(node) {
            state.sample_taken(data);
        }
    }

    fn sample_given(&self, node: &str, data: &[u8]) {
        if let Some(state) = self.named(node) {
            state.sample_given(data);
        }
    }

    fn id_of(&self, node: &str) -> Option<NodeId> {
        self.named(node).map(|state| state.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Disabling a node wakes it; enabling it leaves nothing behind.
    #[test]
    fn disabling_a_node_wakes_it_and_enabling_it_clears_the_wake() {
        let state = NodeState::new("sensor", NodeId::of(3)).expect("a state");
        assert!(state.is_enabled(), "a node comes up enabled");
        assert_eq!(state.id(), NodeId::of(3));

        let readable = || {
            let mut set = [Watch::new(state.source(), Ready::READ)];
            tcsos::wait::wait_ms(&mut set, 0).expect("a wait") == 1
        };

        assert!(!readable(), "nothing has disabled it");
        state.disable();
        assert!(!state.is_enabled());
        assert!(readable(), "a disable reaches a node that is waiting");

        // Twice is a state and not an action: a command that arrives twice, or
        // whose answer was lost, is the ordinary case on a link with latency.
        state.disable();
        assert!(!state.is_enabled());

        state.enable();
        assert!(state.is_enabled());
        assert!(
            !readable(),
            "an enabled node's next wait must not be woken by the disable \
             before it"
        );
    }

    /// Every node of a configuration has a state, numbered as its telemetry
    /// is.
    ///
    /// The ids are the node ids, which is the whole reason a command names a
    /// node by one: the id in a command and the port that node's telemetry
    /// arrives on are the same number.
    #[test]
    fn every_node_has_a_state_numbered_as_its_telemetry_is() {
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
        let graph = Graph::load(&path).expect("it reads");

        let states = NodeStates::of(&graph).expect("states");
        assert_eq!(states.len(), 2);

        let ids = tcsprotocol::graph::telemetry::ids(&graph);
        for (name, &id) in &ids {
            let by_id = states.at(NodeId::of(id)).expect("that id");
            assert_eq!(by_id.name(), name, "id {id} is {name}");
            // And the same state however it is reached, which is what makes
            // the interpreter's store and the pass's load one fact.
            assert!(Arc::ptr_eq(by_id, states.named(name).expect("that name")));
        }

        // An id the configuration does not have is nothing rather than a
        // panic: a fixed-length field holds any number, so this is a thing to
        // answer.
        assert!(states.at(NodeId::of(2)).is_none());
        assert!(states.at(NodeId::of(u32::MAX as usize)).is_none());

        // Everything is enabled, and a name that is not a node -- a link to
        // the ground -- reads as enabled too: it is not something the ground
        // can stop, and the node feeding it is.
        assert!(states.disabled().is_empty());
        assert!(states.is_enabled("inside"));
        assert!(states.is_enabled("inside telemetry"));

        states.named("inside").expect("the node").disable();
        assert_eq!(states.disabled(), vec!["inside"]);
        assert!(!states.is_enabled("inside"));
        assert!(states.is_enabled("average"), "only the one named");
    }
}
