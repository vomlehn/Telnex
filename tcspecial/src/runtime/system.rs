//! A configuration, running.
//!
//! The piece that was missing between a checked graph and a vehicle doing
//! something: it opens a port for every node, holds them in a fabric, and
//! lets the schedule decide when each group is read. Everything it does is
//! done by the four pieces beside it -- this is the assembly and the loop, and
//! deliberately little else.
//!
//! # A pass
//!
//! One pass is: every group that is due, read in full and in order; then the
//! nodes that are in no group and have something, or are due; then the logs
//! flushed. Between passes the loop sleeps until a group or a node is due, a
//! device has sent something or the ground has asked for something: see
//! [`System::until_next_pass`]. A group is read
//! in full before anything else happens because that is what a group is for,
//! and each reading is delivered the moment it is taken -- so a converted
//! reading reaches the ground, the mean and the log before the next sensor is
//! read. The mean waits for its third input, which arrives in the same pass,
//! and the decision reaches the heaters in it too.
//!
//! # Why everything must open
//!
//! A vehicle starts only if every node opens, and the complaint lists every
//! reason rather than the first. The configuration was checked on the ground,
//! so a failure here is the hardware: a chip whose lines another program
//! holds, a bus that is not there. Carrying on without one node sounds kinder
//! and is not -- a thermostat whose third sensor did not open would hold its
//! last decision for ever, because a mean over three inputs waits for three,
//! and nothing in the telemetry would say that is why. An operator who wants
//! to fly without a sensor changes the configuration, which is checkable,
//! visible in the diagram and recorded in the beacon's digest.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tcsos::sync::mpsc::{Receiver, SyncSender};
use tcsos::time::{Duration, Instant};

use tcsprotocol::graph::telemetry::{Reaches, Telemetered};
use tcsprotocol::graph::Graph;
use tcsprotocol::link_type::Count;

use std::sync::Arc;

use crate::endpoint::{bind_oc_pair, CcsdsWriter, EndpointWritable};
use crate::node::vehicle::compute::consolidator::ConsolidatorPort;
use crate::node::vehicle::compute::rectangular_wave::RectangularWavePort;
use crate::node::vehicle::framing::Codec;
use crate::node::vehicle::log::LogNode;
use crate::runtime::bus::{Bus, BusDownlink, BusGatewayPort};
use crate::runtime::fabric::{Arriving, Fabric, Moved, Port, Read, Taken};
use crate::runtime::matched::Matched;
use crate::runtime::node_state::{Abandon, NodeStates, Nudge};
use crate::runtime::port::{
    AppPort, ComputePort, EndpointPort, FramingPort, LogPort, NullPort,
    PingPort, TeePort, Use,
};
use crate::runtime::route::Routes;
use crate::runtime::schedule::Schedule;
use crate::segsend::SegSend;

/// What the command interpreter asks the pass to do.
///
/// Opening a device takes time and can fail, so it is not done on the thread
/// that reads commands: that thread hands the work over and answers when the
/// work is done, so a START_NODE opening a bus does not stop the next command
/// being read.
///
/// Disabling is here too, although the *stopping* of a node is not: that is a
/// flag and a poke, done where the command arrives, because a node the ground
/// has disabled must stop at once and not after the current read finishes.
/// What is left for the pass is releasing what the node held, which must not
/// happen while an operation is using it.
///
/// Nothing in it is made for it: a node is named by the name its state holds,
/// shared rather than copied, and an attribute and a value are in room of a
/// fixed size, as the SET_NODE carried them. So handing work over allocates
/// nothing; what the work itself takes is the pass's to say.
///
/// As large as a setting, for the reason `tcsprotocol::Command` is: a
/// setting boxed would be an allocation for each one handed over.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    /// Open this node again and let the pass touch it.
    Enable(Arc<str>),
    /// Release what it held, it having already been told to stop.
    Disable(Arc<str>),
    /// Set one of its attributes, as the configuration binds it.
    ///
    /// The pass's work and not the command interpreter's, because what it
    /// changes is a node's configuration: a node whose setpoint moved in the
    /// middle of a computation would be a node doing half of one thing and
    /// half of another.
    Set {
        node: Arc<str>,
        attribute: tcsprotocol::Attribute,
        value: tcsprotocol::Value,
    },
}

/// One piece of work, and the ticket its answer is matched to.
pub struct Job {
    pub work: Work,
    ticket: u64,
}

/// How a piece of work went, and which job it was.
type Answer = (u64, Result<(), String>);

/// How many jobs, and how many answers, the channels between the command
/// interpreter and the pass have room for. One is in flight at a time -- see
/// [`Workbench::ask`] -- and the rest is room for the answers to jobs whose
/// asker gave up waiting.
const JOBS_AT_ONCE: usize = 4;

/// The pass's end of the workbench: the jobs handed to it, and where it
/// answers them.
pub struct Desk {
    jobs: Receiver<Job>,
    answers: SyncSender<Answer>,
}

impl Desk {
    /// The next job, if there is one, without waiting.
    pub fn take(&self) -> Option<Job> {
        self.jobs.try_recv().ok()
    }

    /// The next job, waiting for it; `None` once nothing can hand one over.
    pub fn wait(&self) -> Option<Job> {
        self.jobs.recv().ok()
    }

    /// Says how a job went.
    ///
    /// Never waits: an answer with no room is one to a job nobody is waiting
    /// for any longer, which is not a reason to hold up the pass, and the
    /// work was done all the same.
    pub fn answer(&self, job: &Job, how: Result<(), String>) {
        let _ = self.answers.try_send((job.ticket, how));
    }
}

/// How the command interpreter hands work to the pass and waits for it.
///
/// Cheap to clone and safe to hold: everything in it is a channel or a
/// descriptor, and nothing the pass owns is reachable through it. The channels
/// are made once, with room for [`JOBS_AT_ONCE`], so handing a job over and
/// hearing how it went allocate nothing.
#[derive(Clone)]
pub struct Workbench {
    jobs: SyncSender<Job>,
    /// Where the pass's answers arrive. Behind a lock, which is also what
    /// keeps one job in flight at a time: a second asker waits for the first
    /// to be answered.
    answers: Arc<Mutex<Receiver<Answer>>>,
    /// The next job's ticket.
    tickets: Arc<AtomicU64>,
    nudge: Nudge,
}

/// How long to wait for the pass to do a piece of work.
///
/// Generous, because the work may be opening a device: what this is really for
/// is a pass that has stopped making passes at all, where waiting for ever
/// would take the command interpreter down with it. A ground station is better
/// told that the vehicle did not answer than left with a command in flight.
const WORK_DEADLINE: Duration = Duration::from_secs(10);

impl Workbench {
    /// A workbench and the jobs handed to it, for a caller that will do the
    /// work itself.
    ///
    /// What [`System`] makes for itself, made on its own: a test of the
    /// command interpreter wants to see which work a command caused, and a
    /// program that drives the pass some other way wants the same handover
    /// without this module's loop.
    ///
    /// # Returns
    ///
    /// The command interpreter's end and the pass's end of one handover.
    ///
    /// # Errors
    ///
    /// Why the nudge's descriptors could not be made.
    pub fn in_two() -> std::io::Result<(Workbench, Desk)> {
        let (jobs, taken) = tcsos::sync::mpsc::sync_channel(JOBS_AT_ONCE);
        let (answering, answers) =
            tcsos::sync::mpsc::sync_channel(JOBS_AT_ONCE);
        Ok((
            Workbench {
                jobs,
                answers: Arc::new(Mutex::new(answers)),
                tickets: Arc::new(AtomicU64::new(0)),
                nudge: Nudge::new()?,
            },
            Desk {
                jobs: taken,
                answers: answering,
            },
        ))
    }

    /// Asks the pass to do this, and waits until it has.
    ///
    /// The nudge is poked after the job is queued, so a pass waiting for the
    /// next group to come due takes the work now rather than when the group
    /// is read.
    ///
    /// Allocates nothing to hand the work over or to hear how it went; what
    /// the work takes is the pass's -- a START opens a device again, which
    /// allocates whatever the device needs to be open: see `System::reopen`.
    ///
    /// An answer to an earlier job, whose asker gave up waiting, is passed
    /// over: each answer carries its job's ticket, so a late one cannot be
    /// taken for this one's.
    ///
    /// # Arguments
    ///
    /// * `work` - What the pass is to do.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the pass has done it.
    ///
    /// # Errors
    ///
    /// Why the work was refused or failed, as the pass answered; or that the
    /// answers are lost (a lock poisoned), that the pass is no longer taking
    /// work, or that it did not answer within [`WORK_DEADLINE`].
    pub fn ask(&self, work: Work) -> Result<(), String> {
        let answers = self.answers.lock().map_err(|_| {
            "the command interpreter's answers are lost".to_string()
        })?;
        let ticket = self.tickets.fetch_add(1, Ordering::Relaxed);
        self.jobs.send(Job { work, ticket }).map_err(|_| {
            "the vehicle is no longer making passes".to_string()
        })?;
        self.nudge.poke();
        let deadline = Instant::now() + WORK_DEADLINE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match answers.recv_timeout(left) {
                Ok((answered, how)) if answered == ticket => return how,
                Ok(_) => continue,
                Err(_) => {
                    return Err(format!(
                        "the vehicle did not do it within {WORK_DEADLINE:?}"
                    ))
                }
            }
        }
    }
}

/// How a node is opened: the same call that opened everything at startup.
///
/// A type of its own because it is written down twice -- the field that holds
/// one and the parameter that supplies it -- and a closure's type spelled
/// twice is two places to keep in step.
type Opener = Box<
    dyn FnMut(
        &tcsprotocol::graph::Node,
        &Routes,
        &Abandon,
    ) -> Result<Box<dyn Port>, String>,
>;

/// Everything a configuration needs in order to run.
pub struct System {
    /// The nodes, and the table saying how they are joined.
    fabric: Fabric,
    /// When each group is next read.
    schedule: Schedule,
    /// The nodes that are in no group and produce something.
    polled: Vec<String>,
    /// Those of them that state how often, each with how its rate applies and
    /// when it is next due: see [`Pace`]. One not here sends on its own, and
    /// is read when its thread says it has sent something: see
    /// [`Fabric::wait_for`].
    paced: BTreeMap<String, (Pace, Instant)>,
    /// The logs, which are flushed at the end of a pass.
    logs: Vec<String>,
    /// The consolidators, which send at the end of a pass, each with where
    /// its datum is packed: as long as its largest, made as the
    /// configuration is loaded so that sending allocates nothing.
    consolidators: Vec<(String, Vec<u8>)>,
    /// What each node's state is, shared with whatever reads commands.
    ///
    /// The fabric holds the same `Arc` as its gate, so the pass asks the one
    /// table the command interpreter stores into: see
    /// [`crate::runtime::node_state`].
    states: Arc<NodeStates>,
    /// The configuration's nodes, by name, so that one can be opened again.
    ///
    /// Kept rather than looked up from the graph, which the caller owns and
    /// need not keep: a node the ground re-enables has to be opened from what
    /// the file said about it, and the file said it once.
    nodes: BTreeMap<String, tcsprotocol::graph::Node>,
    /// The routing, which opening a node needs as much as the node does.
    routes: Routes,
    /// What a node becomes, kept so that a node can become it again.
    ///
    /// The same function that opened everything at startup, because enabling a
    /// node is the same work as starting it was and must be able to fail the
    /// same ways.
    opener: Opener,
    /// The nodes whose threads could not be started, each left disabled
    /// until the ground enables it and its thread starts: while any is
    /// here, the vehicle's status says so (`vehicle_status::set_nodes`).
    threadless: BTreeSet<String>,
    /// Work the command interpreter has handed over, taken between stages.
    desk: Desk,
    /// How the interpreter asks for it, and wakes a pass that is waiting.
    bench: Workbench,
}

impl System {
    /// Opens everything this configuration describes.
    ///
    /// The graph is expected checked -- `Graph::check` first, or `tcs-verify`
    /// on the ground -- so what fails here is the hardware rather than the
    /// file. Every failure is reported, not the first: an operator holding a
    /// list of what is wrong can fix a vehicle in one pass of the hangar,
    /// where one error at a time is one trip each.
    ///
    /// Every log is opened with `segsend`, which is what its filled segments
    /// are handed to, and every link to the ground with `matched`, which
    /// holds back what it would send until the ground has matched this
    /// start: see [`Downlink`].
    ///
    /// # Arguments
    ///
    /// * `graph`   - The configuration, already checked.
    /// * `now`     - When the vehicle starts, from which every group and
    ///               paced node is first due.
    /// * `segsend` - What each log hands its filled segments to.
    /// * `matched` - Whether the ground has matched this start.
    /// * `bus`     - The software bus, for a configuration that answers over
    ///               one: each link to the ground publishes on it, and each
    ///               `gateway_cfs` node takes what it sends from it.
    ///
    /// # Returns
    ///
    /// The system, every node and every device's link to the ground open.
    ///
    /// # Errors
    ///
    /// Every reason a node or ground link would not open, or why a node's
    /// or the loop's wakeup descriptor could not be made.
    pub fn of(
        graph: &Graph,
        now: Instant,
        segsend: SegSend,
        matched: Matched,
        bus: Option<Bus>,
    ) -> Result<System, Vec<String>> {
        let nodes_bus = bus.clone();
        System::of_opening(
            graph,
            now,
            move |node, routes, abandon| {
                open(node, routes, abandon, &segsend, nodes_bus.as_ref())
            },
            |link| {
                open_ground_link(link, bus.as_ref()).map(|port| {
                    Box::new(Downlink::of(port, matched.clone()))
                        as Box<dyn Port>
                })
            },
        )
    }

    /// Opens everything, with `opener` deciding what a node becomes and
    /// `ground` what a device's link to the ground becomes.
    ///
    /// For the tests, which have no bus, no chip and no ground station: the
    /// assembly and the loop are what is worth testing here, and testing them
    /// against real hardware would be testing the hardware.
    ///
    /// # Arguments
    ///
    /// * `graph`  - The configuration, already checked.
    /// * `now`    - When the vehicle starts, from which every group and paced
    ///              node is first due.
    /// * `opener` - What a node becomes, given the node, the routing and the
    ///              descriptor that abandons its waits; kept, to open a node
    ///              again when the ground enables it.
    /// * `ground` - What a device's link to the ground becomes.
    ///
    /// # Returns
    ///
    /// The system, every node and every ground link held.
    ///
    /// # Errors
    ///
    /// Every reason `opener` or `ground` gave for refusing, or why a node's
    /// or the loop's wakeup descriptor could not be made.
    pub fn of_opening(
        graph: &Graph,
        now: Instant,
        mut opener: impl FnMut(
                &tcsprotocol::graph::Node,
                &Routes,
                &Abandon,
            ) -> Result<Box<dyn Port>, String>
            + 'static,
        mut ground: impl FnMut(&Telemetered) -> Result<Box<dyn Port>, String>,
    ) -> Result<System, Vec<String>> {
        let routes = Routes::of(graph);
        // Before anything opens, because a node's state is what decides
        // whether the pass touches it and every node has one from the start.
        let states =
            Arc::new(NodeStates::of(graph).map_err(|e| {
                vec![format!("a node's wakeup descriptor: {e}")]
            })?);
        let mut fabric = Fabric::new(routes.clone(), routes.most());
        fabric.watched_by(states.clone());
        let mut refused = Vec::new();
        let mut logs = Vec::new();
        let mut threadless = BTreeSet::new();
        let mut polled = Vec::new();
        let mut paced = BTreeMap::new();
        // Before the nodes, whose threads wake the loop through it.
        let (bench, desk) = Workbench::in_two()
            .map_err(|e| vec![format!("the loop's own wakeup: {e}")])?;

        for node in &graph.nodes {
            // What the heap held before the node was opened, so that what it
            // made can be told to the ground with its thread: see
            // `crate::runtime::thread::built`. What another thread made
            // meanwhile is counted with it, which as the vehicle starts is
            // little: the threads already started are waiting for work.
            let before = crate::runtime::memory::in_use();
            // The node's own wakeup goes into the port, so that a wait inside
            // one of its operations ends when the ground disables it.
            let abandon = states
                .named(&node.name)
                .map_or_else(Abandon::nothing, |state| state.abandon());
            match opener(node, &routes, &abandon) {
                Ok(port) => {
                    // What is polled and what is flushed, worked out while
                    // the node is in hand: a pass that asked these questions
                    // of every node every time would ask them thousands of
                    // times an hour for an answer that cannot change.
                    if is_polled(node, &routes, port.as_ref()) {
                        polled.push(node.name.clone());
                        if let Some(pace) = pace_of(node) {
                            // Due at once, as a group is: a vehicle that has
                            // just started reads everything before settling
                            // into its intervals.
                            paced.insert(node.name.clone(), (pace, now));
                        }
                    }
                    if node.node_type == "log" {
                        logs.push(node.name.clone());
                    }
                    // A consolidator's counters, which the command
                    // interpreter reads through the node's state.
                    if let (Some(counters), Some(state)) =
                        (port.consolidator_counters(), states.named(&node.name))
                    {
                        state.consolidates(counters);
                    }
                    match fabric.try_hold(&node.name, port) {
                        Ok(()) => note_built(&fabric, &node.name, before),
                        Err(why) if ends_without_thread(&node.node_type) => {
                            log::error!(
                                "\"{}\": {why}; the ground could not see the \
                                 vehicle without this ping node, so the \
                                 vehicle ends",
                                node.name
                            );
                            crate::runtime::memory::ran_out(
                                crate::runtime::thread::stack(),
                            )
                        }
                        Err(why) => {
                            without_thread(&states, &node.name, &why);
                            threadless.insert(node.name.clone());
                        }
                    }
                }
                Err(why) => refused.push(why),
            }
        }
        // Said only where one is missing: every start begins with none, and
        // the status is the process's.
        if !threadless.is_empty() {
            say_threadless(&threadless);
        }

        // Each device's link to the ground, which the table delivers to
        // under a name of its own. Opened with everything else, and refused
        // with everything else: a device whose telemetry cannot be sent is a
        // vehicle reporting nothing about it.
        for link in routes.ground_links() {
            let before = crate::runtime::memory::in_use();
            match ground(link) {
                Ok(port) => match fabric.try_hold(&link.name, port) {
                    Ok(()) => note_built(&fabric, &link.name, before),
                    // A link to the ground has no thread of its own, so this
                    // is not met; refused with the rest if it were.
                    Err(why) => refused.push(format!("{}: {why}", link.name)),
                },
                Err(why) => refused.push(why),
            }
        }

        if !refused.is_empty() {
            return Err(refused);
        }

        let consolidators = routes
            .consolidators()
            .map(|name| {
                let bytes = routes
                    .consolidation_of(name)
                    .map_or(1, |c| c.layout.largest_bytes().max(1));
                (name.to_string(), vec![0; bytes])
            })
            .collect();

        let mut system = System {
            fabric,
            schedule: Schedule::of(graph, now),
            polled,
            paced,
            logs,
            consolidators,
            states,
            nodes: graph
                .nodes
                .iter()
                .map(|node| (node.name.clone(), node.clone()))
                .collect(),
            routes,
            opener: Box::new(opener),
            threadless,
            desk,
            bench,
        };
        // Waited for from here on, everything being open.
        for name in &system.polled {
            if system.is_waited_for(name) {
                system
                    .fabric
                    .wait_for(name, &system.bench.nudge)
                    .map_err(|why| vec![why])?;
            }
        }
        Ok(system)
    }

    /// One pass: what is due, then what is polled, then the logs.
    ///
    /// Every group that is due is read in full before the next is started,
    /// its members all at once, each on its node's own thread, which is what a
    /// group is for. Its readings are all taken before any is delivered, and
    /// then delivered a wave at a time, so everything downstream of a group --
    /// a conversion, a mean, a decision, a command to a heater -- happens
    /// inside the pass that read it. See [`Fabric::read_stage`].
    ///
    /// The command interpreter's work is done before the first stage and
    /// between each pair of them.
    ///
    /// # Arguments
    ///
    /// * `now` - The time of the pass, which decides what is due.
    ///
    /// # Returns
    ///
    /// What the whole pass moved, with every refusal, a failed log flush
    /// among them.
    pub fn pass(&mut self, now: Instant) -> Moved {
        let mut moved = Moved::default();

        // Before the first stage, and between each pair of them: see
        // `take_the_work`.
        self.take_the_work();

        // By the group's place, not its name, and each group's members
        // borrowed from the schedule while the fabric reads them: the two are
        // different fields, so nothing is copied to read a group.
        while let Some(group) = self.schedule.most_overdue(now) {
            moved.add(self.fabric.pump_group(self.schedule.members_at(group)));
            self.schedule.read_at(group, now);
            self.take_the_work();
        }

        // The nodes in no group. One whose thread waits for it is read where
        // the thread has said it has something, and passed over otherwise.
        // One that states how often is read, or asked, as its `Pace` says.
        // All of them at once, as one stage, and what they read delivered
        // after: see `Fabric::read_stage`. Borrowed, as the groups' members
        // are: the fabric and the paces are other fields.
        let paced = &mut self.paced;
        let reads = self.polled.iter().filter_map(|node| {
            let Some((pace, due)) = paced.get(node).copied() else {
                return Some((node.as_str(), Read::Take));
            };
            let is_due = now >= due;
            if is_due {
                // In place: the entry is there, and replacing it would make
                // its name again.
                if let Some(entry) = paced.get_mut(node) {
                    *entry = (pace, pace.next(due, now));
                }
            }
            match pace {
                // Read, and asked if it is asked, only when due.
                Pace::Poll(_) => is_due.then_some((node.as_str(), Read::Take)),
                // Read when something has arrived; asked only when due.
                Pace::Ask(_) if is_due => {
                    Some((node.as_str(), Read::UnaskedThenAsk))
                }
                Pace::Ask(_) => Some((node.as_str(), Read::Unasked)),
            }
        });
        moved.add(self.fabric.read_stage(reads));

        self.take_the_work();

        // The consolidators, at the end of the pass: what each sends holds
        // every reading of the pass, however deep in the graph it arrived.
        // Before the logs are flushed, so that a log taking a datum writes
        // it this pass.
        for (name, out) in &mut self.consolidators {
            match self.fabric.end_of_pass(name, now, out) {
                Some(Ok(0)) | None => {}
                Some(Ok(bytes)) => {
                    moved.add(self.fabric.deliver(name, &out[..bytes]))
                }
                Some(Err(why)) => moved.refused.push((name.clone(), why)),
            }
        }
        self.take_the_work();

        // The logs, once, at the end. A log flushed per record is a write
        // system call per reading; a log flushed per pass is every record of
        // a pass on the far side of one call.
        for log in &self.logs {
            if let Some(why) = self.fabric.flush(log) {
                moved.refused.push((log.clone(), why));
            }
        }

        moved
    }

    /// Says how long until the next pass is worth making, unless something
    /// wakes the loop before.
    ///
    /// Until whichever is soonest of the next group's due time, the next
    /// paced node's and a consolidator's interval. Nothing else is looked
    /// for by the clock: a device that sends wakes the loop when it has, and
    /// so do a command and a stop.
    ///
    /// # Arguments
    ///
    /// * `now` - The time from which to count.
    ///
    /// # Returns
    ///
    /// How long to wait: zero where a node already has something to be
    /// read, and `None` where nothing is due by the clock at all.
    pub fn until_next_pass(&self, now: Instant) -> Option<Duration> {
        if self.fabric.any_ready() {
            return Some(Duration::ZERO);
        }
        let groups = self.schedule.until_next(now);
        let paced = self
            .paced
            .values()
            .map(|(_, due)| due.saturating_duration_since(now))
            .min();
        // A consolidator's interval, which a pass must be made for.
        let consolidated = self
            .consolidators
            .iter()
            .filter_map(|(name, _)| self.fabric.due_of(name))
            .map(|due| due.saturating_duration_since(now))
            .min();
        [groups, paced, consolidated].into_iter().flatten().min()
    }

    /// Runs until `stop` says otherwise, telling `report` about each pass.
    ///
    /// The whole of the loop. Passes are made when something is due or has
    /// arrived and the time between them is spent waiting. A stop has to
    /// wake that wait to take effect before the next pass: see
    /// [`System::nudge`].
    ///
    /// Nothing is reported for a pass that moved nothing and refused nothing,
    /// which is most of them.
    ///
    /// # Arguments
    ///
    /// * `stop`   - Asked before each pass; true ends the loop.
    /// * `report` - Told what each pass moved, where it moved or refused
    ///              anything.
    /// * `pause`  - Waits the time given, or `None` for as long as it takes,
    ///              or until the loop's nudge is poked.
    pub fn run(
        &mut self,
        stop: &dyn Fn() -> bool,
        mut report: impl FnMut(&Moved),
        pause: impl Fn(Option<Duration>),
    ) {
        while !stop() {
            let now = Instant::now();
            let moved = self.pass(now);
            if moved.delivered > 0 || !moved.all_delivered() {
                report(&moved);
            }
            pause(self.until_next_pass(Instant::now()));
        }
    }

    /// What this system holds, for a line at startup saying what is running.
    pub fn holds(&self) -> usize {
        self.fabric.len()
    }

    /// The nodes read otherwise than with a group: when they have sent
    /// something, or on a timer of their own.
    pub fn polled(&self) -> &[String] {
        &self.polled
    }

    /// The logs this system flushes.
    pub fn logs(&self) -> &[String] {
        &self.logs
    }

    /// How the command interpreter hands this system work.
    ///
    /// Handed out rather than reached through, as the node states are: the
    /// interpreter runs on a thread of its own, and a channel and a descriptor
    /// are the whole of what it shares with the pass.
    pub fn workbench(&self) -> Workbench {
        self.bench.clone()
    }

    /// What the loop waits on between passes, so work can cut the wait short.
    pub fn nudge(&self) -> Nudge {
        self.bench.nudge.clone()
    }

    /// Does whatever the command interpreter has handed over.
    ///
    /// Between stages and never inside one, which is the rule: a node whose
    /// configuration changed in the middle of an operation would be a node
    /// doing half of one thing and half of another. Every job queued when this
    /// is called is done before it returns, so a burst of commands costs one
    /// gap between stages rather than one each.
    fn take_the_work(&mut self) {
        while let Some(job) = self.desk.take() {
            let how = match &job.work {
                Work::Enable(node) => self.reopen(node),
                Work::Disable(node) => self.release(node),
                Work::Set {
                    node,
                    attribute,
                    value,
                } => self.set(node, attribute, value),
            };
            // A reply nobody is waiting for is a caller that gave up, which is
            // not a reason to have left the work undone.
            self.desk.answer(&job, how);
        }
    }

    /// Opens a node again and lets the pass touch it.
    ///
    /// The same work as starting it at startup, by the same function, so it
    /// can fail the same ways: a device that is gone, an address already
    /// taken, a program that will not execute. A node that will not open is
    /// left disabled and the reason is given back, rather than being left
    /// enabled over a port that is not there.
    ///
    /// A node that is already open is success and nothing is done. An
    /// operator who presses Enable twice has asked for a state.
    ///
    /// Allocates: opening a node again is opening it, as at startup -- its
    /// port, the device's handles and buffers -- and the node's description
    /// is copied to open it from. Done for a START_NODE the ground sends,
    /// and never by a pass of its own accord.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the node is open and enabled.
    ///
    /// # Errors
    ///
    /// That the configuration has no such node, or why it would not open.
    pub fn reopen(&mut self, name: &str) -> Result<(), String> {
        let Some(node) = self.nodes.get(name).cloned() else {
            return Err(format!("there is no node called \"{name}\" here"));
        };
        if self.fabric.holds(name) {
            // Held already: the flag is the only thing that may be down, which
            // is the case of a node disabled before this version released
            // anything.
            self.enable(name);
            return Ok(());
        }

        let abandon = self
            .states
            .named(name)
            .map_or_else(Abandon::nothing, |state| state.abandon());
        let port = (self.opener)(&node, &self.routes, &abandon)?;
        // A thread that still cannot be started leaves it disabled, and
        // still counted among those without one.
        if let Err(why) = self.fabric.try_hold(name, port) {
            without_thread(&self.states, name, &why);
            self.threadless.insert(name.to_string());
            say_threadless(&self.threadless);
            return Err(why);
        }
        // Waited for already, unless its thread could not be started until
        // now.
        if self.is_waited_for(name) {
            self.fabric.wait_for(name, &self.bench.nudge)?;
        }
        // Enabled only once it is open, and in that order: a node marked
        // enabled over a port that is not there would be read by the next
        // pass and refused by it.
        self.enable(name);
        // And no longer said to be without its thread only once enabled: a
        // QUERY_NODE between the two would otherwise find it disabled with
        // nothing wrong, which is what a node the ground stopped looks like.
        if self.threadless.remove(name) {
            if let Some(state) = self.states.named(name) {
                state.set_threadless(false);
            }
            say_threadless(&self.threadless);
        }
        Ok(())
    }

    /// Whether a node's thread is to wait for it to have something: every
    /// node read on its own, but one read on a timer, which its thread has
    /// nothing to wait for.
    fn is_waited_for(&self, name: &str) -> bool {
        self.polled.iter().any(|polled| polled == name)
            && !matches!(self.paced.get(name), Some((Pace::Poll(_), _)))
    }

    /// Releases what a node held, the ground having stopped it.
    ///
    /// The endpoint is closed and the device, bus address or socket is free. A
    /// node held open but idle looks from outside like a node that is running,
    /// and the port it keeps is a port nothing else may take.
    ///
    /// The node is expected to be disabled already -- stopping it is a flag
    /// and a poke where the command arrives, so that it stops at once -- and
    /// this is what the pass does about it between stages. Releasing a node
    /// that holds nothing is success: a stop that arrives twice is the
    /// ordinary case on a link with latency.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    ///
    /// # Returns
    ///
    /// `Ok(())` once nothing is held for the node.
    ///
    /// # Errors
    ///
    /// That the configuration has no such node.
    pub fn release(&mut self, name: &str) -> Result<(), String> {
        if !self.nodes.contains_key(name) {
            return Err(format!("there is no node called \"{name}\" here"));
        }
        // Dropped, which is what closes it: every port owns what it opened.
        drop(self.fabric.release(name));
        Ok(())
    }

    /// Lets the pass touch this node again.
    ///
    /// # Arguments
    ///
    /// * `name` - What the configuration calls the node.
    fn enable(&self, name: &str) {
        if let Some(state) = self.states.named(name) {
            state.enable();
        }
        // Its thread waits for nothing from a node that is off.
        self.fabric.look_again(name);
    }

    /// What each node's state is, for whatever reads commands.
    ///
    /// Handed out rather than reached through: the command interpreter runs on
    /// a thread of its own and this is the whole of what it shares with the
    /// pass, which is what keeps a command from waiting on a pass and a pass
    /// from waiting on a command.
    pub fn states(&self) -> Arc<NodeStates> {
        self.states.clone()
    }

    /// Applies a command from the ground.
    ///
    /// Passed through so that whatever reads commands does not have to know
    /// how the nodes are held: see [`Fabric::set`].
    pub fn set(
        &mut self,
        node: &str,
        attribute: &str,
        value: &[u8],
    ) -> Result<(), String> {
        self.fabric.set(node, attribute, value)
    }
}

/// What is running, in a line: how many nodes, which are polled, which are
/// logs.
///
/// Written by hand because the ports are not things to show -- a socket, an
/// open chip, a log's file position -- and what a line about a running system
/// wants is the shape of it.
impl std::fmt::Debug for System {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} nodes, {} polled, {} groups, logs {:?}",
            self.fabric.len(),
            self.polled.len(),
            self.schedule.groups().len(),
            self.logs
        )
    }
}

/// How a node in no group that states how often is read.
///
/// Three, because what the timer drives depends on the interface -- see
/// `tcsprotocol::graph::interface` -- and on whether the node is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pace {
    /// On a part that originates nothing: the read every interval, with all
    /// that goes with one where it is asked -- the trigger, then the
    /// `read_delay`.
    Poll(Duration),
    /// On a part that sends: the trigger alone every interval. Its answers
    /// arrive when they arrive, and are waited for and taken then.
    Ask(Duration),
}

impl Pace {
    /// Says when a node read or asked at `now`, having been due at `due`, is
    /// next due.
    ///
    /// Counted from when it was due, so it does not drift -- and one so far
    /// behind that the next time is already past is put an interval from now
    /// rather than left due for ever.
    ///
    /// # Arguments
    ///
    /// * `due` - When the node was due.
    /// * `now` - When it was read or asked.
    ///
    /// # Returns
    ///
    /// When it is next due.
    fn next(self, due: Instant, now: Instant) -> Instant {
        let (Pace::Poll(interval) | Pace::Ask(interval)) = self;
        let then = due + interval;
        if then <= now {
            now + interval
        } else {
            then
        }
    }
}

/// Says how a polled node is paced, where it says how often: see [`Pace`].
///
/// The graph is checked before this -- `Graph::check` refuses a
/// `polling_interval` in a group, and a value that is not a length of time
/// -- so a value that will not read here is taken as none stated rather
/// than as a vehicle that stops.
///
/// # Arguments
///
/// * `node` - The node, whose `polling_interval` is read.
///
/// # Returns
///
/// Its pace: [`Pace::Ask`] on a part that sends and [`Pace::Poll`]
/// otherwise; `None` is a node that states none, which sends on its own.
fn pace_of(node: &tcsprotocol::graph::Node) -> Option<Pace> {
    let said = node.attributes.get("polling_interval")?;
    let interval =
        tcsprotocol::graph::parse_interval(said.as_str().trim()).ok()?;
    Some(if tcsprotocol::graph::interface::sends(&node.node_type) {
        Pace::Ask(interval)
    } else {
        Pace::Poll(interval)
    })
}

/// Says whether this node is read on its own rather than with a group: when
/// it has sent something, or on a timer of its own.
///
/// Three things have to be true, and each of them rules out a node that would
/// otherwise be read for nothing.
///
/// *It is in no group.* A node in a group is read when its group is due, which
/// is the whole point of putting it in one.
///
/// *Its output goes somewhere.* A node read when nothing takes what it
/// produces is a read whose result is discarded, and the one that matters here
/// is a gateway link: what arrives on one is a command, which sets an attribute
/// rather than travelling a link, so reading it would be taking commands off
/// the socket and throwing them away. A ground link that *does* feed the graph
/// says so with a link out of it, and is then read like anything else.
///
/// *It produces by the clock and not by arrival.* A computation produces
/// because something was delivered to it, and the fabric passes that on in the
/// same pass -- see [`Port::ready`]. Polling one would be asking a question
/// whose answer has already been taken.
///
/// # Arguments
///
/// * `node`   - The node as the configuration describes it.
/// * `routes` - The routing, which says whether its output goes anywhere.
/// * `port`   - What it was opened as, which says whether it produces.
///
/// # Returns
///
/// True if the node is polled.
fn is_polled(
    node: &tcsprotocol::graph::Node,
    routes: &Routes,
    port: &dyn Port,
) -> bool {
    node.group.is_none()
        && port.produces()
        && routes.fan_out(&node.name) > 0
        // A rectangular wave is the one computation that produces by the
        // clock: nothing arrives at it, so it is read like a device nothing
        // asks.
        && (is_rectangular_wave(node)
        // A computation, a tee, a framing node and a `ping` node produce
        // because something
        // arrived, which `Port::ready` has already said and the pass has
        // already taken: polling one would be asking a question whose answer
        // is gone. (A null node produces nothing, and says so.)
        || !matches!(
            node.node_type.as_str(),
            "compute"
                | "log"
                | "tee-gateway"
                | "tee-device"
                | "ping"
                | "cobs"
                | "length-framed"
        ))
}

/// Says whether a node is a rectangular wave: a compute node whose function
/// is the function generator, which is read by the clock rather than fed.
///
/// # Arguments
///
/// * `node` - The node as the configuration describes it.
///
/// # Returns
///
/// True for a rectangular wave.
fn is_rectangular_wave(node: &tcsprotocol::graph::Node) -> bool {
    node.node_type == "compute"
        && node.attributes.get("function").is_some_and(|function| {
            function.as_str()
                == tcsprotocol::node::vehicle::compute::rectangular_wave::FUNCTION
        })
}

/// One source's link to the ground: bound at tcspecial's end and sending to
/// the ground's, as `tcsprotocol::graph::telemetry` counts them.
///
/// Written to and never read. The ground's end is written down, so this sends
/// there from the first reading rather than waiting to be spoken to.
///
/// On a software bus, what it is given is published under its message ID
/// instead, with a publisher of its own.
///
/// # Arguments
///
/// * `link` - The link: its name and its vehicle and ground addresses, or
///            its message ID.
/// * `bus`  - The software bus, for a link on one.
///
/// # Returns
///
/// The link opened, as a port the pass drives.
///
/// # Errors
///
/// Why tcspecial's end could not be bound to send to the ground's.
pub fn open_ground_link(
    link: &Telemetered,
    bus: Option<&Bus>,
) -> Result<Box<dyn Port>, String> {
    let what = link.name.as_str();
    let (vehicle, ground) = match &link.reaches {
        Reaches::Socket { vehicle, ground } => (vehicle, ground),
        Reaches::Bus(msgid) => {
            let bus = bus.ok_or_else(|| {
                format!(
                    "{what}: is published on a software bus, and none was \
                     opened"
                )
            })?;
            let port = Box::new(BusDownlink::of(bus.publisher(), *msgid));
            return Ok(counted_if(link, port));
        }
    };
    let (reader, writer) =
        bind_oc_pair(what, vehicle, Some(ground)).map_err(|e| {
            format!(
                "{what}: cannot send from {}:{} to the ground at {}:{}: {e}",
                vehicle.address, vehicle.port, ground.address, ground.port
            )
        })?;
    // Under Yamcs each datum goes as CCSDS telemetry under the link's APID.
    let writer: Box<dyn EndpointWritable + Send> = match link.apid {
        Some(apid) => Box::new(
            CcsdsWriter::of(writer, apid)
                .map_err(|e| format!("{what}: {e}"))?,
        ),
        None => writer,
    };
    let port: Box<dyn Port> =
        Box::new(EndpointPort::of(what, reader, writer, Use::Driven));
    Ok(counted_if(link, port))
}

/// Puts a link to the ground behind a count of each datum's bytes, where
/// its source sends a string or bytes: see [`Counted`].
///
/// # Arguments
///
/// * `link` - The link, which says what its source sends.
/// * `port` - The link opened.
///
/// # Returns
///
/// The port, counting where it must.
fn counted_if(link: &Telemetered, port: Box<dyn Port>) -> Box<dyn Port> {
    match link.count() {
        Some(count) => Box::new(Counted::of(port, count, link.largest)),
        None => port,
    }
}

/// A link to the ground whose source sends a string or bytes, each sent
/// after a count of its bytes: a type of no width of its own carries its
/// length with it, so that what the ground is told reads the same however
/// the gateway frames it. Under Yamcs the count is 32 bits, as the
/// configuration's own XTCE states it; elsewhere it is in groups of seven
/// bits, one byte for most (`tcsprotocol::link_type::Count`). Between nodes
/// nothing is counted.
///
/// The datum is written behind its count into a buffer made once, as large
/// as the largest datum, so nothing is allocated as data moves.
pub struct Counted {
    /// The link itself, which sends what it is given.
    inner: Box<dyn Port>,
    /// Where each datum is written behind its count.
    buffer: Vec<u8>,
    /// How the count is written.
    count: Count,
}

impl Counted {
    /// Counts each datum a link to the ground is given.
    ///
    /// # Arguments
    ///
    /// * `inner`   - The link.
    /// * `count`   - How the count is written.
    /// * `largest` - The largest datum the link's source can produce.
    ///
    /// # Returns
    ///
    /// The link, counting.
    pub fn of(inner: Box<dyn Port>, count: Count, largest: usize) -> Counted {
        Counted {
            inner,
            count,
            buffer: Vec::with_capacity(
                tcsprotocol::link_type::COUNT_BYTES + largest,
            ),
        }
    }
}

impl Port for Counted {
    fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
        self.inner.take(buffer)
    }

    fn take_unasked(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
        self.inner.take_unasked(buffer)
    }

    fn strangers(&mut self) -> u64 {
        self.inner.strangers()
    }

    fn ask(&mut self) -> Result<(), String> {
        self.inner.ask()
    }

    fn give(
        &mut self,
        arriving: Arriving<'_>,
        data: &[u8],
    ) -> Result<(), String> {
        tcsprotocol::link_type::counted(data, self.count, &mut self.buffer)?;
        self.inner.give(arriving, &self.buffer)
    }

    fn accepts(&self) -> bool {
        self.inner.accepts()
    }

    fn holds(&self) -> bool {
        self.inner.holds()
    }

    fn produces(&self) -> bool {
        self.inner.produces()
    }

    fn set(&mut self, attribute: &str, value: &[u8]) -> Result<(), String> {
        self.inner.set(attribute, value)
    }

    fn flush(&mut self) -> Result<(), String> {
        self.inner.flush()
    }

    fn ready(&self) -> bool {
        self.inner.ready()
    }
}

/// A link to the ground that sends nothing until the ground has matched
/// this start's configuration.
///
/// From a start, and from a RESTART being taken, until a CONNECT carrying the
/// running configuration's checksum, tcspecial sends the ground nothing but
/// beacons and answers: a datum read with another configuration's
/// definitions is worse than none. What a node produces meanwhile still
/// reaches every other node it is drawn to, the logs among them, so it is
/// kept on board; only the link to the ground drops it. Dropped as delivered,
/// not refused: a datum held back is the configuration working as it should,
/// and refusing it would put a line in the log for every reading until the
/// ground connected.
///
/// Asks one atomic for each datum, which is what the main loop can afford:
/// no lock, and nothing allocated.
pub struct Downlink {
    /// The link itself, which sends what it is given.
    inner: Box<dyn Port>,
    /// Whether the ground has matched this start.
    matched: Matched,
}

impl Downlink {
    /// Holds a link to the ground back until the ground has matched.
    ///
    /// # Arguments
    ///
    /// * `inner`   - The link, as [`open_ground_link`] opened it.
    /// * `matched` - Whether the ground has matched this start.
    ///
    /// # Returns
    ///
    /// The link, gated.
    pub fn of(inner: Box<dyn Port>, matched: Matched) -> Downlink {
        Downlink { inner, matched }
    }
}

impl Port for Downlink {
    fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
        self.inner.take(buffer)
    }

    fn take_unasked(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
        self.inner.take_unasked(buffer)
    }

    fn strangers(&mut self) -> u64 {
        self.inner.strangers()
    }

    fn ask(&mut self) -> Result<(), String> {
        self.inner.ask()
    }

    fn give(
        &mut self,
        arriving: Arriving<'_>,
        data: &[u8],
    ) -> Result<(), String> {
        if !self.matched.is_matched() {
            return Ok(());
        }
        self.inner.give(arriving, data)
    }

    fn accepts(&self) -> bool {
        self.inner.accepts()
    }

    fn holds(&self) -> bool {
        self.inner.holds()
    }

    fn produces(&self) -> bool {
        self.inner.produces()
    }

    fn set(&mut self, attribute: &str, value: &[u8]) -> Result<(), String> {
        self.inner.set(attribute, value)
    }

    fn flush(&mut self) -> Result<(), String> {
        self.inner.flush()
    }

    fn ready(&self) -> bool {
        self.inner.ready()
    }
}

/// Says whether a node whose thread cannot be started ends the vehicle,
/// rather than being left disabled for the ground to enable again.
///
/// A node the ground may not start or stop -- a ping node, which is how the
/// ground knows the vehicle is there -- could never be enabled again, and
/// the ground would lose sight of the vehicle: so it ends, as the beacons
/// and commands threads do.
///
/// # Arguments
///
/// * `node_type` - The node's type, as its configuration gives it.
///
/// # Returns
///
/// `true` where the vehicle ends.
fn ends_without_thread(node_type: &str) -> bool {
    !tcsprotocol::graph::starts_and_stops(node_type)
}

/// Leaves a node whose thread could not be started disabled, and says so.
///
/// # Arguments
///
/// * `states` - Every node's state.
/// * `name`   - The node.
/// * `why`    - Why its thread could not be started.
fn without_thread(states: &NodeStates, name: &str, why: &str) {
    if let Some(state) = states.named(name) {
        state.set_threadless(true);
        state.disable();
    }
    log::error!(
        "\"{name}\": {why}; it is left disabled and the vehicle runs \
         without it, and enabling it from the ground tries again"
    );
}

/// Tells the vehicle's status whether any node is without its thread.
///
/// # Arguments
///
/// * `threadless` - The nodes whose threads could not be started.
fn say_threadless(threadless: &BTreeSet<String>) {
    crate::runtime::vehicle_status::set_nodes(if threadless.is_empty() {
        tcsprotocol::status::ErrorNumber::NoError
    } else {
        tcsprotocol::status::ErrorNumber::NoThread
    });
}

/// Tells the thread registry what a node made as it was built: what the
/// heap holds now beyond what it held before the node was opened. A
/// device's link to the ground, which has no thread of its own, is told as
/// the main thread's, which drives it.
///
/// # Arguments
///
/// * `fabric` - The fabric holding the node, which knows its thread's role
///              and node.
/// * `name`   - The node, or the device's link to the ground.
/// * `before` - What the heap held before it was opened.
fn note_built(fabric: &Fabric, name: &str, before: usize) {
    let (role, node) = fabric.told_as(name);
    let made = crate::runtime::memory::in_use().saturating_sub(before);
    if role == tcsprotocol::ThreadRole::GroundLink {
        crate::runtime::thread::built_on_main(made);
    } else {
        crate::runtime::thread::built(role, node, made);
    }
}

/// What a node becomes: a port over whatever it is.
///
/// The three kinds of node there are, which is the one place that mapping is
/// written. A type this does not know is a type `Graph::check` should have
/// refused, and it is refused again here rather than skipped: a node nothing
/// holds is a link that delivers nowhere.
///
/// # Arguments
///
/// * `node`    - The node as the configuration describes it.
/// * `routes`  - The routing, which says how its links use it and which
///               inputs a computation has.
/// * `abandon` - What ends a wait inside one of its operations when the
///               ground disables it.
/// * `segsend` - What a log hands its filled segments to.
/// * `bus`     - The software bus, for a configuration that answers over
///               one.
///
/// # Returns
///
/// The port the node is.
///
/// # Errors
///
/// Why the node would not open, as its kind of port says.
pub fn open(
    node: &tcsprotocol::graph::Node,
    routes: &Routes,
    abandon: &Abandon,
    segsend: &SegSend,
    bus: Option<&Bus>,
) -> Result<Box<dyn Port>, String> {
    match node.node_type.as_str() {
        // A consolidator is a port of its own, holding its inputs' readings
        // and sending at the end of a pass: see
        // `crate::node::vehicle::consolidator`.
        "compute" if routes.consolidation_of(&node.name).is_some() => {
            let consolidating = routes
                .consolidation_of(&node.name)
                .expect("a consolidator, as just asked");
            Ok(Box::new(ConsolidatorPort::of(
                &node.name,
                &consolidating.params,
                consolidating.layout.clone(),
                Instant::now(),
            )?))
        }
        // A function generator, read on its own schedule rather than
        // fed: see `RectangularWavePort`.
        "compute" if is_rectangular_wave(node) => {
            Ok(Box::new(RectangularWavePort::of(node, Instant::now())?))
        }
        "compute" => {
            let inputs = routes.inputs_of(&node.name);
            let unit = routes.input_unit_of(&node.name);
            Ok(Box::new(ComputePort::make(node, &inputs, unit, abandon)?))
        }
        "log" => Ok(Box::new(LogPort::of(LogNode::of(node, segsend)?))),
        // A node that drops the one stream it takes, and one that sends it on
        // both ways. Nothing is opened for either: neither is an interface.
        "null-gateway" | "null-device" => Ok(Box::new(NullPort::of())),
        "tee-gateway" | "tee-device" => Ok(Box::new(TeePort::of(
            &node.name,
            routes.largest_of(&node.name).unwrap_or(routes.most()),
        ))),
        // A node that answers the ground's pings. Nothing is opened for it
        // either: what it hears and where its answers go are its links.
        "ping" => Ok(Box::new(PingPort::of(&node.name))),
        // A node that unframes what a device sends and frames what is sent
        // it, which is nothing opened either: its links are its device. See
        // `crate::node::vehicle::framing`.
        "cobs" => Ok(Box::new(FramingPort::of(
            &node.name,
            Codec::Cobs,
            routes.largest_of(&node.name).unwrap_or(routes.most()),
        ))),
        "length-framed" => {
            let framing = tcsprotocol::node::vehicle::length_framed::params_of(
                &node.name,
                &node.attributes,
            )?;
            Ok(Box::new(FramingPort::of(
                &node.name,
                Codec::Length(Box::new(framing)),
                routes.largest_of(&node.name).unwrap_or(routes.most()),
            )))
        }
        // A ground link is where the ground's commands and lines arrive.
        // What goes to the ground does not pass through it: each source has
        // a link of its own to the node's ground_base, opened beside it --
        // see `open_ground_link`. So one that binds nothing, or that nothing
        // is read from, is held as a node that is never asked anything.
        // A Yamcs gateway is a radio's, its packets framed: see
        // `EndpointPort::open`, which checks and takes off each header.
        "gateway_radio" | "gateway_yamcs"
            if !tcsprotocol::graph::reach::binds(node)
                || Use::of(routes, &node.name).is_err() =>
        {
            Ok(Box::new(NullPort::of()))
        }
        // A gateway on a software bus takes what the bus sends it from the
        // inbox the bus's reader puts it in. One the bus sends nothing to --
        // it states no cmd_msgid -- or that nothing is read from is held as
        // a node that is never asked anything, as a radio's is.
        "gateway_cfs" => {
            let inbox = bus.and_then(|bus| bus.inbox(&node.name));
            match inbox {
                Some(inbox) if Use::of(routes, &node.name).is_ok() => {
                    Ok(Box::new(BusGatewayPort::of(inbox)))
                }
                _ => Ok(Box::new(NullPort::of())),
            }
        }
        // A node whose work is a program, started here and talked to over the
        // file interfaces `tcsapp` describes. Three of the five kinds are the
        // vehicle's own and two are devices -- a device that is a program
        // rather than hardware -- and one port holds any of them.
        other if tcsprotocol::node::app::Kind::of(other).is_some() => {
            Ok(Box::new(AppPort::open(node)?))
        }
        // Everything else is reached over an interface, and what a node says
        // about reaching it is tcsprotocol::graph::reach's business.
        _ => Ok(Box::new(EndpointPort::open(node, routes, abandon)?)),
    }
}

/// What each node of a configuration would be opened as, without opening it.
///
/// For a line at startup, and for a ground tool that wants to say what a file
/// describes: the type and which way the links use it -- `i2c, read` -- or the
/// type alone where it says everything, as a computation's and a log's do.
/// Nothing is opened, so this answers for a vehicle that is not there.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// Each node's description, by its name; where how the links use a node
/// cannot be worked out, the reason why.
pub fn described(graph: &Graph) -> BTreeMap<String, String> {
    let routes = Routes::of(graph);
    graph
        .nodes
        .iter()
        .map(|node| {
            let how = match node.node_type.as_str() {
                "compute" | "log" => String::new(),
                "null-gateway" | "null-device" => {
                    "drops what arrives".to_string()
                }
                "tee-gateway" | "tee-device" => {
                    "sends what arrives both ways".to_string()
                }
                "ping" => "answers pings".to_string(),
                "cobs" => "unstuffs COBS frames, and stuffs what goes back"
                    .to_string(),
                "length-framed" => "takes the data out of frames that start \
                                    with their length, and frames what goes \
                                    back"
                    .to_string(),
                // An app node is a program of its own, and what it does with
                // what arrives is in that program: nothing here can say more
                // than which of the two streams it is run with, which its type
                // already says. See `crate::node::vehicle::app_device_veh`
                // and its four neighbours.
                other if tcsprotocol::node::app::Kind::of(other).is_some() => {
                    "a program".to_string()
                }
                // A ground link, where nothing the vehicle sends passes
                // through the node itself: each source has a link of its own
                // to the node's `ground_base`. So one that nothing is read
                // from and nothing arrives at is doing its work all the same,
                // and saying "no link touches it" of one would be reporting a
                // fault that is not there. See `open`, which holds such a
                // node as a `NullPort` for the same reason.
                gateway if tcsprotocol::gateway::is_gateway(gateway) => {
                    match Use::of(&routes, &node.name) {
                        Ok(Use::Read) => "read".to_string(),
                        Ok(Use::Driven) => "driven".to_string(),
                        Ok(Use::Both) => "read and written".to_string(),
                        Err(_) => "to the ground".to_string(),
                    }
                }
                _ => match Use::of(&routes, &node.name) {
                    Ok(Use::Read) => "read".to_string(),
                    Ok(Use::Driven) => "driven".to_string(),
                    Ok(Use::Both) => "read and written".to_string(),
                    Err(why) => why,
                },
            };
            let said = if how.is_empty() {
                node.node_type.clone()
            } else {
                format!("{}, {how}", node.node_type)
            };
            (node.name.clone(), said)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // What a port answers with, for the simulated ports below.
    use crate::runtime::fabric::{Arriving, Taken};
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex as TestLock;

    /// What a simulated port records, shared with the test that reads it.
    ///
    /// A lock and not a `RefCell`, and an `Arc` and not an `Rc`, because a
    /// port is `Send`: a node operation runs on a thread of its own, so
    /// anything a simulated port holds has to be able to go with it.
    type Kept = Arc<TestLock<Vec<Vec<u8>>>>;

    /// And a count it keeps, for the same reason.
    type Tally = Arc<AtomicUsize>;

    fn kept() -> Kept {
        Arc::new(TestLock::new(Vec::new()))
    }

    fn tally() -> Tally {
        Arc::new(AtomicUsize::new(0))
    }

    use crate::runtime::fabric::Waits;
    use tcsprotocol::graph::telemetry::Via;
    use tcsprotocol::graph::Node;
    use tcsprotocol::Scalar;

    /// A device that answers with whatever it was given, in order.
    ///
    /// Playing the three sensors, because the example's sensors are on buses
    /// that are not on this machine. What is being tested is the assembly and
    /// the loop: with real hardware here these would be tests of a bus.
    struct Sensor {
        readings: Kept,
    }

    impl Port for Sensor {
        fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
            let mut readings = self.readings.lock().expect("the record");
            if readings.is_empty() {
                return Ok(Taken::NOTHING);
            }
            let datum = readings.remove(0);
            buffer[..datum.len()].copy_from_slice(&datum);
            Ok(Taken::of(datum.len()))
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            Err("a sensor is read and not written".to_string())
        }

        fn accepts(&self) -> bool {
            false
        }
    }

    /// Somewhere the ground link's telemetry can be looked at.
    #[derive(Default)]
    struct Ground {
        /// What it was given, in order.
        got: Kept,
        /// Buffers made beforehand, each taken for a datum while there are
        /// any, so that a test counting the conductor's allocations counts
        /// none of the recording's: a link to the ground is driven on the
        /// conductor's thread.
        spare: Kept,
    }

    impl Port for Ground {
        fn take(&mut self, _buffer: &mut [u8]) -> Result<Taken, String> {
            Ok(Taken::NOTHING)
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            data: &[u8],
        ) -> Result<(), String> {
            let kept = match self.spare.lock().expect("the spares").pop() {
                Some(mut buffer) => {
                    buffer.clear();
                    buffer.extend_from_slice(data);
                    buffer
                }
                None => data.to_vec(),
            };
            self.got.lock().expect("the record").push(kept);
            Ok(())
        }
    }

    /// A device that sends on its own, over a wakeup in place of a socket.
    struct Wire {
        /// What it has sent and nobody has read. Added to with `sent`.
        waiting: Kept,
        /// Ready while anything is in `waiting`.
        wakeup: Arc<tcsos::wait::Wakeup>,
        /// Whether it sends without stopping, whatever is in `waiting`.
        endless: bool,
    }

    /// The far end of a [`Wire`], which the test holds.
    #[derive(Clone)]
    struct Far {
        /// What it has sent and nobody has read: the [`Wire`]'s own.
        waiting: Kept,
        /// Ready while anything is in `waiting`: the [`Wire`]'s own.
        wakeup: Arc<tcsos::wait::Wakeup>,
    }

    impl Far {
        /// The far end of a wire nothing has been sent over.
        ///
        /// # Returns
        ///
        /// It, with nothing waiting to be read.
        ///
        /// # Panics
        ///
        /// If the machine will not give a wakeup.
        fn new() -> Far {
            Far {
                waiting: kept(),
                wakeup: Arc::new(tcsos::wait::Wakeup::new().expect("a wakeup")),
            }
        }

        /// Sends a datum, as the device would.
        ///
        /// # Arguments
        ///
        /// * `datum` - What it sends.
        fn sends(&self, datum: &[u8]) {
            self.waiting.lock().expect("the wire").push(datum.to_vec());
            self.wakeup.poke();
        }
    }

    impl Port for Wire {
        fn waits_for(&self) -> Option<Waits> {
            Some(Waits::For {
                sources: [self.wakeup.source(), tcsos::wait::Source::NONE],
                until: None,
            })
        }

        fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
            if self.endless {
                buffer[0] = b'!';
                return Ok(Taken::of(1));
            }
            let mut waiting = self.waiting.lock().expect("the wire");
            if waiting.is_empty() {
                return Ok(Taken::NOTHING);
            }
            let datum = waiting.remove(0);
            if waiting.is_empty() {
                self.wakeup.drain();
            }
            buffer[..datum.len()].copy_from_slice(&datum);
            Ok(Taken::of(datum.len()))
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            Err("it is read and not written".to_string())
        }
    }

    /// Two devices in no group that send on their own, `quiet` and `busy`,
    /// each sending to the ground.
    ///
    /// # Arguments
    ///
    /// * `endless` - Whether `busy` sends without stopping.
    ///
    /// # Returns
    ///
    /// The system, the far end of `quiet`, and what the ground got from each
    /// of the two.
    fn wired(endless: bool) -> (System, Far, BTreeMap<String, Kept>) {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("wired.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:5100\"
        world-in: [busy, quiet]
devices:
  - type network:
      - device: busy
        address: \"127.0.0.1:7002\"
        protocol: udp
        world-out: [ground.busy]
      - device: quiet
        address: \"127.0.0.1:7003\"
        protocol: udp
        world-out: [ground.quiet]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let far = Far::new();
        let opened = far.clone();
        let heard: BTreeMap<String, Kept> =
            ["busy", "quiet"].map(|n| (n.to_string(), kept())).into();
        let hearing = heard.clone();
        let system = System::of_opening(
            &graph,
            Instant::now(),
            move |node: &Node, _: &Routes, _: &Abandon| {
                let far = match node.name.as_str() {
                    "quiet" => opened.clone(),
                    "busy" => Far::new(),
                    _ => return Ok(Box::new(NullPort::of()) as Box<dyn Port>),
                };
                let endless = endless && node.name == "busy";
                if endless {
                    far.wakeup.poke();
                }
                Ok(Box::new(Wire {
                    waiting: far.waiting,
                    wakeup: far.wakeup,
                    endless,
                }) as Box<dyn Port>)
            },
            |link: &Telemetered| {
                Ok(Box::new(Ground {
                    got: hearing[&link.source].clone(),
                    ..Default::default()
                }) as Box<dyn Port>)
            },
        )
        .expect("it opens");
        (system, far, heard)
    }

    /// Nothing is looked at by the clock to see whether it has sent: the loop
    /// sleeps until a device has, however long that is, and is woken by it.
    #[test]
    fn the_loop_sleeps_until_a_device_sends() {
        let (mut system, far, heard) = wired(false);
        let nudge = system.nudge();
        system.pass(Instant::now());
        for datum in [b"one", b"two"] {
            assert_eq!(
                system.until_next_pass(Instant::now()),
                None,
                "nothing has been sent and nothing is due"
            );
            far.sends(datum);
            // For ever, if its thread did not wake the loop.
            nudge.wait(None);
            assert_eq!(
                system.until_next_pass(Instant::now()),
                Some(Duration::ZERO)
            );
            let moved = system.pass(Instant::now());
            assert_eq!(moved.delivered, 1, "{moved:?}");
        }
        assert_eq!(
            *heard["quiet"].lock().expect("the ground"),
            [b"one".to_vec(), b"two".to_vec()]
        );
    }

    /// A device that sends without stopping has one datum a pass, and another
    /// device's is read beside it.
    #[test]
    fn a_device_that_never_stops_sending_starves_no_other() {
        let (mut system, far, heard) = wired(true);
        let nudge = system.nudge();
        let count = |name: &str| heard[name].lock().expect("the ground").len();
        let mut pass = || {
            nudge.wait(system.until_next_pass(Instant::now()));
            let before = count("busy");
            system.pass(Instant::now());
            assert!(count("busy") - before <= 1, "one datum a pass");
        };
        while count("busy") < 5 {
            pass();
        }
        far.sends(b"heard");
        // For ever, if the busy one were all that is read.
        while count("quiet") == 0 {
            pass();
        }
    }

    /// A node the ground stops is not waited for, and one it starts again
    /// is, with what it sent meanwhile.
    #[test]
    fn a_node_started_again_is_waited_for_again() {
        let (mut system, far, heard) = wired(false);
        let nudge = system.nudge();
        system.states().named("quiet").expect("it").disable();
        system.release("quiet").expect("released");
        far.sends(b"while stopped");
        system.pass(Instant::now());
        assert_eq!(system.until_next_pass(Instant::now()), None);
        assert!(heard["quiet"].lock().expect("the ground").is_empty());

        system.reopen("quiet").expect("opened again");
        while heard["quiet"].lock().expect("the ground").is_empty() {
            nudge.wait(system.until_next_pass(Instant::now()));
            system.pass(Instant::now());
        }
    }

    /// A link to the ground sends nothing from a start until the ground has
    /// matched it, and nothing again from the moment a RESTART is taken.
    #[test]
    fn nothing_goes_to_the_ground_before_a_match() {
        let got = kept();
        let matched = Matched::at_a_start();
        let mut link = Downlink::of(
            Box::new(Ground {
                got: got.clone(),
                ..Default::default()
            }),
            matched.clone(),
        );

        link.give(Arriving::ANYWHERE, b"before")
            .expect("dropped quietly");
        assert!(got.lock().expect("the record").is_empty());

        matched.connected();
        link.give(Arriving::ANYWHERE, b"matched").expect("sent");
        assert_eq!(*got.lock().expect("the record"), vec![b"matched".to_vec()]);

        matched.restart_taken();
        link.give(Arriving::ANYWHERE, b"ending")
            .expect("dropped quietly");
        assert_eq!(got.lock().expect("the record").len(), 1);
    }

    /// A node that counts how often it is read and how often it is asked, and
    /// has nothing to say.
    struct Counted {
        reads: Tally,
        asks: Tally,
    }

    impl Port for Counted {
        fn take(&mut self, _buffer: &mut [u8]) -> Result<Taken, String> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            Ok(Taken::NOTHING)
        }

        fn ask(&mut self) -> Result<(), String> {
            self.asks.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            Ok(())
        }
    }

    /// A device that answers with whatever it was given and counts the asks.
    ///
    /// [`Sensor`] with the asking counted, for the one test where stopping a
    /// node has to stop an ask as well as a read.
    struct Asked {
        readings: Kept,
        asks: Tally,
    }

    impl Port for Asked {
        fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
            let mut readings = self.readings.lock().expect("the record");
            if readings.is_empty() {
                return Ok(Taken::NOTHING);
            }
            let datum = readings.remove(0);
            buffer[..datum.len()].copy_from_slice(&datum);
            Ok(Taken::of(datum.len()))
        }

        fn ask(&mut self) -> Result<(), String> {
            self.asks.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            Err("a part that is asked is read and not written".to_string())
        }

        fn accepts(&self) -> bool {
            false
        }
    }

    /// Reads and asks, by node.
    type Counts = BTreeMap<String, (Tally, Tally)>;

    /// Devices in no group, each sending to the ground and each paced every
    /// 100 ms -- `exchanged`, an I2C part that is asked; `polled`, one that is
    /// not; `asked`, a socket that is asked -- and, where `every_pass`,
    /// `always`, which states no interval.
    ///
    /// # Arguments
    ///
    /// * `now`        - When the system starts.
    /// * `every_pass` - Whether to add `always`, read on every pass.
    ///
    /// # Returns
    ///
    /// The system, every node a [`Counted`], and the read and ask counts of
    /// each node by name.
    ///
    /// # Panics
    ///
    /// If the configuration cannot be written, read or opened.
    fn paced(now: Instant, every_pass: bool) -> (System, Counts) {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("paced.ytcs");
        let mut text = String::from(
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:5100\"
        world-in: [exchanged, asked, polled, always]
devices:
  - type i2c:
      - manufacturer unknown:
          - part unk-2:
              - device: exchanged
                address: \"0x48\"
                path: \"/dev/i2c-1\"
                trigger: \"55\"
                polling_interval: \"100 ms\"
                world-out: [ground.exchanged]
              - device: polled
                address: \"0x49\"
                path: \"/dev/i2c-1\"
                polling_interval: \"100 ms\"
                world-out: [ground.polled]
  - type network:
      - device: asked
        address: \"127.0.0.1:7002\"
        protocol: udp
        trigger: \"55\"
        polling_interval: \"100 ms\"
        world-out: [ground.asked]
",
        );
        if every_pass {
            text.push_str(
                // One more network node, under the type the text ends with.
                "      - { device: always, protocol: udp, address: \
                 \"127.0.0.1:7003\", world-out: ground.always }\n",
            );
        }
        tcsos::fs::write(&path, text).expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let counts: Counts = graph
            .nodes
            .iter()
            .map(|node| (node.name.clone(), (tally(), tally())))
            .collect();
        // Cloned into the opener, which the system keeps so that a node can
        // be opened again: the counters are reference counted, so the test
        // and the opener watch the same ones.
        let opening = counts.clone();
        let system = System::of_opening(
            &graph,
            now,
            move |node: &Node, _: &Routes, _: &Abandon| {
                let (reads, asks) = &opening[&node.name];
                Ok(Box::new(Counted {
                    reads: Arc::clone(reads),
                    asks: Arc::clone(asks),
                }) as Box<dyn Port>)
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");
        (system, counts)
    }

    /// A consolidator of a `u16` and a boolean, sending when both are new
    /// and every 100 ms, its sensors scripted and its link to the ground
    /// watched.
    ///
    /// # Arguments
    ///
    /// * `now` - When the system starts.
    ///
    /// # Returns
    ///
    /// The system, the two sensors' scripts by name, and what reaches the
    /// ground.
    ///
    /// # Panics
    ///
    /// If the configuration cannot be written, read or opened.
    fn consolidating(now: Instant) -> (System, BTreeMap<String, Kept>, Kept) {
        // Buffers for what the ground is sent, more than any test here sends.
        const SPARE: usize = 64;
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("pack.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:5100\"
        world-in: [pack]
devices:
  - type network:
      - device: temp
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out-type: u16
        world-out: [pack.temp]
      - device: valve
        address: \"127.0.0.1:7002\"
        protocol: udp
        world-out-type: boolean
        world-out: [pack.valve]
vehicle:
  - type compute:
      - compute: pack
        function: consolidator
        send: [all_new, interval]
        interval: \"100 ms\"
        defaults: [temp=0, valve=0]
        world-in: [temp, valve]
        world-out: [ground.pack]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let sensors: BTreeMap<String, Kept> = ["temp", "valve"]
            .into_iter()
            .map(|name| (name.to_string(), kept()))
            .collect();
        let ground = kept();
        let opening = sensors.clone();
        let watching = Arc::clone(&ground);
        let system = System::of_opening(
            &graph,
            now,
            move |node: &Node, routes: &Routes, _: &Abandon| {
                if let Some(c) = routes.consolidation_of(&node.name) {
                    return Ok(Box::new(ConsolidatorPort::of(
                        &node.name,
                        &c.params,
                        c.layout.clone(),
                        now,
                    )?) as Box<dyn Port>);
                }
                match opening.get(&node.name) {
                    Some(readings) => Ok(Box::new(Sensor {
                        readings: Arc::clone(readings),
                    })
                        as Box<dyn Port>),
                    None => Ok(Box::new(Ground::default()) as Box<dyn Port>),
                }
            },
            move |_: &Telemetered| {
                Ok(Box::new(Ground {
                    got: Arc::clone(&watching),
                    spare: Arc::new(TestLock::new(
                        (0..SPARE).map(|_| Vec::with_capacity(8)).collect(),
                    )),
                }) as Box<dyn Port>)
            },
        )
        .expect("it opens");
        ground.lock().expect("the record").reserve(SPARE);
        (system, sensors, ground)
    }

    /// A link to the ground that notes the thread each datum was sent on.
    struct Noting {
        /// The threads, in the order the data were sent.
        on: Arc<Mutex<Vec<std::thread::ThreadId>>>,
    }

    impl Port for Noting {
        fn take(&mut self, _buffer: &mut [u8]) -> Result<Taken, String> {
            Ok(Taken::NOTHING)
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            self.on
                .lock()
                .expect("the record")
                .push(std::thread::current().id());
            Ok(())
        }
    }

    /// A device's link to the ground has no thread of its own: what it is
    /// given is sent on the conductor's, the thread that runs the pass, so
    /// that no stack is locked into RAM for it.
    #[test]
    fn a_link_to_the_ground_is_sent_on_the_conductors_thread() {
        let now = Instant::now();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("down.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:5100\"
        world-in: [temp]
devices:
  - type network:
      - device: temp
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out-type: u16
        world-out: [ground.temp]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let readings = kept();
        let on = Arc::new(Mutex::new(Vec::new()));
        let (script, noted) = (Arc::clone(&readings), Arc::clone(&on));
        let mut system = System::of_opening(
            &graph,
            now,
            move |node: &Node, _: &Routes, _: &Abandon| match node.name.as_str()
            {
                "temp" => Ok(Box::new(Sensor {
                    readings: Arc::clone(&script),
                }) as Box<dyn Port>),
                _ => Ok(Box::new(Ground::default()) as Box<dyn Port>),
            },
            move |_: &Telemetered| {
                Ok(Box::new(Noting {
                    on: Arc::clone(&noted),
                }) as Box<dyn Port>)
            },
        )
        .expect("it opens");

        readings.lock().expect("the script").push(vec![0x12, 0x34]);
        system.pass(now);
        assert_eq!(
            *on.lock().expect("the record"),
            vec![std::thread::current().id()],
            "the reading should be sent once, on the thread that ran the pass"
        );
    }

    /// A consolidator sends at the end of the pass in which a trigger
    /// fires, each input's latest reading: when both are new, then nothing
    /// while nothing is, then, the interval come round, the one new beside
    /// the one held. A boolean that is neither 0
    /// nor 1 is refused, and the reading before it stands.
    #[test]
    fn a_consolidator_sends_what_it_has_at_the_end_of_a_pass() {
        let start = Instant::now();
        let (mut system, sensors, ground) = consolidating(start);
        let said = |name: &str, datum: &[u8]| {
            sensors[name]
                .lock()
                .expect("the script")
                .push(datum.to_vec());
        };
        let sent = || std::mem::take(&mut *ground.lock().expect("the record"));

        // Both new: 0x1234 and 1.
        said("temp", &[0x12, 0x34]);
        said("valve", &[1]);
        system.pass(start);
        assert_eq!(sent(), vec![vec![0x12, 0x34, 1]]);

        // Nothing new, and the interval not yet round: nothing.
        system.pass(start + Duration::from_millis(10));
        assert!(sent().is_empty());

        // The temperature alone, before the interval: nothing yet, all_new
        // not being met; then the interval, and it goes, the valve held.
        said("temp", &[0x00, 0x05]);
        system.pass(start + Duration::from_millis(20));
        assert!(sent().is_empty());
        system.pass(start + Duration::from_millis(100));
        assert_eq!(sent(), vec![vec![0x00, 0x05, 1]]);

        // A valve reading of 2 is no boolean: refused, and the 1 stands.
        said("valve", &[2]);
        let moved = system.pass(start + Duration::from_millis(110));
        assert!(
            moved.refused.iter().any(|(_, why)| why.contains("boolean")),
            "{:?}",
            moved.refused
        );
        said("temp", &[0x00, 0x06]);
        system.pass(start + Duration::from_millis(200));
        assert_eq!(sent(), vec![vec![0x00, 0x06, 1]]);

        // And its node's state has what its port counted, for
        // QUERY_CONSOLIDATOR: three datums, the first with every input
        // new and the other two at the interval, the valve held in both,
        // and the one boolean refused.
        let states = system.states();
        let counters = states
            .named("pack")
            .and_then(|state| state.consolidator())
            .expect("the port's counters, given its node's state");
        let counts = counters.counts();
        assert_eq!(
            (
                counts.sent,
                counts.sent_all_new,
                counts.sent_interval,
                counts.sent_moc,
                counts.refused
            ),
            (3, 1, 2, 0, 1)
        );
        let mut inputs = [Default::default(); 2];
        assert_eq!(counters.inputs(0, &mut inputs), (2, 2));
        use tcsprotocol::consolidation::InputCounts;
        assert_eq!(
            inputs,
            [
                InputCounts { held: 0, none: 0 },
                InputCounts { held: 2, none: 0 },
            ],
            "temp, then valve"
        );
    }

    /// A consolidator's passes allocate nothing once the vehicle is
    /// running: its readings are held, and its datum packed, in storage made
    /// as the configuration was loaded.
    #[test]
    fn a_consolidator_allocates_nothing_as_it_runs() {
        let start = Instant::now();
        let (mut system, sensors, ground) = consolidating(start);
        // Every reading the counted passes take, scripted beforehand, since
        // scripting one is the test's allocation and not the vehicle's.
        for count in 0..30u8 {
            for (name, datum) in [("temp", vec![0, count]), ("valve", vec![1])]
            {
                sensors[name].lock().expect("the script").push(datum);
            }
        }
        let at = |pass: u32| start + Duration::from_millis(100) * pass;
        for pass in 0..10 {
            system.pass(at(pass));
        }
        let made = counting::allocations_in(|| {
            for pass in 10..20 {
                let _ = system.pass(at(pass));
            }
        });
        assert!(
            ground.lock().expect("the record").len() >= 20,
            "the passes should have sent a datum each"
        );
        assert_eq!(made, 0, "a consolidating pass allocated");
    }

    /// A part that originates nothing and is asked has the whole exchange
    /// every `polling_interval`, counted from when it was due.
    #[test]
    fn a_quiet_part_is_asked_and_read_every_polling_interval() {
        let start = Instant::now();
        let (mut system, counts) = paced(start, false);
        let reads = || counts["exchanged"].0.load(Ordering::Relaxed);

        system.pass(start);
        assert_eq!(reads(), 1, "everything is due as the vehicle starts");
        system.pass(start + Duration::from_millis(50));
        assert_eq!(reads(), 1);
        // Late, and the next time still counted from when it was due.
        system.pass(start + Duration::from_millis(130));
        assert_eq!(reads(), 2);
        system.pass(start + Duration::from_millis(199));
        assert_eq!(reads(), 2);
        system.pass(start + Duration::from_millis(200));
        assert_eq!(reads(), 3);
        // So far behind that the next time has passed: once, and an interval
        // on, rather than every pass to catch up.
        let late = start + Duration::from_secs(1);
        system.pass(late);
        system.pass(late + Duration::from_millis(10));
        assert_eq!(reads(), 4);
        system.pass(late + Duration::from_millis(100));
        assert_eq!(reads(), 5);
    }

    /// A part that sends and is asked has its trigger alone every
    /// `polling_interval`, and is read on every pass, its answers being
    /// taken as they arrive. These nodes announce nothing, so a pass reads
    /// them whenever one is made.
    #[test]
    fn a_sending_part_is_asked_on_its_timer_and_read_on_every_pass() {
        let start = Instant::now();
        let (mut system, counts) = paced(start, false);
        let (reads, asks) = (&counts["asked"].0, &counts["asked"].1);

        system.pass(start);
        assert_eq!(
            (reads.load(Ordering::Relaxed), asks.load(Ordering::Relaxed)),
            (1, 1)
        );
        system.pass(start + Duration::from_millis(20));
        system.pass(start + Duration::from_millis(40));
        assert_eq!(
            (reads.load(Ordering::Relaxed), asks.load(Ordering::Relaxed)),
            (3, 1),
            "read every pass, asked once"
        );
        system.pass(start + Duration::from_millis(100));
        assert_eq!(
            (reads.load(Ordering::Relaxed), asks.load(Ordering::Relaxed)),
            (4, 2)
        );
    }

    /// A part that originates nothing and is not asked is read every
    /// `polling_interval`, counted from when it was due, as an asked one is.
    #[test]
    fn a_part_nothing_asks_is_read_every_polling_interval() {
        let start = Instant::now();
        let (mut system, counts) = paced(start, false);
        let reads = || counts["polled"].0.load(Ordering::Relaxed);

        system.pass(start);
        system.pass(start + Duration::from_millis(99));
        assert_eq!(reads(), 1);
        // Read late, at 130, and the next still at 200.
        system.pass(start + Duration::from_millis(130));
        assert_eq!(reads(), 2);
        system.pass(start + Duration::from_millis(199));
        assert_eq!(reads(), 2);
        system.pass(start + Duration::from_millis(200));
        assert_eq!(reads(), 3);
        // Never asked: it has no trigger.
        assert_eq!(counts["polled"].1.load(Ordering::Relaxed), 0);
    }

    /// A node that states no interval is read on every pass, where it
    /// announces nothing, as these do not.
    #[test]
    fn a_node_with_no_interval_is_read_on_every_pass() {
        let start = Instant::now();
        let (mut system, counts) = paced(start, true);
        for n in 0..5 {
            system.pass(start + Duration::from_millis(n * 20));
        }
        assert_eq!(counts["always"].0.load(Ordering::Relaxed), 5);
    }

    /// The loop waits until the next node is due by the clock, whatever else
    /// is waited for.
    #[test]
    fn the_loop_waits_for_the_next_node_that_is_due() {
        let start = Instant::now();

        // A configuration of only an asked part and a polled one: the wait
        // is until the next is due.
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("quiet.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:5100\"
        world-in: [exchanged, polled]
devices:
  - type i2c:
      - manufacturer unknown:
          - part unk-2:
              - device: exchanged
                address: \"0x48\"
                path: \"/dev/i2c-1\"
                trigger: \"55\"
                polling_interval: \"100 ms\"
                world-out: [ground.exchanged]
              - device: polled
                address: \"0x49\"
                path: \"/dev/i2c-1\"
                polling_interval: \"300 ms\"
                world-out: [ground.polled]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let mut system = System::of_opening(
            &graph,
            start,
            |_: &Node, _: &Routes, _: &Abandon| {
                Ok(Box::new(Counted {
                    reads: tally(),
                    asks: tally(),
                }) as Box<dyn Port>)
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");
        assert_eq!(system.until_next_pass(start), Some(Duration::ZERO));
        system.pass(start);
        assert_eq!(
            system.until_next_pass(start + Duration::from_millis(30)),
            Some(Duration::from_millis(70))
        );

        // A part asked on a timer is waited for between times, and shortens
        // the wait by nothing.
        let (mut system, _) = paced(start, false);
        system.pass(start);
        assert_eq!(
            system.until_next_pass(start + Duration::from_millis(30)),
            Some(Duration::from_millis(70))
        );
    }

    /// A node the ground has stopped is not read, not asked, and not
    /// delivered to.
    ///
    /// Through a whole pass rather than through the fabric alone, because what
    /// is being tested is that the state the command interpreter stores into
    /// is the state the pass reads: the fabric asks its gate, the gate is the
    /// node states, and `System` is where the two are joined.
    ///
    /// Two nodes, so that both ends of a link can be stopped in turn -- the
    /// one that produces and the one that is delivered to -- which are the two
    /// things stopping a node has to mean.
    #[test]
    fn a_node_the_ground_has_stopped_moves_nothing() {
        let start = Instant::now();

        // A part that sends and is triggered on a timer, which is the pace
        // whose ask is a step of its own: stopping such a node has to stop the
        // trigger as well as the read, and the two are separate calls.
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("stopped.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type network:
      - device: asked
        address: \"127.0.0.1:7005\"
        protocol: udp
        trigger: \"55\"
        polling_interval: \"100 ms\"
        world-out: [average.asked]
vehicle:
  - type compute:
      - compute: average
        function: mean
        world-in: [asked]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let readings = kept();
        let arrived: Kept = kept();
        let asks = tally();

        let scripted = readings.clone();
        let watched = arrived.clone();
        let counted = asks.clone();
        let mut system = System::of_opening(
            &graph,
            start,
            move |node: &Node, _: &Routes, _: &Abandon| match node
                .node_type
                .as_str()
            {
                "network" => Ok(Box::new(Asked {
                    readings: scripted.clone(),
                    asks: counted.clone(),
                }) as Box<dyn Port>),
                _ => Ok(Box::new(Ground {
                    got: watched.clone(),
                    ..Default::default()
                }) as Box<dyn Port>),
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");

        // Running: the part is asked, the reading is taken, and it reaches the
        // node the link goes to.
        readings.lock().expect("the record").push(b"warm".to_vec());
        let moved = system.pass(start);
        assert_eq!(moved.delivered, 1, "{moved:?}");
        assert_eq!(moved.dropped, 0);
        assert_eq!(asks.load(Ordering::Relaxed), 1, "it was asked");
        assert_eq!(arrived.lock().expect("the record").len(), 1);

        let states = system.states();

        // Stopped, as a STOP_NODE stops it: not asked, not read, and the
        // reading waiting in it stays there.
        states.named("asked").expect("the node").disable();
        assert_eq!(states.disabled(), vec!["asked"]);
        readings.lock().expect("the record").push(b"cold".to_vec());
        let moved = system.pass(start + Duration::from_millis(100));
        assert_eq!(moved.delivered, 0, "{moved:?}");
        assert!(moved.all_delivered(), "and nothing is reported: {moved:?}");
        assert_eq!(
            asks.load(Ordering::Relaxed),
            1,
            "a stopped node is not asked either"
        );
        assert_eq!(
            readings.lock().expect("the record").len(),
            1,
            "the reading was not taken"
        );
        assert_eq!(arrived.lock().expect("the record").len(), 1);

        // And with the other end stopped instead, the reading is taken and the
        // delivery is dropped and counted -- not queued. A queue for a node
        // nobody has re-enabled is a queue that grows without bound, and a
        // reading delivered minutes later is a reading that describes a moment
        // that has passed.
        states.named("asked").expect("the node").enable();
        states.named("average").expect("the computation").disable();
        let moved = system.pass(start + Duration::from_millis(200));
        assert_eq!(moved.dropped, 1, "the delivery was dropped: {moved:?}");
        assert_eq!(moved.delivered, 0, "{moved:?}");
        assert!(
            moved.all_delivered(),
            "dropped is not refused: a node the ground stopped is the \
             configuration working as asked and not a fault: {moved:?}"
        );
        assert_eq!(
            arrived.lock().expect("the record").len(),
            1,
            "nothing new arrived"
        );

        // Started again, it moves what it moves.
        states.named("average").expect("the computation").enable();
        assert!(states.disabled().is_empty());
        readings.lock().expect("the record").push(b"warm".to_vec());
        let moved = system.pass(start + Duration::from_millis(300));
        assert_eq!(moved.delivered, 1, "{moved:?}");
        assert_eq!(moved.dropped, 0);
        assert_eq!(arrived.lock().expect("the record").len(), 2);
    }

    /// Every node counts what it has moved, and the counts survive a stop.
    ///
    /// What a node has done since the vehicle started, which is a different
    /// claim from what a pass did: a query answered from a pass's figures
    /// would answer about the last twenty milliseconds. So the counts are the
    /// node's own, they go on where a disable left them, and a node that was
    /// stopped and started again has moved what it moved before -- an
    /// operator asking what a device has done wants the answer for the
    /// flight.
    #[test]
    fn a_node_counts_what_it_has_moved_and_keeps_it_through_a_stop() {
        let start = Instant::now();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("counted.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type network:
      - device: asked
        address: \"127.0.0.1:7009\"
        protocol: udp
        trigger: \"55\"
        polling_interval: \"100 ms\"
        world-out: [average.asked]
vehicle:
  - type compute:
      - compute: average
        function: mean
        world-in: [asked]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let readings = kept();
        let asks = tally();
        let scripted = readings.clone();
        let counted = asks.clone();
        let mut system = System::of_opening(
            &graph,
            start,
            move |node: &Node, _: &Routes, _: &Abandon| match node
                .node_type
                .as_str()
            {
                "network" => Ok(Box::new(Asked {
                    readings: scripted.clone(),
                    asks: counted.clone(),
                }) as Box<dyn Port>),
                _ => Ok(Box::new(Ground::default()) as Box<dyn Port>),
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");

        let states = system.states();
        let counts =
            |node: &str| states.named(node).expect("the node").counts();

        // Nothing has moved, and nothing has a time: a node that has never
        // spoken is not a node that went quiet.
        assert_eq!(counts("asked").taken_bytes, 0);
        assert_eq!(counts("asked").last_moved, None);

        // A pass with nothing to read: the trigger goes out and is counted,
        // and a read of nought bytes is counted as neither a read nor a
        // failure -- a silent device would otherwise be the busiest thing in
        // the telemetry.
        system.pass(start);
        assert_eq!(counts("asked").asks, 1, "the trigger went out");
        assert_eq!(counts("asked").reads, 0, "nothing was there to read");
        assert_eq!(counts("asked").last_moved, None);

        // And one with a reading, which the computation is given.
        readings.lock().expect("the record").push(b"warm".to_vec());
        system.pass(start + Duration::from_millis(100));
        let taken = counts("asked");
        assert_eq!((taken.reads, taken.taken_bytes), (1, 4));
        assert!(taken.last_moved.is_some(), "and when it last moved");
        let given = counts("average");
        assert_eq!(
            (given.writes, given.given_bytes),
            (1, 4),
            "the computation was given it"
        );

        // The sample is the bytes themselves, for an operator who wants to see
        // them rather than count them.
        let samples = states.named("asked").expect("the node").samples();
        assert_eq!(samples.taken.data(), b"warm");
        assert_eq!(
            states
                .named("average")
                .expect("the node")
                .samples()
                .given
                .data(),
            b"warm"
        );

        // Stopped: a delivery to it is dropped and counted apart from the
        // refusals, a dropped delivery being the configuration working as the
        // ground asked rather than a node that would not take what it was
        // given.
        states.named("average").expect("the node").disable();
        readings.lock().expect("the record").push(b"cold".to_vec());
        system.pass(start + Duration::from_millis(200));
        assert_eq!(counts("average").dropped, 1);
        assert_eq!(counts("average").writes, 1, "and no second delivery");

        // Started again, the counts go on from where they were.
        states.named("average").expect("the node").enable();
        readings.lock().expect("the record").push(b"warm".to_vec());
        system.pass(start + Duration::from_millis(300));
        let given = counts("average");
        assert_eq!(
            (given.writes, given.given_bytes),
            (2, 8),
            "a node stopped and started again has moved what it moved before"
        );
        assert_eq!(given.dropped, 1, "and the drop is still counted");
    }

    /// A node turned some datagrams away as a stranger's.
    struct Besieged {
        turned_away: u64,
    }

    impl Port for Besieged {
        fn take(&mut self, _buffer: &mut [u8]) -> Result<Taken, String> {
            Ok(Taken::NOTHING)
        }

        fn strangers(&mut self) -> u64 {
            std::mem::take(&mut self.turned_away)
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            Ok(())
        }
    }

    /// What a node's socket turned away is in its counts, for the ground to
    /// see, though the read that turned it away found nothing of the
    /// device's: that is the read a flood of strangers looks like.
    #[test]
    fn the_strangers_a_node_turned_away_are_counted() {
        let start = Instant::now();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("besieged.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type network:
      - device: asked
        address: \"127.0.0.1:7010\"
        protocol: udp
        trigger: \"[55]\"
        polling_interval: \"100 ms\"
        world-out: [average.asked]
vehicle:
  - type compute:
      - compute: average
        function: mean
        world-in: [asked]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let mut system = System::of_opening(
            &graph,
            start,
            |node: &Node, _: &Routes, _: &Abandon| match node.node_type.as_str()
            {
                "network" => {
                    Ok(Box::new(Besieged { turned_away: 3 }) as Box<dyn Port>)
                }
                _ => Ok(Box::new(Ground::default()) as Box<dyn Port>),
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");
        let states = system.states();
        let counts =
            |node: &str| states.named(node).expect("the node").counts();

        system.pass(start);
        assert_eq!(counts("asked").strangers, 3);
        assert_eq!(
            counts("asked").reads,
            0,
            "nothing of the device's was read"
        );
        system.pass(start + Duration::from_millis(100));
        assert_eq!(counts("asked").strangers, 3, "and each is counted once");
    }

    /// A ping node whose thread cannot be started ends the vehicle, since
    /// the ground may not enable it again; any other is left for the ground.
    #[test]
    fn a_ping_node_without_its_thread_ends_the_vehicle() {
        assert!(super::ends_without_thread("ping"));
        assert!(!super::ends_without_thread("rectangular_wave"));
        assert!(!super::ends_without_thread("compute"));
    }

    /// A node whose thread cannot be started is left disabled, the vehicle
    /// runs on, and its status says the nodes are without a thread; enabling
    /// it once a thread can be had runs it, and the status is clear again.
    /// Before, a thread that would not start ended the child.
    #[test]
    fn a_node_without_its_thread_is_left_disabled_until_enabled() {
        use tcsprotocol::status::ErrorNumber;
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("threadless.ytcs");
        tcsos::fs::write(
            &path,
            "vehicle:
  - type compute:
      - compute: wave
        duty_factor: \"50 %\"
        function: \"rectangular_wave\"
        high_state: \"1\"
        low_state: \"0\"
        period: \"1 s\"
        phase: \"0 deg\"
        polling_interval: \"100 ms\"
        type-out: \"boolean\"
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let mut system = crate::runtime::thread::refusing(|| {
            System::of_opening(
                &graph,
                Instant::now(),
                |_: &Node, _: &Routes, _: &Abandon| {
                    Ok(Box::new(Ground::default()) as Box<dyn Port>)
                },
                |_: &Telemetered| {
                    Ok(Box::new(Ground::default()) as Box<dyn Port>)
                },
            )
        })
        .expect("it runs on without the node");
        let states = system.states();
        assert_eq!(system.holds(), 0, "nothing is held for it");
        assert!(!states.is_enabled("wave"), "it is left disabled");
        assert!(
            states.named("wave").expect("the node").is_threadless(),
            "and QUERY_NODE says why"
        );
        assert_eq!(
            crate::runtime::vehicle_status::now().nodes,
            ErrorNumber::NoThread
        );

        // Asked again while threads are still refused: still disabled, and
        // still said.
        let why = crate::runtime::thread::refusing(|| system.reopen("wave"))
            .expect_err("its thread is still refused");
        assert!(why.contains("its thread cannot be started"), "{why}");
        assert!(!states.is_enabled("wave"));
        assert_eq!(
            crate::runtime::vehicle_status::now().nodes,
            ErrorNumber::NoThread
        );

        // And once a thread can be had.
        system.reopen("wave").expect("it starts now");
        assert_eq!(system.holds(), 1);
        assert!(states.is_enabled("wave"));
        assert!(!states.named("wave").expect("the node").is_threadless());
        assert_eq!(
            crate::runtime::vehicle_status::now().nodes,
            ErrorNumber::NoError
        );
    }

    /// A stopped node gives up what it held, and starting it opens it again.
    ///
    /// Through the opener, because that is the claim: releasing a node drops
    /// the port, and the port is what owns the device, the bus address or the
    /// socket -- so a node held open but idle, which looks from outside like a
    /// node that is running, is exactly what this rules out. Opening it again
    /// is the same work as starting it was, by the same function, so it can
    /// fail the same ways.
    #[test]
    fn a_stopped_node_gives_up_what_it_held() {
        let start = Instant::now();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("released.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type network:
      - device: asked
        address: \"127.0.0.1:7006\"
        polling_interval: \"100 ms\"
        protocol: udp
        world-out: [average.asked]
vehicle:
  - type compute:
      - compute: average
        function: mean
        world-in: [asked]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        // How many times each node has been opened, and whether the next
        // opening is to fail.
        let opens = tally();
        let broken = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let counted = opens.clone();
        let failing = broken.clone();
        let mut system = System::of_opening(
            &graph,
            start,
            move |_: &Node, _: &Routes, _: &Abandon| {
                if failing.load(Ordering::Relaxed) {
                    return Err("/dev/nothing is not there".to_string());
                }
                counted.fetch_add(1, Ordering::Relaxed);
                Ok(Box::new(Ground::default()) as Box<dyn Port>)
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");

        assert_eq!(
            opens.load(Ordering::Relaxed),
            2,
            "both nodes were opened at startup"
        );
        let states = system.states();

        // Stopped, as the command interpreter stops it, and then released as
        // the pass does between stages.
        states.named("asked").expect("the node").disable();
        system.release("asked").expect("it is released");
        assert_eq!(
            system.holds(),
            1,
            "the node is gone and the computation it fed remains"
        );

        // Releasing twice is success: a stop that arrives twice is the
        // ordinary case on a link with latency.
        system.release("asked").expect("releasing twice is success");

        // A node that will not open is left stopped and the reason given
        // back, rather than left enabled over a port that is not there.
        broken.store(true, Ordering::Relaxed);
        let why = system.reopen("asked").expect_err("it cannot open");
        assert!(why.contains("not there"), "{why}");
        assert!(
            !states.is_enabled("asked"),
            "a node that would not open stays stopped"
        );

        // And opened again, it is opened by the same function and let back in.
        broken.store(false, Ordering::Relaxed);
        system.reopen("asked").expect("it opens again");
        assert_eq!(opens.load(Ordering::Relaxed), 3, "the opener ran again");
        assert!(states.is_enabled("asked"), "and the flag goes up with it");
        assert!(states.disabled().is_empty());

        // A name the configuration does not have is refused rather than
        // quietly doing nothing.
        assert!(system.reopen("nobody").is_err());
        assert!(system.release("nobody").is_err());
    }

    /// Work handed over by the command interpreter is done by the pass, and
    /// the thread that asked is told how it went.
    ///
    /// From another thread, because that is where it comes from: the command
    /// interpreter has its own, and the whole point of the handover is that
    /// neither thread does the other's work.
    #[test]
    fn work_handed_over_is_done_by_the_pass() {
        let start = Instant::now();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("handed.ytcs");
        tcsos::fs::write(
            &path,
            "devices:
  - type network:
      - device: asked
        address: \"127.0.0.1:7007\"
        polling_interval: \"100 ms\"
        protocol: udp
        world-out: [average.asked]
vehicle:
  - type compute:
      - compute: average
        function: mean
        world-in: [asked]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let mut system = System::of_opening(
            &graph,
            start,
            |_: &Node, _: &Routes, _: &Abandon| {
                Ok(Box::new(Ground::default()) as Box<dyn Port>)
            },
            |_: &Telemetered| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect("it opens");

        let states = system.states();
        let bench = system.workbench();
        states.named("asked").expect("the node").disable();

        // Asked from another thread, which blocks until a pass takes it.
        let asking = tcsos::thread::spawn(move || {
            bench.ask(Work::Disable("asked".into()))
        });

        // The pass takes the work between its stages and answers it.
        let waited = Instant::now();
        while system.holds() == 2 && waited.elapsed() < Duration::from_secs(5) {
            system.pass(Instant::now());
        }
        assert_eq!(system.holds(), 1, "the pass released it");
        assert_eq!(
            asking.join().expect("the asking thread"),
            Ok(()),
            "and the thread that asked was told"
        );
    }

    /// The shipped example, with the three sensors scripted and the ground
    /// link and the heaters watched.
    struct Vehicle {
        system: System,
        ground: Kept,
        heaters: Kept,
        /// What the sensors sent over their own links to the ground.
        telemetry: Kept,
        log: std::path::PathBuf,
        /// Each sensor's script, kept so that a test can feed it again.
        ///
        /// A test of one pass scripts the readings once and is done; a test
        /// of something that happens *between* passes has to give the sensors
        /// something to say on the second one.
        sensors: BTreeMap<String, Kept>,
        /// The directory `log` is, removed when the vehicle is dropped. The
        /// last field, because fields are dropped in the order they are
        /// declared: the system writing into it is dropped first, so the
        /// directory outlives every write, and nothing is left behind in the
        /// temporary directory once the test is done.
        _log_directory: tempfile::TempDir,
    }

    impl Vehicle {
        /// Gives one sensor another reading, for the next pass to take.
        ///
        /// # Arguments
        ///
        /// * `name`  - The sensor, as the configuration calls it.
        /// * `datum` - The reading, added after any it has not yet said.
        ///
        /// # Panics
        ///
        /// If there is no sensor called `name`.
        fn scripted(&self, name: &str, datum: &[u8]) {
            self.sensors
                .get(name)
                .unwrap_or_else(|| {
                    panic!("there is no sensor called \"{name}\" here")
                })
                .lock()
                .expect("the record")
                .push(datum.to_vec());
        }
    }

    /// Opens the shipped thermostat example with its hardware simulated.
    ///
    /// Its sensors are scripted, its heaters, its ground link and each
    /// source's link to the ground are watched, and its log writes into a
    /// directory of the test's own; every other node is opened for real.
    ///
    /// # Arguments
    ///
    /// * `now`      - When the system starts.
    /// * `readings` - Each sensor's first reading, by its name; a sensor
    ///                not named has nothing to say.
    ///
    /// # Returns
    ///
    /// The vehicle, with what the test watches.
    ///
    /// # Panics
    ///
    /// If the example cannot be read or opened.
    fn vehicle(now: Instant, readings: &[(&str, &[u8])]) -> Vehicle {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut graph = Graph::load(root.join("tests/manual/thermostat.ytcs"))
            .expect("the example reads");

        // The log writes into a directory of this test's own; the example's is
        // a place on a vehicle. The vehicle keeps it, so that it outlives the
        // system writing into it and goes when the vehicle does.
        let where_ = tempfile::tempdir().expect("a directory");
        for node in graph.nodes.iter_mut() {
            if node.node_type == "log" {
                node.attributes.insert(
                    "directory".to_string(),
                    Scalar::of(where_.path().to_str().expect("a path")),
                );
            }
        }
        let log = where_.path().to_path_buf();

        // One script per sensor, shared with the test: see `Vehicle::scripted`.
        let sensors: BTreeMap<String, Kept> = readings
            .iter()
            .map(|(name, datum)| {
                (
                    name.to_string(),
                    Arc::new(TestLock::new(vec![datum.to_vec()])),
                )
            })
            .collect();

        let ground = kept();
        let heaters = kept();
        let telemetry = kept();

        // Cloned into the opener for the reason above: what the test watches
        // and what the opener fills are the same reference-counted places.
        let opening_heaters = Arc::clone(&heaters);
        let opening_ground = Arc::clone(&ground);
        let opening_sensors = sensors.clone();
        let system = System::of_opening(
            &graph,
            now,
            move |node: &Node, routes: &Routes, abandon: &Abandon| {
                match node.node_type.as_str() {
                    // The nodes that would touch hardware.
                    "i2c" | "spi" => Ok(Box::new(Sensor {
                        readings: opening_sensors
                            .get(&node.name)
                            .map_or_else(kept, Arc::clone),
                    })
                        as Box<dyn Port>),
                    "gpio_in" | "gpio_out" | "gpio_inout" => {
                        Ok(Box::new(Ground {
                            got: Arc::clone(&opening_heaters),
                            ..Default::default()
                        }) as Box<dyn Port>)
                    }
                    "gateway_radio" => Ok(Box::new(Ground {
                        got: Arc::clone(&opening_ground),
                        ..Default::default()
                    })
                        as Box<dyn Port>),
                    // And the ones that need nothing but a configuration, which
                    // are opened for real.
                    _ => open(node, routes, abandon, &SegSend::none(), None),
                }
            },
            // What goes to the ground, watched rather than sent: there is no
            // ground station here to bind the other end. A line drawn into the
            // gateway node arrives at its source's own link, so those are what
            // the ground is watched at; an untouched device's link is watched
            // apart.
            |link: &Telemetered| {
                let got = match link.via {
                    Via::Gateway(_) => Arc::clone(&ground),
                    Via::DeviceTelemetry => Arc::clone(&telemetry),
                };
                Ok(Box::new(Ground {
                    got,
                    ..Default::default()
                }) as Box<dyn Port>)
            },
        )
        .expect("the example opens");

        Vehicle {
            system,
            ground,
            heaters,
            telemetry,
            log,
            sensors,
            _log_directory: where_,
        }
    }

    /// Counting the allocations made on one thread, for
    /// [`a_running_pass_allocates_nothing`].
    ///
    /// The process's allocator, counting a thread's allocations while that
    /// thread asks it to and passing everything to the system allocator.
    /// Per thread, so that the other tests of this binary, running beside it,
    /// are not counted.
    mod counting {
        use std::alloc::{GlobalAlloc, Layout, System};
        use std::cell::Cell;

        thread_local! {
            static COUNTING: Cell<bool> = const { Cell::new(false) };
            static COUNT: Cell<usize> = const { Cell::new(0) };
        }

        pub struct Counting;

        fn note() {
            // `try_with`, because an allocation can come while a thread is
            // being torn down, when its locals are gone.
            if COUNTING.try_with(Cell::get).unwrap_or(false) {
                let _ = COUNT.try_with(|count| count.set(count.get() + 1));
            }
        }

        // SAFETY: GlobalAlloc asks that an allocator not unwind and that it
        // give and take back memory as its layouts say. Every method here
        // hands its arguments unchanged to System, which keeps that contract,
        // and before it only counts: `note` touches two const-initialized
        // thread locals through `try_with`, which neither allocates nor
        // panics, even while the thread is being torn down.
        unsafe impl GlobalAlloc for Counting {
            unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
                note();
                System.alloc(layout)
            }

            unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
                note();
                System.alloc_zeroed(layout)
            }

            unsafe fn realloc(
                &self,
                ptr: *mut u8,
                layout: Layout,
                size: usize,
            ) -> *mut u8 {
                note();
                System.realloc(ptr, layout, size)
            }

            unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
                System.dealloc(ptr, layout)
            }
        }

        #[global_allocator]
        static ALLOCATOR: Counting = Counting;

        /// Counts how many allocations `work` makes on this thread.
        ///
        /// # Arguments
        ///
        /// * `work` - What to count, run once.
        ///
        /// # Returns
        ///
        /// How many allocations, zeroed allocations and reallocations it
        /// made.
        pub fn allocations_in(work: impl FnOnce()) -> usize {
            COUNT.with(|count| count.set(0));
            COUNTING.with(|on| on.set(true));
            work();
            COUNTING.with(|on| on.set(false));
            COUNT.with(Cell::get)
        }
    }

    /// A sensor that answers every read with the same reading.
    struct Steady {
        reading: &'static [u8],
    }

    impl Port for Steady {
        fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
            buffer[..self.reading.len()].copy_from_slice(self.reading);
            Ok(Taken::of(self.reading.len()))
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            Err("a sensor is read and not written".to_string())
        }

        fn accepts(&self) -> bool {
            false
        }
    }

    /// Somewhere a datum can go, keeping nothing but a count.
    struct Sink {
        got: Tally,
    }

    impl Port for Sink {
        fn take(&mut self, _buffer: &mut [u8]) -> Result<Taken, String> {
            Ok(Taken::NOTHING)
        }

        fn give(
            &mut self,
            _arriving: Arriving<'_>,
            _data: &[u8],
        ) -> Result<(), String> {
            self.got.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    /// Once it is running, a pass allocates nothing.
    ///
    /// The rule for everything after the main loop is entered: what a pass
    /// needs is set up as the vehicle starts and reused. The worked example,
    /// its sensors reading steadily, run for a while to settle -- the first
    /// passes may grow what is kept for later ones, once -- and then counted:
    /// reading the group, converting and voting, deciding, driving the
    /// heaters, telling the ground and writing the log.
    #[test]
    fn a_running_pass_allocates_nothing() {
        let where_ = tempfile::tempdir().expect("a directory");
        let delivered = tally();
        let start = Instant::now();
        let mut system = steady_thermostat(where_.path(), &delivered, start);

        // A group's reading every 100 ms: one pass per interval.
        let at = |pass: u32| start + Duration::from_millis(100) * pass;
        for pass in 0..10 {
            let moved = system.pass(at(pass));
            assert!(moved.all_delivered(), "{:?}", moved.refused);
        }
        let before = delivered.load(Ordering::Relaxed);

        let made = counting::allocations_in(|| {
            for pass in 10..30 {
                let _ = system.pass(at(pass));
            }
        });

        assert!(
            delivered.load(Ordering::Relaxed) > before,
            "the passes counted should have delivered something"
        );
        assert_eq!(
            made, 0,
            "twenty running passes allocated {made} times: something in the \
             main loop is allocating again"
        );
    }

    /// Setting a setpoint from the ground allocates nothing on the way: the
    /// SET_NODE read off the link, the work handed to the pass, and the pass
    /// applying it and answering.
    ///
    /// Two threads, as aboard: one reads the commands and asks, and the other
    /// makes the passes. Each counts its own.
    #[test]
    fn setting_a_setpoint_allocates_nothing() {
        use tcsprotocol::{Command, NodeId, SetNodeCommand};

        let where_ = tempfile::tempdir().expect("a directory");
        let delivered = tally();
        let start = Instant::now();
        let mut system = steady_thermostat(where_.path(), &delivered, start);
        let bench = system.workbench();
        let thermostat = system
            .states()
            .named("thermostat")
            .expect("the thermostat")
            .shared_name();

        // The commands as they arrive, made before anything is counted.
        let datagrams: Vec<Vec<u8>> = (0..30)
            .map(|sequence| {
                // A setpoint is a kelvin, as the thermostat's type-in is.
                let kelvin = if sequence % 2 == 0 { 280.0 } else { 300.0 };
                let value = tcsprotocol::node::vehicle::compute::value_bytes(
                    kelvin,
                    tcsprotocol::unit::Unit::Kelvin,
                )
                .expect("a temperature");
                Command::SetNode(
                    SetNodeCommand::new(
                        sequence,
                        NodeId::of(0),
                        "setpoint",
                        &value,
                    )
                    .expect("it fits"),
                )
                .to_bytes()
            })
            .collect();

        // When the asking thread starts counting, so that the passes start
        // then too, and when it has finished.
        let counting = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let started = Arc::clone(&counting);
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let finished = Arc::clone(&done);
        let asking = tcsos::thread::spawn(move || {
            // What the command thread does with each: read it, and hand the
            // setting to the pass by the node's shared name.
            let round = |datagram: &[u8]| {
                let Ok(Command::SetNode(set)) = Command::read(datagram) else {
                    panic!("a SET_NODE");
                };
                bench.ask(Work::Set {
                    node: Arc::clone(&thermostat),
                    attribute: set.attribute,
                    value: set.value,
                })
            };
            for datagram in &datagrams[..10] {
                round(datagram).expect("the first ones are set");
            }
            let mut answers = Vec::with_capacity(20);
            started.store(true, Ordering::SeqCst);
            let made = counting::allocations_in(|| {
                for datagram in &datagrams[10..] {
                    answers.push(round(datagram));
                }
            });
            finished.store(true, Ordering::SeqCst);
            (made, answers)
        });

        let at = |pass: u32| start + Duration::from_millis(100) * pass;
        let mut pass = 0;
        // Until the asking thread is counting: the passes that answer its
        // first ten.
        while !counting.load(Ordering::SeqCst) {
            let _ = system.pass(at(pass));
            pass += 1;
        }
        let made = counting::allocations_in(|| {
            while !done.load(Ordering::SeqCst) {
                let _ = system.pass(at(pass));
                pass += 1;
            }
        });
        let (asked, answers) = asking.join().expect("the asking thread");

        assert!(
            answers.iter().all(Result::is_ok),
            "every setpoint is set: {answers:?}"
        );
        assert_eq!(answers.len(), 20);
        assert_eq!(
            asked, 0,
            "reading and handing over allocated {asked} times"
        );
        assert_eq!(made, 0, "the passes doing the work allocated {made} times");
    }

    /// The shipped thermostat, with its sensors steady, its heaters and the
    /// ground counting what reaches them, and its log in `log_in`: a vehicle
    /// that can be made to pass for ever.
    ///
    /// # Arguments
    ///
    /// * `log_in`    - The directory the log writes into.
    /// * `delivered` - Counts every datum that reaches a heater, the ground
    ///                 link or a source's link to the ground.
    /// * `start`     - When the system starts.
    ///
    /// # Returns
    ///
    /// The system, open.
    ///
    /// # Panics
    ///
    /// If the example cannot be read or opened.
    fn steady_thermostat(
        log_in: &Path,
        delivered: &Tally,
        start: Instant,
    ) -> System {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut graph = Graph::load(root.join("tests/manual/thermostat.ytcs"))
            .expect("the example reads");
        for node in graph.nodes.iter_mut() {
            if node.node_type == "log" {
                node.attributes.insert(
                    "directory".to_string(),
                    Scalar::of(log_in.to_str().expect("a path")),
                );
            }
        }

        let opening = Arc::clone(delivered);
        let watched = Arc::clone(delivered);
        System::of_opening(
            &graph,
            start,
            move |node: &Node, routes: &Routes, abandon: &Abandon| match node
                .node_type
                .as_str()
            {
                "i2c" => Ok(Box::new(Steady {
                    reading: &[0x01, 0x00],
                }) as Box<dyn Port>),
                "spi" => Ok(Box::new(Steady {
                    reading: &[0x00, 0x00, 0x10, 0x00],
                }) as Box<dyn Port>),
                "gpio_in" | "gpio_out" | "gpio_inout" | "gateway_radio" => {
                    Ok(Box::new(Sink {
                        got: Arc::clone(&opening),
                    }) as Box<dyn Port>)
                }
                _ => open(node, routes, abandon, &SegSend::none(), None),
            },
            move |_: &Telemetered| {
                Ok(Box::new(Sink {
                    got: Arc::clone(&watched),
                }) as Box<dyn Port>)
            },
        )
        .expect("the example opens")
    }

    /// What every command and every beacon goes through allocates nothing:
    /// whether a datagram came from where the configuration says, the
    /// command read from it, its answer packed by a packer that is reused,
    /// and a beacon packed by a packer that is. What the command thread and
    /// the beacon thread do for each, but for the socket.
    #[test]
    fn answering_and_beaconing_allocate_nothing() {
        use tcsprotocol::{
            came_from, AnswerPacker, Beacon, BeaconPacker, Command,
            CommandStatus, ConfigDigest, ConfigVersion, HostPort, NodeId,
            PingTelemetry, SetNodeCommand, Telemetry,
        };

        let stated = HostPort {
            address: "127.0.0.1".to_string(),
            port: 4000,
        };
        let from: tcsos::net::SocketAddr =
            "127.0.0.1:4000".parse().expect("an address");
        let stranger: tcsos::net::SocketAddr =
            "10.0.0.1:4000".parse().expect("an address");
        let beacon = Beacon::new(
            7,
            ConfigVersion::of_this_build(),
            ConfigDigest([0x5a; 16]),
            tcsprotocol::graph::link_table::LinkDigest([0x6b; 16]),
        );
        let answer =
            Telemetry::Ping(PingTelemetry::new(3, CommandStatus::Success));
        // The longest command there is, as it arrives.
        let asked = Command::SetNode(
            SetNodeCommand::new(
                9,
                NodeId(3),
                &"a".repeat(tcsprotocol::ATTRIBUTE_BYTES),
                &[0x5a; tcsprotocol::VALUE_BYTES],
            )
            .expect("the longest fits"),
        )
        .to_bytes();
        // Made once, as each thread makes its own.
        let mut answers = AnswerPacker::new();
        let mut packer = BeaconPacker::new();

        let made = counting::allocations_in(|| {
            for _ in 0..10 {
                assert!(came_from(&stated, &from));
                assert!(!came_from(&stated, &stranger));
                assert!(matches!(
                    Command::read(&asked),
                    Ok(Command::SetNode(_))
                ));
                assert!(!answers.pack(&answer).is_empty());
                assert!(!packer.pack(&beacon).is_empty());
            }
        });
        assert_eq!(
            made, 0,
            "a command's or a beacon's way allocated {made} times"
        );
    }

    /// A pass of the worked example, from the sensors to the heaters.
    ///
    /// The test this module exists for: one pass, driven by the schedule,
    /// doing everything the configuration describes. Three cold readings in,
    /// three temperatures and their mean to the ground, four records in the
    /// log, and the heaters asserted.
    #[test]
    fn one_pass_runs_the_whole_configuration() {
        let start = Instant::now();
        let mut vehicle = vehicle(
            start,
            &[
                ("temp_1", &[0x01, 0x00]),
                ("temp_2", &[0x01, 0x00]),
                ("temp_3", &[0x00, 0x00, 0x10, 0x00]),
            ],
        );

        // Everything is due at a start, so one pass reads the group.
        let moved = vehicle.system.pass(start);
        assert!(moved.all_delivered(), "{:?}", moved.refused);

        // A temperature on a link is a value, so it is read back as one; a
        // decision is text, and comes through as it stands. Written the one
        // way for both so that what the ground received reads as what it
        // means rather than as four bytes.
        let to_ground: Vec<String> = vehicle
            .ground
            .lock()
            .expect("the record")
            .iter()
            .map(|datum| {
                match crate::node::vehicle::compute::from_value(
                    datum,
                    tcsprotocol::unit::Unit::Kelvin,
                    "the ground",
                ) {
                    Ok(number) => format!("{number}"),
                    // A decision, sent as the u8 the heaters' switches
                    // take: shown as the number it is.
                    Err(_) => datum
                        .iter()
                        .map(|byte| byte.to_string())
                        .collect::<Vec<_>>()
                        .join(" "),
                }
            })
            .collect();
        // The three readings, the temperatures voted out of them, and the
        // decision. The vote is taken once two readings have arrived and
        // again at the third, so there are two: the first over whichever two
        // came first -- 289.15, or the middle of 289.15 and 287.3188 --
        // and the second over all three, 289.15 and not the mean's
        // 288.5396: sorted, the readings are 287.3188, 289.15 and 289.15, so
        // the median is 289.15 and the low one is left out -- which is what
        // a trio is for.
        //
        // The readings in any order among themselves: each goes to the ground
        // on a link of its own, and the three are sent at once, in one wave,
        // where the order three sockets are written in is nobody's. What is
        // ordered is the waves: every reading is on its way before the vote
        // over them, and the vote before the decision taken from it.
        assert_eq!(to_ground.len(), 6, "{to_ground:?}");
        let mut readings = to_ground[..3].to_vec();
        readings.sort();
        assert_eq!(
            readings,
            ["287.3188", "289.15", "289.15"],
            "the ground should have the three readings first: {to_ground:?}"
        );
        assert!(
            ["289.15", "288.2344"].contains(&to_ground[3].as_str()),
            "then the vote over the first two: {to_ground:?}"
        );
        assert_eq!(
            to_ground[4..],
            ["289.15", "1"],
            "and then the vote over all three, and the decision"
        );
        assert_eq!(
            vehicle.heaters.lock().expect("the record").clone(),
            // One decision, reaching both heaters: they are driven together,
            // so that one failing leaves the other warming the mass.
            vec![vec![1u8], vec![1u8]],
            "a zone below the band should have both its heaters on"
        );
        assert!(
            vehicle.telemetry.lock().expect("the record").is_empty(),
            "the sensors are drawn into their conversions, and report only \
             through them"
        );

        // And the log holds the pass: one segment file with something in it,
        // flushed by the pass itself rather than by anything this test did.
        let written: Vec<tcsos::fs::DirEntry> =
            tcsos::fs::read_dir(&vehicle.log)
                .expect("the log directory")
                .map(|entry| entry.expect("an entry"))
                .collect();
        assert_eq!(written.len(), 1, "one segment file");
        assert!(
            written[0].metadata().expect("its size").len() > 0,
            "the pass should have flushed the log"
        );
    }

    /// The directory a test's log writes into goes with the vehicle, rather
    /// than being left in the temporary directory by every run of the tests.
    #[test]
    fn a_vehicles_log_directory_goes_with_it() {
        let vehicle = vehicle(Instant::now(), &[]);
        let log = vehicle.log.clone();
        assert!(
            tcsos::fs::is_dir(&log),
            "the log's directory is there to write into"
        );
        drop(vehicle);
        assert!(
            !tcsos::fs::path_exists(&log),
            "{} was left behind",
            log.display()
        );
    }

    /// A device nothing in the drawing touches is read, and what it reads
    /// goes to the ground over its own link: the undrawn fixture, which is
    /// the minimal example as it was before it had a gateway.
    #[test]
    fn an_undrawn_device_reports_over_its_own_link() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let graph = Graph::load(root.join("tests/undrawn/undrawn.ytcs"))
            .expect("the fixture reads");

        let sent = kept();
        let mut system = System::of_opening(
            &graph,
            Instant::now(),
            |_node: &Node, _routes: &Routes, _: &Abandon| {
                Ok(Box::new(Sensor {
                    readings: Arc::new(TestLock::new(vec![
                        b"reading 1".to_vec()
                    ])),
                }) as Box<dyn Port>)
            },
            |link: &Telemetered| {
                assert_eq!(link.source, "sensor");
                Ok(Box::new(Ground {
                    got: Arc::clone(&sent),
                    ..Default::default()
                }) as Box<dyn Port>)
            },
        )
        .expect("the example opens");

        assert_eq!(
            system.polled(),
            ["sensor"],
            "it is read, being in no group"
        );
        let moved = system.pass(Instant::now());
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        assert_eq!(
            sent.lock().expect("the record").clone(),
            vec![b"reading 1".to_vec()]
        );
    }

    /// A ping from the ground is answered to the ground in the same pass.
    ///
    /// The ground link takes the place of the socket the MOC sends to; the
    /// ping node is the real one. What reaches the ground is the ping, a space
    /// and the vehicle's time, over the link drawn from the ping node to the
    /// gateway node; and what is not a ping is refused and answers nothing.
    #[test]
    fn a_ping_from_the_ground_is_answered_to_the_ground() {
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

        let pings = Arc::new(TestLock::new(vec![
            b"ping #1 1760900000.000000001".to_vec(),
            b"hello".to_vec(),
        ]));
        let sent = kept();
        let mut system = System::of_opening(
            &graph,
            Instant::now(),
            move |node: &Node, routes: &Routes, abandon: &Abandon| {
                if node.node_type == "gateway_radio" {
                    Ok(Box::new(Sensor {
                        readings: Arc::clone(&pings),
                    }) as Box<dyn Port>)
                } else {
                    open(node, routes, abandon, &SegSend::none(), None)
                }
            },
            |link: &Telemetered| {
                assert_eq!(link.source, "pinger");
                assert_eq!(link.via, Via::Gateway("ground".to_string()));
                Ok(Box::new(Ground {
                    got: Arc::clone(&sent),
                    ..Default::default()
                }) as Box<dyn Port>)
            },
        )
        .expect("it opens");
        assert_eq!(
            system.polled(),
            ["ground"],
            "the ground link is read; the ping node is not"
        );

        let moved = system.pass(Instant::now());
        assert!(moved.all_delivered(), "{:?}", moved.refused);
        let answers = sent.lock().expect("the record").clone();
        assert_eq!(answers.len(), 1, "{answers:?}");
        let pong = tcsprotocol::node::vehicle::ping::read_reply(&answers[0])
            .expect("an answer");
        assert_eq!(pong.ping.count, 1);
        assert!(answers[0].starts_with(b"ping #1 1760900000.000000001 "));

        // The second datum is not a ping: refused by the node, and nothing goes
        // to the ground.
        let moved = system.pass(Instant::now());
        assert_eq!(moved.refused.len(), 1, "{:?}", moved.refused);
        assert_eq!(moved.refused[0].0, "pinger");
        assert_eq!(sent.lock().expect("the record").len(), 1);
    }

    /// A rectangular wave is read by the clock, as a device nothing asks
    /// is, and what each read sends is the value for that moment, at its
    /// type's width, to the device it drives: here the high state, the wave
    /// having just started.
    #[test]
    fn a_rectangular_wave_is_read_by_the_clock() {
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("wave.ytcs");
        tcsos::fs::write(
            &path,
            "gateways:
  - type gateway_radio:
      - gateway: ground
        address: \"127.0.0.1:5000\"
        ground_base: \"127.0.0.1:5100\"
vehicle:
  - type compute:
      - compute: square
        function: rectangular_wave
        type-out: u16
        high_state: \"4000\"
        low_state: \"100\"
        period: \"1000 s\"
        duty_factor: \"50 %\"
        moc-out: [lamp.square]
devices:
  - type network:
      - device: lamp
        address: \"127.0.0.1:7001\"
        protocol: udp
        moc-in-type: u16
        moc-in: [square]
",
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");

        let sent = kept();
        let driven = Arc::clone(&sent);
        let mut system = System::of_opening(
            &graph,
            Instant::now(),
            move |node: &Node, routes: &Routes, abandon: &Abandon| {
                match node.node_type.as_str() {
                    "gateway_radio" => {
                        Ok(Box::new(Ground::default()) as Box<dyn Port>)
                    }
                    // The device the wave drives, standing in for the
                    // socket: what arrives at it is recorded.
                    "network" => Ok(Box::new(Ground {
                        got: Arc::clone(&driven),
                        ..Default::default()
                    }) as Box<dyn Port>),
                    _ => open(node, routes, abandon, &SegSend::none(), None),
                }
            },
            |link: &Telemetered| {
                Err(format!("nothing is sent down, but {} was", link.source))
            },
        )
        .expect("it opens");
        assert_eq!(system.polled(), ["square"], "the wave is read");

        for _ in 0..2 {
            let moved = system.pass(Instant::now());
            assert!(moved.all_delivered(), "{:?}", moved.refused);
        }
        let got = sent.lock().expect("the record").clone();
        assert_eq!(got, vec![vec![0x0f, 0xa0]; 2], "4000, twice");
    }

    /// Under Yamcs a ping from the ground arrives at the gateway as a CCSDS
    /// telecommand under its apid_base and its answer goes to the ground as
    /// CCSDS telemetry under apid_base plus the ping node's node id; an
    /// unframed datagram at the gateway is passed over, counted, and
    /// answers nothing.
    ///
    /// The real ports, opened as tcspecial opens them, on loopback.
    #[test]
    fn under_yamcs_the_uplink_and_a_downlink_are_framed() {
        use tcsprotocol::ccsds::{read_header, PacketType, Sender};
        // Never the same port twice in this process: see `tcs_testing`.
        let free = tcs_testing::free;
        // The ping node is node id 1, so it sends to ground_base plus 1.
        let ground = tcsos::net::UdpSocket::bind("127.0.0.1:0").expect("bound");
        ground
            .set_read_timeout(Some(tcsos::time::Duration::from_millis(500)))
            .expect("a timeout");
        let ground_port = ground.local_addr().expect("where").port();
        let gateway_port = free();
        let where_ = tempfile::tempdir().expect("a directory");
        let path = where_.path().join("yamcs.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_yamcs:
      - gateway: ground
        address: \"127.0.0.1:{gateway_port}\"
        apid_base: \"0x200\"
        ground_base: \"127.0.0.1:{}\"
        moc-out: [pinger.ground]
        world-in: [pinger]
vehicle:
  - type ping:
      - compute: pinger
        world-out: [ground.pinger]
        moc-in: [ground]
",
                ground_port - 1
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let mut system = System::of_opening(
            &graph,
            Instant::now(),
            |node: &Node, routes: &Routes, abandon: &Abandon| {
                open(node, routes, abandon, &SegSend::none(), None)
            },
            |link: &Telemetered| {
                assert_eq!(link.apid, Some(0x201));
                open_ground_link(link, None)
            },
        )
        .expect("it opens");

        let gateway = format!("127.0.0.1:{gateway_port}");
        let mut answer = [0u8; 256];
        let mut answered = |system: &mut System| {
            for _ in 0..50 {
                let moved = system.pass(Instant::now());
                assert!(moved.all_delivered(), "{:?}", moved.refused);
                if let Ok((size, _)) = ground.recv_from(&mut answer) {
                    return Some(answer[..size].to_vec());
                }
            }
            None
        };

        // Unframed: passed over, and nothing goes to the ground.
        ground
            .send_to(b"ping #1 1760900000.000000001", &gateway)
            .expect("sent");
        ground
            .set_read_timeout(Some(tcsos::time::Duration::from_millis(10)))
            .expect("a timeout");
        assert_eq!(answered(&mut system), None, "an unframed ping");

        // Framed: answered, framed.
        let mut sender = Sender::new(PacketType::Telecommand, 0x200).unwrap();
        let mut room = [0u8; 64];
        let packet = sender
            .frame(&mut room, b"ping #2 1760900000.000000001")
            .expect("framed");
        ground.send_to(packet, &gateway).expect("sent");
        let pong = answered(&mut system).expect("an answer");
        let data = read_header(&pong, PacketType::Telemetry, 0x201)
            .expect("framed telemetry");
        // An answer is a string: under Yamcs, after the 32-bit count of its
        // bytes, as XTCE encodes it.
        let start = tcsprotocol::link_type::uncounted(data, Count::Xtce)
            .expect("counted as XTCE counts it");
        assert_eq!(start, tcsprotocol::link_type::COUNT_BYTES);
        assert!(data[start..].starts_with(b"ping #2 1760900000.000000001 "));
        assert_eq!(&pong[2..4], &[0xC0, 0x00], "the downlink's first");
    }

    /// The group is read on its interval and not before.
    #[test]
    fn a_group_is_read_when_it_is_due_and_not_otherwise() {
        let start = Instant::now();
        let mut vehicle = vehicle(start, &[("temp_1", &[0x01, 0x00])]);

        // The first pass reads the group, the sensors having been scripted
        // with one reading each.
        let first = vehicle.system.pass(start);
        assert!(first.delivered > 0, "the group is due at a start");

        // A pass a moment later is not: a tenth of a second is the example's
        // interval, so nothing is read and nothing is delivered.
        let soon = start + Duration::from_millis(30);
        let second = vehicle.system.pass(soon);
        assert_eq!(second.delivered, 0, "{:?}", second);
        assert!(second.all_delivered(), "{:?}", second.refused);

        // And what the loop waits for is the rest of the interval.
        let waiting = vehicle
            .system
            .until_next_pass(soon)
            .expect("a group is due");
        assert!(
            waiting > Duration::from_millis(50)
                && waiting <= Duration::from_millis(70),
            "{waiting:?} is not the rest of a tenth of a second"
        );
    }

    /// Nothing is polled in a configuration whose nodes are all in groups.
    ///
    /// Which decides what the loop waits for: a vehicle whose sensors are all
    /// scheduled sleeps until the next group is due and wakes for nothing
    /// else.
    #[test]
    fn a_configuration_of_groups_waits_for_its_groups() {
        let start = Instant::now();
        let vehicle = vehicle(start, &[]);

        assert!(
            vehicle.system.polled().is_empty(),
            "the example's sensors are all in zone_temps: {:?}",
            vehicle.system.polled()
        );
        assert_eq!(vehicle.system.logs(), ["hkeeping"]);
        assert_eq!(
            vehicle.system.holds(),
            17,
            "twelve nodes in the example, and a link to the ground for each of \
             the five nodes drawn into its gateway node"
        );
    }

    /// A command reaches the computation the configuration says it may.
    #[test]
    fn a_command_reaches_its_node() {
        let start = Instant::now();
        let mut vehicle = vehicle(start, &[]);

        let kelvin = tcsprotocol::node::vehicle::compute::value_bytes(
            300.0,
            tcsprotocol::unit::Unit::Kelvin,
        )
        .expect("a temperature");
        assert_eq!(
            vehicle.system.set("thermostat", "setpoint", &kelvin),
            Ok(())
        );
        assert!(vehicle
            .system
            .set("thermostat", "above", b"5.0")
            .is_err_and(|why| why.contains("no command binding")));
    }

    /// A node that will not open stops the vehicle, and every reason is
    /// given.
    ///
    /// Not the first reason: an operator holding a list of what is wrong can
    /// fix a vehicle in one pass of the hangar, where one error at a time is
    /// one trip each.
    #[test]
    fn a_vehicle_starts_only_if_everything_opens() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let graph = Graph::load(root.join("tests/manual/thermostat.ytcs"))
            .expect("the example reads");

        let refused = System::of_opening(
            &graph,
            Instant::now(),
            |node, routes, abandon| {
                if node.node_type == "i2c" {
                    return Err(format!(
                        "{}: /dev/i2c-1 is not there",
                        node.name
                    ));
                }
                if node.node_type == "log" {
                    return Err(format!(
                        "{}: /var/log/tcspecial is not there",
                        node.name
                    ));
                }
                match node.node_type.as_str() {
                    "spi" | "gpio_in" | "gpio_out" | "gpio_inout"
                    | "gateway_radio" => {
                        Ok(Box::new(Ground::default()) as Box<dyn Port>)
                    }
                    _ => open(node, routes, abandon, &SegSend::none(), None),
                }
            },
            |_link| Ok(Box::new(Ground::default()) as Box<dyn Port>),
        )
        .expect_err("a vehicle whose bus is missing");

        assert_eq!(refused.len(), 3, "{refused:?}");
        assert!(
            refused.iter().any(|why| why.contains("temp_1"))
                && refused.iter().any(|why| why.contains("temp_2"))
                && refused.iter().any(|why| why.contains("hkeeping")),
            "every reason should be given: {refused:?}"
        );
    }

    /// What a configuration describes, without opening any of it.
    #[test]
    fn a_configuration_can_be_described_without_a_vehicle() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let graph = Graph::load(root.join("tests/manual/thermostat.ytcs"))
            .expect("the example reads");

        let described = described(&graph);
        assert_eq!(described["temp_1"], "i2c, read");
        assert_eq!(described["heaters_1"], "gpio_out, driven");
        assert_eq!(described["heaters_2"], "gpio_out, driven");
        assert_eq!(described["gateway"], "gateway_radio, read");
        assert_eq!(described["temp1"], "compute");
        assert_eq!(described["hkeeping"], "log");
    }

    /// A setpoint the ground sets through the pass changes what the vehicle
    /// decides.
    ///
    /// The whole way through, on the shipped example: the command interpreter
    /// hands `Work::Set` over from a thread of its own, the pass applies it
    /// between stages, and the next pass reads the same temperatures and
    /// tells the heaters the opposite thing. That is what the `commands`
    /// section is for: it is checked when the file is read, and this is the
    /// test that it is applied.
    ///
    /// An attribute no binding mentions is refused, and the reason reaches
    /// the thread that asked: what the ground may change in flight is written
    /// down, so that it is checkable before it flies.
    #[test]
    fn a_setpoint_the_ground_sets_changes_what_the_vehicle_decides() {
        let start = Instant::now();
        // A zone at 289.15 K, which is below the example's band around
        // 293.15: the heaters go on.
        let readings = [
            ("temp_1", &[0x01, 0x00][..]),
            ("temp_2", &[0x01, 0x00][..]),
            ("temp_3", &[0x00, 0x00, 0x10, 0x00][..]),
        ];
        let mut vehicle = vehicle(start, &readings);
        vehicle.system.pass(start);
        assert_eq!(
            vehicle.heaters.lock().expect("the record").clone(),
            // One decision reaching both heaters.
            vec![vec![1u8], vec![1u8]],
            "a zone below the band has both its heaters on"
        );

        // The ground lowers the setpoint under the zone, from a thread of
        // its own as the command interpreter does.
        let bench = vehicle.system.workbench();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let finished = done.clone();
        let nudge = vehicle.system.nudge();
        let told = nudge.clone();
        let asking = tcsos::thread::spawn(move || {
            let set = bench.ask(Work::Set {
                node: "thermostat".into(),
                attribute: tcsprotocol::Attribute::of("setpoint")
                    .expect("a name"),
                // A setpoint is a kelvin, as the thermostat's type-in is.
                value: tcsprotocol::Value::of(
                    &tcsprotocol::node::vehicle::compute::value_bytes(
                        280.0,
                        tcsprotocol::unit::Unit::Kelvin,
                    )
                    .expect("a temperature"),
                )
                .expect("a value"),
            });
            // And an attribute the configuration does not bind, which must
            // come back refused rather than applied.
            let unbound = bench.ask(Work::Set {
                node: "thermostat".into(),
                attribute: tcsprotocol::Attribute::of("above").expect("a name"),
                value: tcsprotocol::Value::of(b"5.0").expect("a value"),
            });
            finished.store(true, std::sync::atomic::Ordering::SeqCst);
            // The loop sleeps on its nudge, which each ask pokes, and this
            // wakes it to see that the asking is over.
            told.poke();
            (set, unbound)
        });

        // The passes that take the work, with the sensors holding nothing:
        // a pass is what answers the asking thread, and a pass that read a
        // temperature would have the thermostat decide before the setpoint
        // arrived -- which is the test asking the wrong question.
        // Each pass follows a poke, as the loop's own passes do.
        let until = Instant::now() + Duration::from_secs(5);
        while !done.load(std::sync::atomic::Ordering::SeqCst) {
            vehicle.system.pass(start);
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "the asking was never answered");
            nudge.wait(Some(left));
        }

        let (set, unbound) = asking.join().expect("the asking thread");
        assert_eq!(set, Ok(()), "a bound attribute is set");
        let why = unbound.expect_err("an attribute no binding mentions");
        assert!(
            why.contains("command binding") && why.contains("thermostat.above"),
            "the reason should reach the ground: {why}"
        );

        // And now the same temperatures again, on a clock past the group's
        // three-second interval so that the pass reads them.
        for (name, datum) in readings {
            vehicle.scripted(name, datum);
        }
        vehicle.system.pass(start + Duration::from_secs(4));

        assert_eq!(
            vehicle.heaters.lock().expect("the record").clone(),
            // On, then off: each decision reaching both heaters.
            vec![vec![1u8], vec![1u8], vec![0u8], vec![0u8]],
            "the same zone is now above the band, so both heaters go off"
        );
    }

    /// The loop makes passes until it is told to stop.
    #[test]
    fn the_loop_runs_until_it_is_stopped() {
        let start = Instant::now();
        let mut vehicle = vehicle(
            start,
            &[
                ("temp_1", &[0x01, 0x00]),
                ("temp_2", &[0x01, 0x00]),
                ("temp_3", &[0x00, 0x00, 0x10, 0x00]),
            ],
        );

        // Stopped after the first pause, which is the shape of a vehicle
        // commanded to stop: the pass it was making finishes.
        let passes = std::cell::Cell::new(0);
        let pauses = std::cell::Cell::new(0);
        let waits = std::cell::Cell::new(Duration::ZERO);
        vehicle.system.run(
            &|| passes.get() > 0,
            |_moved| passes.set(passes.get() + 1),
            |waiting| {
                pauses.set(pauses.get() + 1);
                waits.set(waits.get() + waiting.expect("a group is due"))
            },
        );

        assert_eq!(passes.get(), 1, "one pass, then the stop");
        // It paused after the pass, for no longer than the group's own
        // interval. How long is left of the interval depends on how long the
        // pass took: on a loaded machine the pass can take the whole of it,
        // and the pause is then rightly nothing. What the wait comes to at a
        // given moment is until_next_pass's, tested with moments of its own.
        assert_eq!(pauses.get(), 1, "one pause, after the pass");
        assert!(
            waits.get() <= Duration::from_millis(100),
            "the loop waited longer than the group's interval: {:?}",
            waits.get()
        );
        assert_eq!(
            vehicle.heaters.lock().expect("the record").len(),
            2,
            "one decision, reaching both heaters"
        );
    }
}
